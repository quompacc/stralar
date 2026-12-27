//! Holt den Videostrom der Kamera ab: RTSP für die Absprache, RTP für die Bilder, beides
//! durch dieselbe verschlüsselte Verbindung.

use crate::md5::md5;

/// Größer ist kein Bild und keine Antwort.
const MOST: usize = 8 << 20;

/// Was vom Drucker kommt.
#[derive(Debug, PartialEq, Eq)]
pub enum Incoming {
    Answer(Answer),
    /// Ein Stück des Videos.
    Video(Vec<u8>),
    /// Begleitdaten, die niemand braucht.
    Other,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub code: u16,
    head: String,
    pub body: String,
}

impl Answer {
    /// Wert einer Zeile im Kopf, ohne auf Groß und Klein zu achten.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (key, value) = l.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }
}

/// Nimmt das nächste vollständige Stück vom Anfang. `Ok(None)`: Es fehlt noch etwas.
pub fn take(buffer: &mut Vec<u8>) -> Result<Option<Incoming>, ()> {
    if buffer.first() == Some(&b'$') {
        let &[_, channel, a, b, ..] = &buffer[..] else {
            return Ok(None);
        };
        let end = 4 + usize::from(u16::from_be_bytes([a, b]));
        if buffer.len() < end {
            return Ok(None);
        }
        let piece = buffer[4..end].to_vec();
        buffer.drain(..end);
        return Ok(Some(match channel {
            0 => Incoming::Video(piece),
            _ => Incoming::Other,
        }));
    }
    let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buffer.len() > MOST {
            Err(())
        } else {
            Ok(None)
        };
    };
    let head = String::from_utf8_lossy(&buffer[..at]).into_owned();
    let code = head.strip_prefix("RTSP/1.0 ").and_then(|r| r.get(..3));
    let code = code.and_then(|c| c.parse().ok()).ok_or(())?;
    let mut answer = Answer {
        code,
        head,
        body: String::new(),
    };
    let long: usize = match answer.field("Content-Length") {
        Some(n) => n.parse().map_err(|_| ())?,
        None => 0,
    };
    if long > MOST {
        return Err(());
    }
    let end = at + 4 + long;
    if buffer.len() < end {
        return Ok(None);
    }
    answer.body = String::from_utf8_lossy(&buffer[at + 4..end]).into_owned();
    buffer.drain(..end);
    Ok(Some(Incoming::Answer(answer)))
}

/// Schreibt die Anfragen und merkt sich, was in jeder stehen muss.
pub struct Asker {
    pub url: String,
    code: String,
    count: u32,
    /// Bereich und Zufallswert, mit denen der Drucker die Anmeldung verlangt.
    challenge: Option<(String, String)>,
    pub session: Option<String>,
}

impl Asker {
    pub fn new(host: &str, code: &str) -> Self {
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        Self {
            url: format!("rtsps://{host}:322/streaming/live/1"),
            code: code.to_owned(),
            count: 0,
            challenge: None,
            session: None,
        }
    }

    /// `false`, wenn die Antwort keine Anmeldung verlangt, die hier bekannt ist.
    pub fn learn(&mut self, answer: &Answer) -> bool {
        let Some(want) = answer.field("WWW-Authenticate") else {
            return false;
        };
        let part = |name: &str| {
            let from = want.find(&format!("{name}=\""))? + name.len() + 2;
            Some(want[from..].split('"').next()?.to_owned())
        };
        self.challenge = part("realm").zip(part("nonce"));
        want.starts_with("Digest") && self.challenge.is_some()
    }

    pub fn ask(&mut self, method: &str, url: &str, extra: &str) -> Vec<u8> {
        self.count += 1;
        let mut out = format!(
            "{method} {url} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: Stralar\r\n",
            self.count
        );
        if let Some((realm, nonce)) = &self.challenge {
            let user = md5(&format!("bblp:{realm}:{}", self.code));
            let what = md5(&format!("{method}:{url}"));
            let proof = md5(&format!("{user}:{nonce}:{what}"));
            out += &format!(
                "Authorization: Digest username=\"bblp\", realm=\"{realm}\", nonce=\"{nonce}\", \
                 uri=\"{url}\", response=\"{proof}\"\r\n"
            );
        }
        if let Some(s) = &self.session {
            out += &format!("Session: {s}\r\n");
        }
        (out + extra + "\r\n").into_bytes()
    }
}

/// Setzt aus den Stücken ganze Bilder zusammen, so wie der Entpacker sie erwartet.
#[derive(Default)]
pub struct Joiner {
    picture: Vec<u8>,
    /// Ein zerteilter Abschnitt ist noch offen.
    open: bool,
}

const START: [u8; 4] = [0, 0, 0, 1];

impl Joiner {
    /// Gibt ein Bild zurück, sobald sein letztes Stück da ist. Kaputte Stücke fallen weg.
    pub fn add(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        let last = packet.get(1)? & 0x80 != 0;
        self.piece(payload(packet)?);
        if self.picture.len() > MOST {
            self.picture.clear();
        }
        let whole = last && !self.picture.is_empty();
        whole.then(|| std::mem::take(&mut self.picture))
    }

    fn piece(&mut self, p: &[u8]) -> Option<()> {
        match p.first()? & 31 {
            1..=23 => self.section(p),
            // Mehrere kleine Abschnitte in einem Stück
            24 => {
                let mut rest = &p[1..];
                while let [a, b, more @ ..] = rest {
                    let long = usize::from(u16::from_be_bytes([*a, *b]));
                    self.section(more.get(..long)?);
                    rest = &more[long..];
                }
            }
            // Ein großer Abschnitt, auf mehrere Stücke verteilt
            28 => {
                let (first, mark) = (p[0], *p.get(1)?);
                if mark & 0x80 != 0 {
                    self.section(&[first & 0xe0 | mark & 31]);
                    self.open = true;
                }
                if self.open {
                    self.picture.extend(&p[2..]);
                }
                self.open &= mark & 0x40 == 0;
            }
            _ => {}
        }
        Some(())
    }

    fn section(&mut self, s: &[u8]) {
        self.open = false;
        self.picture.extend(START);
        self.picture.extend(s);
    }
}

/// Der Inhalt hinter dem Kopf eines RTP-Pakets.
fn payload(p: &[u8]) -> Option<&[u8]> {
    let first = *p.first()?;
    if first >> 6 != 2 {
        return None;
    }
    let mut from = 12 + 4 * usize::from(first & 15);
    if first & 0x10 != 0 {
        let long = p.get(from + 2..from + 4)?;
        from += 4 + 4 * usize::from(u16::from_be_bytes([long[0], long[1]]));
    }
    let filler = if first & 0x20 != 0 {
        usize::from(*p.last()?)
    } else {
        0
    };
    p.get(from..p.len().checked_sub(filler)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(last: bool, body: &[u8]) -> Vec<u8> {
        let mut p = vec![0x80, 96 | if last { 0x80 } else { 0 }];
        p.extend([0; 10]);
        p.extend(body);
        p
    }

    #[test]
    fn answers_and_video_come_mixed() {
        let mut all = b"$\0\0\x03abc".to_vec();
        all.extend(b"RTSP/1.0 200 OK\r\ncontent-length: 2\r\nSession: 7;x\r\n\r\nhi$\x01\0\x01z");
        let (mut buffer, mut got) = (Vec::new(), Vec::new());
        for b in all {
            buffer.push(b);
            while let Some(i) = take(&mut buffer).unwrap() {
                got.push(i);
            }
        }
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], Incoming::Video(b"abc".to_vec()));
        let Incoming::Answer(a) = &got[1] else {
            panic!("{got:?}")
        };
        assert_eq!(
            (a.code, a.body.as_str(), a.field("session")),
            (200, "hi", Some("7;x"))
        );
        assert!(take(&mut b"HTTP/1.1 200 OK\r\n\r\n".to_vec()).is_err());
    }

    #[test]
    fn pictures_are_joined() {
        let mut j = Joiner::default();
        assert_eq!(
            j.add(&packet(false, &[24, 0, 2, 0x67, 1, 0, 1, 0x68])),
            None
        );
        assert_eq!(j.add(&packet(false, &[0x7c, 0x85, 1, 2])), None);
        assert_eq!(j.add(&packet(false, &[0x7c, 0x05, 3])), None);
        let whole = j.add(&packet(true, &[0x7c, 0x45, 4])).unwrap();
        let want = [
            &START[..],
            &[0x67, 1],
            &START,
            &[0x68],
            &START,
            &[0x65, 1, 2, 3, 4],
        ];
        assert_eq!(whole, want.concat());
        assert_eq!(
            j.add(&packet(true, &[0x41, 9])).unwrap(),
            [0, 0, 0, 1, 0x41, 9]
        );
        // Ein Rest ohne Anfang und Unsinn
        assert_eq!(j.add(&packet(true, &[0x7c, 0x45, 4])), None);
        for bad in [
            &[][..],
            &[0x80],
            &[0xbf; 14],
            &packet(true, &[24, 9, 9, 1]),
            &packet(true, &[28]),
        ] {
            assert_eq!(j.add(bad), None);
        }
    }

    #[test]
    fn the_login_follows_the_standard() {
        let mut a = Asker::new("10.0.0.7", "code");
        let head = "RTSP/1.0 401 x\r\nWWW-Authenticate: Digest realm=\"R\", nonce=\"N\"".to_owned();
        let answer = Answer {
            code: 401,
            head,
            body: String::new(),
        };
        assert!(a.learn(&answer));
        let url = a.url.clone();
        let text = String::from_utf8(a.ask("DESCRIBE", &url, "")).unwrap();
        let user = md5("bblp:R:code");
        let proof = md5(&format!("{user}:N:{}", md5(&format!("DESCRIBE:{url}"))));
        assert!(text.contains(&proof) && !text.contains("code"));
    }
}
