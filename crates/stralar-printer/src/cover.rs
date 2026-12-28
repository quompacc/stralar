//! Vorschaubilder in einer G-Code-Datei, wie Mainsail und die Anzeige am Drucker sie lesen.

use crate::camera::Picture;
use crate::png::{png, smaller};

/// Zeichen je Zeile, so viele wie bei anderen Slicern.
const WIDE: usize = 78;

/// Der G-Code mit dem Bild am Anfang, groß und für kleine Anzeigen.
pub fn with_cover(gcode: &str, p: &Picture) -> String {
    let mut out = String::with_capacity(gcode.len() + 256 * 1024);
    for p in [smaller(p, 16), smaller(p, 2)] {
        let text = base64(&png(&p));
        out.push_str(&format!(
            "; thumbnail begin {}x{} {}\n",
            p.width,
            p.height,
            text.len()
        ));
        for line in text.as_bytes().chunks(WIDE) {
            out.push_str("; ");
            out.extend(line.iter().map(|b| char::from(*b)));
            out.push('\n');
        }
        out.push_str("; thumbnail end\n");
    }
    out.push_str(gcode);
    out
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let all = (0..3).fold(0u32, |n, i| {
            n << 8 | u32::from(c.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            let sign = SIGNS[(all >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= c.len() { char::from(sign) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_as_everywhere() {
        let all = ["", "f", "fo", "foo", "foob", "fooba", "foobar"].map(|t| base64(t.as_bytes()));
        let want = [
            "", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy",
        ];
        assert_eq!(all, want);
    }

    #[test]
    fn the_cover_says_how_long_it_is() {
        let p = Picture {
            width: 512,
            height: 512,
            pixels: (0..512 * 512 * 4).map(|i| (i * 7 % 251) as u8).collect(),
        };
        let text = with_cover("G28\n", &p);
        assert!(text.ends_with("; thumbnail end\nG28\n"));
        let mut sizes = Vec::new();
        for part in text.split("; thumbnail begin ").skip(1) {
            let (head, rest) = part.split_once('\n').unwrap();
            let body = rest.split("; thumbnail end").next().unwrap();
            let letters: usize = body.lines().map(|l| l.len() - 2).sum();
            let (size, count) = head.split_once(' ').unwrap();
            assert_eq!(count.parse::<usize>().unwrap(), letters);
            sizes.push(size);
        }
        assert_eq!(sizes, ["32x32", "256x256"]);
    }
}
