//! Liest aus dem Ausweis des Druckers, wer er ist.
//!
//! Drucker stellen sich mit einem Zertifikat vor, das kein Rechner von Haus aus kennt. Seine
//! Seriennummer steht darin als Name, und deren Anfang nennt das Modell.

use ring::digest::{SHA256, digest};

/// Fingerabdruck des Schlüssels, an dem ein bekannter Drucker wiederzuerkennen ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin([u8; 32]);

impl Pin {
    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        if text.len() != 64 || !text.is_ascii() {
            return None;
        }
        let mut out = [0; 32];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

/// Wer sich gemeldet hat.
#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    /// Geht niemanden etwas an und wird deshalb nirgends angezeigt.
    pub(crate) serial: String,
    pub pin: Pin,
    /// Wie in den Druckerdaten, `None` bei unbekannten Modellen.
    pub model: Option<&'static str>,
}

impl Identity {
    pub fn new(serial: &str, pin: Pin, model: Option<&'static str>) -> Self {
        let serial = serial.to_owned();
        Self { serial, pin, model }
    }

    /// Ein Drucker ohne Ausweis, erkannt an seiner Konfiguration.
    pub fn named(model: Option<&'static str>) -> Self {
        Self::new("", Pin([0; 32]), model)
    }
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({:?})", self.model)
    }
}

/// Anfang der Seriennummer und Modell.
const MODELS: [(&str, &str); 14] = [
    ("00M", "X1 Carbon"),
    ("00W", "X1"),
    ("01P", "P1S"),
    ("01S", "P1P"),
    ("030", "A1 mini"),
    ("039", "A1"),
    ("03W", "X1E"),
    ("093", "H2S"),
    ("094", "H2D"),
    ("20P", "X2D"),
    ("22E", "P2S"),
    ("239", "H2D Pro"),
    ("26A", "A2L"),
    ("31B", "H2C"),
];

/// Die Teile eines Zertifikats, die gebraucht werden.
pub(crate) struct Cert<'a> {
    name: &'a str,
    /// Verfahren des Schlüssels, wie es im Zertifikat steht.
    pub method: &'a [u8],
    pub key: &'a [u8],
    whole_key: &'a [u8],
}

const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const BITS: u8 = 0x03;
const VERSION: u8 = 0xa0;
const COMMON_NAME: [u8; 3] = [0x55, 4, 3];

/// Nimmt das nächste Element vom Anfang: Art und Inhalt.
fn take<'a>(rest: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (kind, first) = (*rest.first()?, *rest.get(1)?);
    let (from, long) = if first < 0x80 {
        (2, usize::from(first))
    } else {
        let count = usize::from(first & 0x7f);
        if !(1..=4).contains(&count) {
            return None;
        }
        let digits = rest.get(2..2 + count)?;
        let long = digits.iter().fold(0, |n, b| n << 8 | usize::from(*b));
        (2 + count, long)
    };
    let inside = rest.get(from..from.checked_add(long)?)?;
    *rest = &rest[from + long..];
    Some((kind, inside))
}

/// Wie [`take`], aber nur für diese Art.
fn expect<'a>(rest: &mut &'a [u8], kind: u8) -> Option<&'a [u8]> {
    take(rest).filter(|e| e.0 == kind).map(|e| e.1)
}

impl<'a> Cert<'a> {
    pub fn read(mut der: &'a [u8]) -> Option<Self> {
        let mut whole = expect(&mut der, SEQUENCE)?;
        let mut body = expect(&mut whole, SEQUENCE)?;
        // Alte Zertifikate nennen keine Version
        if body.first() == Some(&VERSION) {
            take(&mut body)?;
        }
        // Nummer, Verfahren, Aussteller und Gültigkeit
        for _ in 0..4 {
            take(&mut body)?;
        }
        let mut subject = expect(&mut body, SEQUENCE)?;
        let whole_key = expect(&mut body, SEQUENCE)?;
        let mut rest = whole_key;
        let method = expect(&mut rest, SEQUENCE)?;
        // Das erste Byte zählt ungenutzte Bits, bei Schlüsseln immer null
        let key = expect(&mut rest, BITS)?.strip_prefix(&[0])?;
        let mut name = None;
        while let Some(mut set) = expect(&mut subject, SET) {
            let mut pair = expect(&mut set, SEQUENCE)?;
            if take(&mut pair)?.1 == COMMON_NAME {
                name = std::str::from_utf8(take(&mut pair)?.1).ok();
            }
        }
        Some(Self {
            name: name?,
            method,
            key,
            whole_key,
        })
    }

    /// `None`, wenn der Name keine Seriennummer ist. Sie wird Teil einer Adresse, in der
    /// Sonderzeichen eine Bedeutung hätten.
    pub fn identity(&self) -> Option<Identity> {
        let serial = self.name.trim();
        let plain = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
        if !(8..=24).contains(&serial.len()) || !serial.bytes().all(plain) {
            return None;
        }
        let model = MODELS.iter().find(|m| serial.starts_with(m.0));
        let mut pin = [0; 32];
        pin.copy_from_slice(digest(&SHA256, self.whole_key).as_ref());
        Some(Identity::new(serial, Pin(pin), model.map(|m| m.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_certificate_never_crashes() {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut p = rcgen::CertificateParams::default();
        p.distinguished_name = rcgen::DistinguishedName::new();
        p.distinguished_name
            .push(rcgen::DnType::CommonName, "03000TEST000001");
        let der = p.self_signed(&key).unwrap().der().to_vec();
        let id = Cert::read(&der).unwrap().identity().unwrap();
        assert_eq!(id.model, Some("A1 mini"));
        assert_eq!(Pin::from_hex(&id.pin.to_hex()), Some(id.pin));
        assert!(!format!("{id:?}").contains("TEST"));
        for i in 0..der.len() {
            let _ = Cert::read(&der[..i]);
            for v in [0, 0x7f, 0x84, 0xff] {
                let mut b = der.clone();
                b[i] = v;
                let _ = Cert::read(&b).and_then(|c| c.identity());
            }
        }
    }
}
