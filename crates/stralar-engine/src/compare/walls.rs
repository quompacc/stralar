//! Vergleicht die Wände mit wechselnder Breite. Weil beide Kerne sie anders
//! aufteilen, zählt hier nicht die Länge, sondern was von der Fläche leer bleibt
//! und was doppelt gedruckt wird.

use super::{job, models, old, run, spot};
use serde_json::Value;
use stralar_core::{Region, Sample, Wall};
use stralar_mesh::Triangle;

/// Abstand der Messpunkte in Millimetern.
const GRID: f64 = 0.06;
/// Versatz des Rasters, damit kein Messpunkt genau auf einer Kante liegt.
const SHIFT: f64 = 0.43;

fn old_walls(layer: &Value) -> Vec<Wall> {
    let list = layer["perimeters"].as_array().unwrap();
    list.iter()
        .map(|w| {
            let points: Vec<_> = w["points"].as_array().unwrap().iter().map(spot).collect();
            let one = w["lineWidth"].as_f64().unwrap();
            let widths = w["widths"].as_array().map_or_else(
                || vec![one; points.len()],
                |l| l.iter().map(|w| w.as_f64().unwrap()).collect(),
            );
            Wall {
                points,
                widths,
                index: 0,
                closed: w["closed"].as_bool().unwrap_or(true),
            }
        })
        .collect()
}

/// Leere und doppelt bedruckte Fläche von `band` in mm².
fn cover(band: &Region, walls: &[Wall]) -> [f64; 2] {
    let Some((min, max)) = band.bounds() else {
        return [0.0; 2];
    };
    let n = [0, 1].map(|k| ((max[k] - min[k]) / GRID).ceil() as usize);
    // Je Messpunkt, wie viele Raupen ihn treffen, und welche zuletzt
    let mut hits = vec![(0u8, u32::MAX); n[0] * n[1]];
    for (id, w) in walls.iter().enumerate() {
        for ([a, b], [v, u]) in w.pieces() {
            let r = (v + u) / 4.0;
            let d = [b[0] - a[0], b[1] - a[1]];
            let square = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
            let range = |k: usize| {
                let low = (a[k].min(b[k]) - r - min[k]) / GRID - 1.0;
                let high = (a[k].max(b[k]) + r - min[k]) / GRID;
                low.max(0.0) as usize..(high.max(0.0) as usize + 1).min(n[k])
            };
            for i in range(0) {
                for j in range(1) {
                    let p = [
                        min[0] + (i as f64 + SHIFT) * GRID,
                        min[1] + (j as f64 + SHIFT) * GRID,
                    ];
                    let share = (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
                    let share = (share / square).clamp(0.0, 1.0);
                    let off = (p[0] - a[0] - d[0] * share).hypot(p[1] - a[1] - d[1] * share);
                    let hit = &mut hits[i * n[1] + j];
                    if off < r && hit.1 != id as u32 {
                        *hit = (hit.0.saturating_add(1), id as u32);
                    }
                }
            }
        }
    }
    let mut out = [0.0; 2];
    for i in 0..n[0] {
        for j in 0..n[1] {
            let count = hits[i * n[1] + j].0;
            let p = [
                min[0] + (i as f64 + SHIFT) * GRID,
                min[1] + (j as f64 + SHIFT) * GRID,
            ];
            if count != 1 && band.contains(p) {
                out[usize::from(count > 1)] += GRID * GRID;
            }
        }
    }
    out
}

#[test]
fn walls_leave_less_empty_and_print_less_twice_than_before() {
    let mut bad = Vec::new();
    for part in models() {
        let name = part.name.clone();
        let job = job(part, "arachne");
        let triangles: Vec<Triangle> = job.parts[0].placed().collect();
        let Some((old, _)) = old(&job, &triangles) else {
            return;
        };
        let (new, ms) = run(&job, &triangles, Sample::Top);
        // Ohne die erste Schicht mit ihren breiteren Bahnen
        let n = old.len().min(new.len());
        let some: Vec<usize> = (1..n).step_by((n / 12).max(1)).collect();
        let p = job.params();
        let depth = p.shell(false).band() - 0.05;
        let sums: Vec<[f64; 5]> = std::thread::scope(|scope| {
            let hands: Vec<_> = some
                .iter()
                .map(|i| {
                    let (old, new) = (&old[*i], &new[*i]);
                    scope.spawn(move || {
                        let band = new.outline.minus(&new.outline.grown(-depth));
                        let [a, b] = cover(&band, &old_walls(old));
                        let [c, d] = cover(&band, &new.walls);
                        [a, b, c, d, band.area()]
                    })
                })
                .collect();
            hands.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let sum = |k: usize| sums.iter().map(|s| s[k]).sum::<f64>();
        let share = |k: usize| sum(k) / sum(4) * 100.0;
        let [a, b, c, d] = [0, 1, 2, 3].map(share);
        println!(
            "{name}: leer alt {a:.2} % neu {c:.2} %, doppelt alt {b:.2} % neu {d:.2} %, {ms:.0} ms"
        );
        for (i, s) in some.iter().zip(&sums) {
            if s[2] + s[3] > 0.05 * s[4] {
                println!(
                    "  Schicht {i}: leer {:.2} doppelt {:.2} von {:.1} mm²",
                    s[2], s[3], s[4]
                );
            }
        }
        // Was am Raster liegt, trifft beide
        if c > a + 0.3 || d > b + 0.3 || c > 2.0 || d > 2.0 {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
