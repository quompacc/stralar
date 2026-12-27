//! MD5, nur weil die Anmeldung an der Kamera und das Druckpaket es vorschreiben. Schützt hier
//! nichts: Die Verbindung ist schon verschlüsselt.

const TURNS: [[u32; 4]; 4] = [
    [7, 12, 17, 22],
    [5, 9, 14, 20],
    [4, 11, 16, 23],
    [6, 10, 15, 21],
];

/// Die Prüfsumme als Text aus Sechzehnerziffern.
pub fn md5(text: &str) -> String {
    let mut all = text.as_bytes().to_vec();
    let bits = (all.len() as u64) * 8;
    all.push(0x80);
    all.resize(all.len().next_multiple_of(64), 0);
    if all.len() < text.len() + 9 {
        all.resize(all.len() + 64, 0);
    }
    let end = all.len() - 8;
    all[end..].copy_from_slice(&bits.to_le_bytes());
    let mut sum = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in all.as_chunks::<64>().0 {
        let word = |i: usize| u32::from_le_bytes(std::array::from_fn(|k| block[4 * i + k]));
        let [mut a, mut b, mut c, mut d] = sum;
        for i in 0..64 {
            let (mix, at) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let salt = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let x = [a, mix, salt, word(at)]
                .into_iter()
                .fold(0, u32::wrapping_add);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(x.rotate_left(TURNS[i / 16][i % 4]));
        }
        for (s, v) in sum.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let bytes = sum.into_iter().flat_map(u32::to_le_bytes);
    bytes.map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sums() {
        assert_eq!(md5(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5("message digest"), "f96b697d7cb7938d525a2f31aaf161d0");
        // Um die Grenze eines Blocks herum
        assert_eq!(md5(&"a".repeat(55)), "ef1772b6dff9a122358552954ad0df65");
        assert_eq!(md5(&"a".repeat(56)), "3b0c8ac703f828b04c6c197006d17218");
        assert_eq!(md5(&"a".repeat(64)), "014842d480b571495a4a0363793f7367");
    }
}
