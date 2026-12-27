//! Liest ZIP-Archive, so weit 3MF sie braucht. Alles bleibt im Speicher.

use miniz_oxide::inflate::decompress_to_vec_with_limit;

/// Mehr darf eine Datei im Archiv ausgepackt nicht haben, in Byte. Ein winziges Archiv kann
/// sonst den ganzen Speicher füllen.
const MOST: usize = 2 << 30;

/// Ein Archiv und sein Verzeichnis.
pub struct Zip<'a> {
    bytes: &'a [u8],
    files: Vec<File>,
}

struct File {
    name: String,
    method: u16,
    locked: bool,
    crc: u32,
    packed: usize,
    size: usize,
    at: usize,
}

fn number(b: &[u8], at: usize, count: usize) -> Option<u64> {
    let b = b.get(at..at.checked_add(count)?)?;
    Some(b.iter().rev().fold(0, |n, v| n << 8 | u64::from(*v)))
}

fn place(b: &[u8], at: usize, count: usize) -> Option<usize> {
    number(b, at, count)?.try_into().ok()
}

impl<'a> Zip<'a> {
    /// `None`, wenn das Verzeichnis fehlt oder nicht stimmt.
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        // Das Verzeichnis steht am Ende, dahinter kann noch ein Kommentar folgen
        let from = bytes.len().saturating_sub(22 + 0xffff);
        let end = bytes[from..].windows(4).rposition(|w| w == b"PK\x05\x06")? + from;
        let (mut count, mut at) = (place(bytes, end + 10, 2)?, place(bytes, end + 16, 4)?);
        if count == 0xffff || at == 0xffff_ffff {
            // Große Archive führen die Zahlen an anderer Stelle
            let note = end.checked_sub(20)?;
            if number(bytes, note, 4)? != 0x0706_4b50 {
                return None;
            }
            let more = place(bytes, note + 8, 8)?;
            count = place(bytes, more.checked_add(32)?, 8)?;
            at = place(bytes, more.checked_add(48)?, 8)?;
        }
        let mut files = Vec::new();
        for _ in 0..count {
            let head = bytes.get(at..at.checked_add(46)?)?;
            if !head.starts_with(b"PK\x01\x02") {
                return None;
            }
            let [name, extra, note] = [28, 30, 32].map(|k| place(head, k, 2));
            let (name, extra) = (at + 46 + name?, extra?);
            let mut f = File {
                name: String::from_utf8_lossy(bytes.get(at + 46..name)?).into_owned(),
                method: number(head, 10, 2)? as u16,
                locked: number(head, 8, 2)? & 1 == 1,
                crc: number(head, 16, 4)? as u32,
                packed: place(head, 20, 4)?,
                size: place(head, 24, 4)?,
                at: place(head, 42, 4)?,
            };
            f.widen(bytes.get(name..name + extra)?);
            files.push(f);
            at = name + extra + note?;
        }
        Some(Self { bytes, files })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| f.name.as_str())
    }

    /// Der Inhalt einer Datei, ausgepackt und geprüft. Groß und klein ist gleich.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let name = name.trim_start_matches('/');
        let f = self
            .files
            .iter()
            .find(|f| f.name.trim_start_matches('/').eq_ignore_ascii_case(name))?;
        let head = self.bytes.get(f.at..f.at.checked_add(30)?)?;
        if !head.starts_with(b"PK\x03\x04") || f.locked || f.size > MOST {
            return None;
        }
        let from = f.at + 30 + place(head, 26, 2)? + place(head, 28, 2)?;
        let packed = self.bytes.get(from..from.checked_add(f.packed)?)?;
        let out = match f.method {
            0 => packed.to_vec(),
            8 => decompress_to_vec_with_limit(packed, f.size).ok()?,
            _ => return None,
        };
        (out.len() == f.size && crc(&out) == f.crc).then_some(out)
    }
}

impl File {
    /// Trägt die Zahlen nach, die nicht in vier Byte passen.
    fn widen(&mut self, extra: &[u8]) {
        let mut at = 0;
        while let (Some(kind), Some(long)) = (number(extra, at, 2), place(extra, at + 2, 2)) {
            at += 4;
            if kind == 1 {
                let mut k = at;
                for v in [&mut self.size, &mut self.packed, &mut self.at] {
                    if *v == 0xffff_ffff
                        && let Some(real) = place(extra, k, 8)
                    {
                        *v = real;
                        k += 8;
                    }
                }
            }
            at += long;
        }
    }
}

/// Prüfsumme CRC-32.
pub fn crc(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 == 1 {
                    c >> 1 ^ 0xedb8_8320
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !bytes
        .iter()
        .fold(!0, |c, b| c >> 8 ^ TABLE[(c as u8 ^ b) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    }
}
