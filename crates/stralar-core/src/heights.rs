//! Wie hoch jede Schicht wird.

use stralar_mesh::Triangle;

/// Kleinste Schicht als Anteil der gewünschten Höhe, und in Millimetern.
const THINNEST: (f64, f64) = (0.4, 0.04);
/// So viel dicker darf eine Schicht gegenüber der vorigen werden. Ein Sprung wäre zu sehen.
const GROWTH: f64 = 1.3;
/// Fast waagerechte Flächen machen keine Treppe, sie sind eine Stufe.
const FLAT: f64 = 0.98;
/// Höhe der Scheiben, für die Schrägen gemerkt werden, in Millimetern.
const SLAB: f64 = 0.04;

/// Oberkante und Höhe jeder Schicht.
pub fn heights(top: f64, first: f64, height: f64) -> Vec<(f64, f64)> {
    if first <= 0.0 || height <= 0.0 || top <= 0.0 || top.is_nan() {
        return Vec::new();
    }
    // Eine angefangene letzte Schicht zählt ab der halben Höhe
    let more = ((top - first) / height + 0.5 - 1e-6).floor().max(0.0) as usize;
    (0..=more)
        .map(|i| {
            let h = if i == 0 { first } else { height };
            (first + i as f64 * height, h)
        })
        .collect()
}

/// Wie [`heights`], aber an Schrägen dünner: Je flacher die Fläche, desto gröber sähe man
/// sonst die Stufen. `height` ist die größte Höhe. Der Druck endet genau bei `top`.
pub fn fine_heights(triangles: &[Triangle], top: f64, first: f64, height: f64) -> Vec<(f64, f64)> {
    let even = heights(top, first, height);
    if even.len() < 2 {
        return even;
    }
    let least = (THINNEST.0 * height).max(THINNEST.1).min(height);
    let limits = limits(triangles, top, least, height);
    let mut out = vec![even[0]];
    let (mut z, mut last) = (first, height);
    while top - z > least / 2.0 {
        let mut h = height.min(last * GROWTH);
        let from = (z / SLAB) as usize;
        for (k, limit) in limits.iter().enumerate().skip(from) {
            let start = (k as f64 * SLAB - z).max(0.0);
            if start >= h {
                break;
            }
            // Bis an die Schräge heran darf die Schicht noch dick sein
            h = h.min(limit.max(start)).max(least);
        }
        let left = top - z;
        if left < h + least {
            // Den Rest gerecht verteilen, statt eine hauchdünne Schicht übrig zu lassen
            h = if left <= h { left } else { left / 2.0 };
        }
        z += h;
        last = h;
        out.push((z, h));
    }
    out
}

/// Die größte Schichthöhe in jeder Scheibe: Die Stufen einer Schräge stehen dann überall
/// höchstens `least` vor.
fn limits(triangles: &[Triangle], top: f64, least: f64, most: f64) -> Vec<f64> {
    let mut out = vec![most; (top / SLAB).ceil() as usize + 1];
    for [a, b, c] in triangles {
        let side = |p: &[f32; 3]| [0, 1, 2].map(|k| f64::from(p[k] - a[k]));
        let (u, v) = (side(b), side(c));
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let up = n[2].abs() / n[0].hypot(n[1]).hypot(n[2]).max(1e-12);
        let limit = (least / up.max(1e-9)).max(least);
        if up > FLAT || limit >= most {
            continue;
        }
        let slab = |z: f32| (f64::from(z).max(0.0) / SLAB) as usize;
        let (low, high) = (a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]));
        let end = slab(high).min(out.len() - 1);
        for s in out.iter_mut().take(end + 1).skip(slab(low)) {
            *s = s.min(limit);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Senkrecht bis 5 mm, dann um 45° nach innen bis 9 mm.
    fn roof() -> Vec<Triangle> {
        vec![
            [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 5.0]],
            [[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [0.0, 4.0, 9.0]],
        ]
    }

    #[test]
    fn slopes_get_thin_layers_and_the_top_is_exact() {
        let l = fine_heights(&roof(), 9.03, 0.2, 0.2);
        assert!((l[l.len() - 1].0 - 9.03).abs() < 1e-9);
        for w in l.windows(2) {
            assert!((w[1].0 - w[0].0 - w[1].1).abs() < 1e-9);
            assert!(w[1].1 <= w[0].1 * GROWTH + 1e-9 && w[1].1 >= 0.04 && w[1].1 <= 0.2 + 1e-9);
        }
        for (z, h) in &l {
            assert!(*z > 4.99 || (h - 0.2).abs() < 1e-9, "{z} {h}");
            assert!(*z < 5.2 || *z > 8.9 || (h - 0.08 * 2f64.sqrt()).abs() < 1e-6);
        }
    }

    #[test]
    fn a_block_keeps_even_layers() {
        let block: Vec<Triangle> = vec![[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 8.0]]];
        let (a, b) = (fine_heights(&block, 8.0, 0.2, 0.2), heights(8.0, 0.2, 0.2));
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).all(|(a, b)| (a.0 - b.0).abs() < 1e-6));
    }
}
