//! Schreibt ZIP-Archive, die Hülle von 3MF.

use crate::png::crc;
use miniz_oxide::deflate::compress_to_vec;

/// Packt alle Dateien. Größer als 4 GB kann ein Archiv dieser Art nicht sein, dann `None`.
pub fn zip(files: &[(&str, Vec<u8>)]) -> Option<Vec<u8>> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let packed = compress_to_vec(content, 6);
        let at = u32::try_from(out.len()).ok()?;
        let mut about = Vec::new();
        // Fassung 2.0, Namen in UTF-8, Verfahren 8. Der Tag bleibt der erste, den ZIP kennt
        for n in [20u16, 0x800, 8, 0, 0x21] {
            about.extend(n.to_le_bytes());
        }
        about.extend(crc(&[content]).to_le_bytes());
        for n in [packed.len(), content.len()] {
            about.extend(u32::try_from(n).ok()?.to_le_bytes());
        }
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = u32::try_from(out.len()).ok()?;
    let count = u16::try_from(files.len()).ok()?.to_le_bytes();
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([count, count].concat());
    out.extend(u32::try_from(list.len()).ok()?.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    Some(out)
}
