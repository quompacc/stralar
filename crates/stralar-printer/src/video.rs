//! Ruft den Videostrom der Kamera ab, ein gepacktes Bild nach dem anderen.

use crate::cert::Pin;
use crate::rtsp::{Answer, Asker, Incoming, Joiner, take};
use crate::tls::{Refusal, Stream, connect};
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

/// Hier wartet die Kamera.
pub const PORT: u16 = 322;
/// So viele Sekunden ohne Lebenszeichen gelten, wenn die Kamera keine Frist nennt (RFC 2326).
/// Eine X1 nennt zehn.
const PATIENCE: f32 = 60.0;
const SILENCE: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// Niemand sieht mehr zu.
    Stopped,
    /// Am Drucker ist das Bild abgeschaltet.
    Off,
    /// Der Zugang stimmt nicht oder es ist ein anderer Drucker.
    Refused,
    Lost,
}

/// Läuft, bis `each` für ein Bild oder `stopped` das Ende verlangt.
pub fn watch(
    (host, port): (&str, u16),
    code: &str,
    known: Pin,
    stopped: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Vec<u8>) -> bool,
) -> End {
    let stream = match connect(host, port, Some(known)) {
        Ok((s, _)) => s,
        // Der Drucker selbst antwortet, sonst wäre niemand hier. Nur diese Tür ist zu
        Err(Refusal::Unreachable) => return End::Off,
        Err(_) => return End::Refused,
    };
    let mut talk = Talk {
        stream,
        buffer: Vec::new(),
        ask: Asker::new(host, code),
        stopped,
        pace: None,
        called: Instant::now(),
    };
    match talk.run(each) {
        Ok(()) => {
            let url = talk.ask.url.clone();
            let bye = talk.ask.ask("TEARDOWN", &url, "");
            let _ = talk.stream.write_all(&bye);
            talk.stream.conn.send_close_notify();
            let _ = talk.stream.flush();
            End::Stopped
        }
        Err(e) => e,
    }
}

struct Talk<'a> {
    stream: Stream,
    buffer: Vec<u8>,
    ask: Asker,
    stopped: &'a dyn Fn() -> bool,
    /// Abstand der Lebenszeichen, sobald der Strom läuft.
    pace: Option<Duration>,
    called: Instant,
}

impl Talk<'_> {
    fn run(&mut self, each: &mut dyn FnMut(Vec<u8>) -> bool) -> Result<(), End> {
        let url = self.ask.url.clone();
        let about = self.request("DESCRIBE", &url, "Accept: application/sdp\r\n")?;
        // Die Bilder kommen durch dieselbe Leitung, nicht als lose Pakete
        let track = format!("{url}/{}", track(&about.body).ok_or(End::Lost)?);
        let way = "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n";
        let ready = self.request("SETUP", &track, way)?;
        let session = ready.field("Session").ok_or(End::Lost)?;
        self.ask.session = session.split(';').next().map(str::to_owned);
        self.request("PLAY", &url, "Range: npt=0.000-\r\n")?;
        self.pace = Some(pace(session));
        self.called = Instant::now();
        let mut joiner = Joiner::default();
        loop {
            let Some(next) = self.next()? else {
                return Ok(());
            };
            if let Incoming::Video(p) = next
                && let Some(picture) = joiner.add(&p)
                && !each(picture)
            {
                return Ok(());
            }
        }
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), End> {
        let sent = self.stream.write_all(bytes);
        sent.and_then(|()| self.stream.flush())
            .map_err(|_| End::Lost)
    }

    /// Fragt und wartet auf die Antwort. Verlangt die Kamera eine Anmeldung, fragt es noch einmal.
    fn request(&mut self, method: &str, url: &str, extra: &str) -> Result<Answer, End> {
        for again in [false, true] {
            let bytes = self.ask.ask(method, url, extra);
            self.send(&bytes)?;
            let answer = loop {
                match self.next()?.ok_or(End::Stopped)? {
                    Incoming::Answer(a) => break a,
                    _ => continue,
                }
            };
            match answer.code {
                200 => return Ok(answer),
                401 if !again && self.ask.learn(&answer) => {}
                401 | 403 => return Err(End::Refused),
                404 | 454 | 503 => return Err(End::Off),
                _ => return Err(End::Lost),
            }
        }
        Err(End::Refused)
    }

    /// Das nächste Stück. `None`, wenn Schluss sein soll.
    fn next(&mut self) -> Result<Option<Incoming>, End> {
        let since = Instant::now();
        let mut piece = [0; 16 << 10];
        loop {
            if (self.stopped)() {
                return Ok(None);
            }
            if self.pace.is_some_and(|p| self.called.elapsed() > p) {
                self.called = Instant::now();
                let url = self.ask.url.clone();
                let bytes = self.ask.ask("GET_PARAMETER", &url, "");
                self.send(&bytes)?;
            }
            if let Some(i) = take(&mut self.buffer).map_err(|()| End::Lost)? {
                return Ok(Some(i));
            }
            match self.stream.read(&mut piece) {
                Ok(0) => return Err(End::Lost),
                Ok(n) => self.buffer.extend(&piece[..n]),
                Err(e) => match e.kind() {
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                        if since.elapsed() < SILENCE => {}
                    _ => return Err(End::Lost),
                },
            }
        }
    }
}

/// Ein Drittel der Frist, die hinter der Sitzung steht: Ein verspätetes Zeichen schadet so nicht.
fn pace(session: &str) -> Duration {
    let limit = session.split(';').find_map(|p| {
        let seconds = p.trim().strip_prefix("timeout=")?;
        seconds.parse::<u16>().ok()
    });
    Duration::from_secs_f32(limit.map_or(PATIENCE, f32::from).max(1.0) / 3.0)
}

/// Name der Videospur in der Beschreibung.
fn track(about: &str) -> Option<&str> {
    let video = &about[about.find("m=video")?..];
    let name = video.lines().find_map(|l| l.strip_prefix("a=control:"))?;
    // Ganze Adressen nennt diese Kamera nicht. Einer fremden würde sonst gefolgt
    (!name.contains("://")).then(|| name.trim())
}
