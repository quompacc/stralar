//! Legt eine Datei auf die Speicherkarte des Druckers. Sprache ist FTP, alles verschlüsselt.

use crate::cert::Pin;
use crate::tls::{Route, Stream};
use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::time::{Duration, Instant};

pub const PORT: u16 = 990;
/// Hier sucht der Drucker nach Druckdateien.
const FOLDER: &str = "/model";
/// Eine langsame Karte darf sich Zeit lassen.
const PATIENCE: Duration = Duration::from_secs(30);
const PIECE: usize = 64 << 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    Unreachable,
    /// Falscher Code oder ein anderer Drucker.
    Refused,
    /// Die Karte fehlt, ist voll oder schreibgeschützt.
    Card,
    Lost,
    Stopped,
}

/// Lädt hoch und vergewissert sich, dass alles angekommen ist. `each` bekommt die Zahl der
/// gesendeten Byte und sagt, ob es weitergehen soll. `name` darf nur einfache Zeichen haben.
pub fn upload(
    (host, port): (&str, u16),
    code: &str,
    known: Pin,
    name: &str,
    file: &[u8],
    each: &dyn Fn(usize) -> bool,
) -> Result<(), Trouble> {
    let route = Route::new(host, Some(known)).map_err(|_| Trouble::Unreachable)?;
    let socket = route.reach(port).map_err(|_| Trouble::Unreachable)?;
    let (stream, _) = route.greet(socket).map_err(|_| Trouble::Refused)?;
    let mut talk = Talk {
        stream,
        buffer: Vec::new(),
    };
    talk.answer()?;
    talk.ask("USER bblp")?;
    if talk.ask(&format!("PASS {code}"))?.0 != 230 {
        return Err(Trouble::Refused);
    }
    // Byte für Byte, und auch die Datei selbst verschlüsselt
    for line in ["TYPE I", "PBSZ 0", "PROT P"] {
        talk.must(line, 200, Trouble::Lost)?;
    }
    if talk.ask(&format!("CWD {FOLDER}"))?.0 != 250 {
        talk.must(&format!("MKD {FOLDER}"), 257, Trouble::Card)?;
        talk.must(&format!("CWD {FOLDER}"), 250, Trouble::Card)?;
    }
    let place = talk.must("PASV", 227, Trouble::Lost)?;
    // Die Adresse darin zählt nicht: Es geht zu demselben Drucker, dessen Ausweis geprüft ist
    let socket = route
        .reach(data_port(&place).ok_or(Trouble::Lost)?)
        .map_err(|_| Trouble::Lost)?;
    let (code, _) = talk.ask(&format!("STOR {name}"))?;
    if !(100..200).contains(&code) {
        return Err(Trouble::Card);
    }
    let (mut data, _) = route.greet(socket).map_err(|_| Trouble::Lost)?;
    let _ = data.sock.set_write_timeout(Some(PATIENCE));
    let mut sent = 0;
    let whole = loop {
        if !each(sent) {
            break Err(Trouble::Stopped);
        }
        if sent == file.len() {
            break Ok(());
        }
        let piece = &file[sent..file.len().min(sent + PIECE)];
        if data.write_all(piece).and_then(|()| data.flush()).is_err() {
            break Err(Trouble::Card);
        }
        sent += piece.len();
    };
    data.conn.send_close_notify();
    let _ = data.flush();
    let _ = data.sock.shutdown(Shutdown::Write);
    let done = talk.answer();
    drop(data);
    let size = match whole {
        Ok(()) if done?.0 == 226 => talk.must(&format!("SIZE {name}"), 213, Trouble::Lost)?,
        // Kein halbes Paket liegen lassen
        other => {
            talk.ask(&format!("DELE {name}"))?;
            return Err(other.err().unwrap_or(Trouble::Card));
        }
    };
    let _ = talk.stream.write_all(b"QUIT\r\n");
    if size.trim().parse() == Ok(file.len()) {
        Ok(())
    } else {
        Err(Trouble::Card)
    }
}

/// „(192,168,1,5,200,10)“: Die letzten beiden Zahlen ergeben den Anschluss.
fn data_port(text: &str) -> Option<u16> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    let mut last = inside.rsplit(',').map(|n| n.trim().parse::<u8>().ok());
    let (low, high) = (last.next()??, last.next()??);
    Some(u16::from_be_bytes([high, low]))
}

struct Talk {
    stream: Stream,
    buffer: Vec<u8>,
}

impl Talk {
    fn ask(&mut self, line: &str) -> Result<(u16, String), Trouble> {
        let sent = self.stream.write_all(format!("{line}\r\n").as_bytes());
        sent.and_then(|()| self.stream.flush())
            .map_err(|_| Trouble::Lost)?;
        self.answer()
    }

    fn must(&mut self, line: &str, code: u16, or: Trouble) -> Result<String, Trouble> {
        match self.ask(line)? {
            (c, text) if c == code => Ok(text),
            _ => Err(or),
        }
    }

    /// Die nächste vollständige Antwort. Bei mehreren Zeilen zählt die letzte.
    fn answer(&mut self) -> Result<(u16, String), Trouble> {
        let since = Instant::now();
        loop {
            while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let code = line.get(..3).and_then(|c| c.parse().ok());
                if let (Some(code), Some(text)) = (code, line.get(3..))
                    && text.starts_with([' ', '\r', '\n'])
                {
                    return Ok((code, text.trim().to_owned()));
                }
            }
            if self.buffer.len() > 1 << 16 || since.elapsed() > PATIENCE {
                return Err(Trouble::Lost);
            }
            let mut piece = [0; 1024];
            match self.stream.read(&mut piece) {
                Ok(0) => return Err(Trouble::Lost),
                Ok(n) => self.buffer.extend(&piece[..n]),
                Err(e) => match e.kind() {
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => {}
                    _ => return Err(Trouble::Lost),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::data_port;

    #[test]
    fn the_second_line_is_found() {
        let text = "Entering Passive Mode (192,168,1,5,200,10).";
        assert_eq!(data_port(text), Some(51210));
        assert_eq!(data_port("(1,2,3,4,5,900)"), None);
        assert_eq!(data_port("nichts"), None);
    }
}
