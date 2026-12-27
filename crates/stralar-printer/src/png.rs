//! Schreibt Bilder als PNG, für die Vorschau auf dem Display des Druckers.

use crate::camera::Picture;
use miniz_oxide::deflate::compress_to_vec_zlib;

/// Prüfsumme, die PNG und ZIP gemeinsam haben, über mehrere Stücke hinweg.
pub fn crc(pieces: &[&[u8]]) -> u32 {
    static TABLE: [u32; 256] = {
        let (mut table, mut i) = ([0; 256], 0);
        while i < 256 {
            let (mut n, mut k) = (i as u32, 0);
            while k < 8 {
                n = n >> 1 ^ if n & 1 == 1 { 0xedb8_8320 } else { 0 };
                k += 1;
            }
            table[i] = n;
            i += 1;
        }
        table
    };
    let all = pieces.iter().copied().flatten();
    !all.fold(!0, |c, b| c >> 8 ^ TABLE[(c as u8 ^ b) as usize])
}

pub fn png(p: &Picture) -> Vec<u8> {
    let mut lines = Vec::with_capacity(p.pixels.len() + p.height as usize);
    for line in p.pixels.chunks((p.width as usize * 4).max(1)) {
        // Jeder Punkt als Unterschied zum linken, das packt sich besser
        lines.push(1);
        lines.extend(&line[..line.len().min(4)]);
        lines.extend(
            line.iter()
                .skip(4)
                .zip(line)
                .map(|(b, a)| b.wrapping_sub(*a)),
        );
    }
    let mut head = [p.width.to_be_bytes(), p.height.to_be_bytes()].concat();
    // 8 Bit je Farbe, mit Deckkraft
    head.extend([8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, body) in [
        (b"IHDR", head),
        (b"IDAT", compress_to_vec_zlib(&lines, 6)),
        (b"IEND", Vec::new()),
    ] {
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(name);
        out.extend(&body);
        out.extend(crc(&[name, &body]).to_be_bytes());
    }
    out
}

/// Verkleinert auf den `k`-ten Teil, jeder Punkt ist der Mittelwert seiner Fläche.
pub fn smaller(p: &Picture, k: u32) -> Picture {
    let (width, height) = (p.width / k, p.height / k);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let mut sum = [0u32; 4];
        for i in 0..k * k {
            let at = ((y * k + i / k) * p.width + x * k + i % k) as usize * 4;
            let alpha = u32::from(p.pixels[at + 3]);
            // Durchsichtige Punkte haben keine Farbe, die zählen dürfte
            for c in 0..3 {
                sum[c] += u32::from(p.pixels[at + c]) * alpha;
            }
            sum[3] += alpha;
        }
        let color = |c: usize| (sum[c] / sum[3].max(1)) as u8;
        pixels.extend([color(0), color(1), color(2), (sum[3] / (k * k)) as u8]);
    }
    Picture {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_small_pictures_are_right() {
        assert_eq!(crc(&[b"1234", b"56789"]), 0xcbf4_3926);
        let p = Picture {
            width: 2,
            height: 2,
            pixels: [
                [200, 0, 0, 255],
                [100, 0, 0, 255],
                [9, 9, 9, 0],
                [9, 9, 9, 0],
            ]
            .concat(),
        };
        assert_eq!(smaller(&p, 2).pixels, [150, 0, 0, 127]);
    }
}
