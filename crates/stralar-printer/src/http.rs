//! Fragt Drucker mit Klipper über HTTP. Moonraker nimmt im eigenen Netz keine Verschlüsselung an,
//! deshalb geht hier nie ein Zugangscode hinaus.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Warum es keine brauchbare Antwort gab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Unreachable,
    /// Abgerissen, nachdem die Verbindung stand.
    Lost,
    /// Von uns aus beendet.
    Stopped,
    /// Der Drucker lehnt ab: Nummer und sein Grund.
    Denied(u16, String),
    /// Da antwortet etwas anderes.
    Stranger,
}

const KNOCK: Duration = Duration::from_secs(5);
/// Mehr schickt Moonraker auf keine unserer Fragen.
const LONGEST: u64 = 8 << 20;
const PIECE: usize = 64 << 10;

/// Wohin gefragt wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    name: String,
    port: u16,
}

impl Host {
    /// Liest eine Adresse, wie sie im Browser steht. Ohne Anschluss gilt der von Mainsail.
    pub fn new(address: &str) -> Self {
        let address = address.trim();
        let address = address.strip_prefix("http://").unwrap_or(address);
        let address = address.split(['/', '?', '#']).next().unwrap_or("");
        let (name, port) = crate::tls::place(address);
        Self {
            name: name.to_owned(),
            port: port.unwrap_or(80),
        }
    }

    /// Die Adresse für den Browser, `None`, wenn sie keine sein kann.
    pub fn url(&self) -> Option<String> {
        let good = |c: char| c.is_ascii_alphanumeric() || ".-_:[]".contains(c);
        let fits = !self.name.is_empty() && self.name.chars().all(good);
        fits.then(|| format!("http://{}:{}/", self.name, self.port))
    }

    pub fn get(&self, path: &str) -> Result<Value, Fault> {
        self.ask("GET", path, KNOCK * 2)
    }

    /// Ein Befehl. Moonraker antwortet erst, wenn der Drucker ihn angenommen hat.
    pub fn post(&self, path: &str, patience: Duration) -> Result<Value, Fault> {
        self.ask("POST", path, patience)
    }

    fn ask(&self, method: &str, path: &str, patience: Duration) -> Result<Value, Fault> {
        let mut stream = self.knock(patience)?;
        self.head(&mut stream, method, path, "Content-Length: 0\r\n")?;
        hear(stream)
    }

    /// Schickt eine Datei samt Prüfsumme. `each` bekommt, wie viel schon hinaus ist, und sagt,
    /// ob es weitergehen soll.
    pub fn upload(
        &self,
        name: &str,
        file: &[u8],
        patience: Duration,
        each: &dyn Fn(usize) -> bool,
    ) -> Result<Value, Fault> {
        const LINE: &str = "stralar-7f3a91c25d";
        let sum = ring::digest::digest(&ring::digest::SHA256, file);
        let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let field = |key: &str, value: &str| {
            format!("--{LINE}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n")
        };
        let before = format!(
            "{}{}--{LINE}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            field("root", "gcodes"),
            field("checksum", &sum),
        );
        let after = format!("\r\n--{LINE}--\r\n");
        let mut stream = self.knock(patience)?;
        let more = format!(
            "Content-Type: multipart/form-data; boundary={LINE}\r\nContent-Length: {}\r\n",
            before.len() + file.len() + after.len()
        );
        self.head(&mut stream, "POST", "/server/files/upload", &more)?;
        let lost = |_| Fault::Lost;
        stream.write_all(before.as_bytes()).map_err(lost)?;
        for (n, piece) in file.chunks(PIECE).enumerate() {
            if !each(n * PIECE) {
                return Err(Fault::Stopped);
            }
            stream.write_all(piece).map_err(lost)?;
        }
        stream.write_all(after.as_bytes()).map_err(lost)?;
        hear(stream)
    }

    fn knock(&self, patience: Duration) -> Result<TcpStream, Fault> {
        let all = (self.name.as_str(), self.port).to_socket_addrs();
        let mut all = all.map_err(|_| Fault::Unreachable)?;
        let stream = all.find_map(|a| TcpStream::connect_timeout(&a, KNOCK).ok());
        let stream = stream.ok_or(Fault::Unreachable)?;
        let set = stream
            .set_read_timeout(Some(patience))
            .and_then(|()| stream.set_write_timeout(Some(KNOCK * 4)));
        set.map_err(|_| Fault::Unreachable)?;
        Ok(stream)
    }

    /// Mit HTTP 1.0 kommt die Antwort am Stück, und danach ist die Verbindung zu Ende.
    fn head(&self, to: &mut TcpStream, method: &str, path: &str, more: &str) -> Result<(), Fault> {
        let text = format!(
            "{method} {path} HTTP/1.0\r\nHost: {}\r\nUser-Agent: Stralar-Studio\r\n{more}\r\n",
            self.name
        );
        to.write_all(text.as_bytes()).map_err(|_| Fault::Lost)
    }
}

/// Liest die Antwort. Alles außer JSON ist kein Moonraker.
fn hear(stream: TcpStream) -> Result<Value, Fault> {
    let mut all = Vec::new();
    let read = stream.take(LONGEST).read_to_end(&mut all);
    let end = all.windows(4).position(|w| w == b"\r\n\r\n");
    let Some(end) = end else {
        return Err(if read.is_ok() && !all.is_empty() {
            Fault::Stranger
        } else {
            Fault::Lost
        });
    };
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    let body = &all[end + 4..];
    let code = head.split_whitespace().nth(1).and_then(|c| c.parse().ok());
    let code: u16 = code.ok_or(Fault::Stranger)?;
    let length = head.lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        let ours = name.eq_ignore_ascii_case("content-length");
        value.trim().parse::<usize>().ok().filter(|_| ours)
    });
    if length.is_some_and(|l| body.len() < l) || length.is_none() && read.is_err() {
        return Err(Fault::Lost);
    }
    let value: Option<Value> = serde_json::from_slice(body).ok();
    if !(200..300).contains(&code) {
        let why = value.as_ref().and_then(|v| v["error"]["message"].as_str());
        return Err(Fault::Denied(code, why.unwrap_or("").to_owned()));
    }
    let mut value = value.ok_or(Fault::Stranger)?;
    // Beim Hochladen steht das Ergebnis ohne Hülle da
    Ok(match value.get_mut("result") {
        Some(inner) => inner.take(),
        None => value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_type_them() {
        for (text, url) in [
            ("10.0.0.5", "http://10.0.0.5:80/"),
            (" http://voron.local/#/files ", "http://voron.local:80/"),
            ("10.0.0.5:7125", "http://10.0.0.5:7125/"),
        ] {
            assert_eq!(Host::new(text).url().as_deref(), Some(url));
        }
        for bad in ["", "a b", "a&b", "-x\"", "$(x)"] {
            assert_eq!(Host::new(bad).url(), None, "{bad}");
        }
    }
}
