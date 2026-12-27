//! Aufgemalte Stellen, verteilt auf die Schichten.

use crate::region::{Region, Spot};
use stralar_mesh::Triangle;

/// Bemalte Dreiecke eines ganzen Drucks.
#[derive(Debug, Clone, Default)]
pub struct Painted {
    /// Unterseiten, die gestützt werden sollen und die frei bleiben.
    pub held: Vec<Triangle>,
    pub bare: Vec<Triangle>,
    /// Außenflächen, an denen die Naht liegen soll und an denen nicht.
    pub seam: Vec<Triangle>,
    pub no_seam: Vec<Triangle>,
}

/// Was davon eine Schicht betrifft.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    pub held: Region,
    pub bare: Region,
    pub seam: SeamMarks,
}

/// Linien, an denen bemalte Außenflächen eine Schicht treffen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeamMarks {
    pub here: Vec<[Spot; 2]>,
    pub never: Vec<[Spot; 2]>,
}

/// Fängt die Rundung zwischen Bemalung und Umriss auf, in mm.
const SLACK: f64 = 0.05;

/// `layers` sind Oberkante und Höhe. Ohne Bemalung kommt nichts zurück.
pub fn marks(painted: &Painted, layers: &[(f64, f64)]) -> Vec<Marks> {
    let lists = [
        &painted.held,
        &painted.bare,
        &painted.seam,
        &painted.no_seam,
    ];
    if lists.iter().all(|l| l.is_empty()) {
        return Vec::new();
    }
    let planes: Vec<f64> = layers.iter().map(|(z, h)| z - h / 2.0).collect();
    let [held, bare] = [&painted.held, &painted.bare].map(|t| exposed(t, &planes, false));
    let [here, never] = [&painted.seam, &painted.no_seam].map(|t| lines(t, &planes));
    let areas = held.into_iter().zip(bare);
    let seams = here.into_iter().zip(never);
    areas
        .zip(seams)
        .map(|((held, bare), (here, never))| Marks {
            held,
            bare,
            seam: SeamMarks { here, never },
        })
        .collect()
}

fn span(t: &Triangle) -> [f64; 2] {
    let z = t.map(|p| f64::from(p[2]));
    [z[0].min(z[1]).min(z[2]), z[0].max(z[1]).max(z[2])]
}

/// Je Schicht der Schatten der Flächen, die sie frei lässt. Bei Unterseiten liegen sie
/// zwischen dem Schnitt darunter und ihrem eigenen: Genau dort steht diese Schicht über die
/// vorige hinaus. Bei Oberseiten (`up`) zwischen ihrem und dem darüber.
pub(crate) fn exposed(triangles: &[Triangle], planes: &[f64], up: bool) -> Vec<Region> {
    let mut found: Vec<Vec<Vec<Spot>>> = vec![Vec::new(); planes.len()];
    for t in triangles {
        let [low, high] = span(t);
        let from = planes.partition_point(|z| *z < low);
        for i in from.saturating_sub(usize::from(up))..planes.len() {
            let [under, over] = if up {
                [planes[i], planes.get(i + 1).copied().unwrap_or(f64::MAX)]
            } else {
                [if i == 0 { f64::MIN } else { planes[i - 1] }, planes[i]]
            };
            if under >= high {
                break;
            }
            let mut piece: Vec<[f64; 3]> = t.iter().map(|p| p.map(f64::from)).collect();
            piece = half(&piece, under, 1.0);
            piece = half(&piece, over, -1.0);
            let mut flat: Vec<Spot> = piece.iter().map(|p| [p[0], p[1]]).collect();
            if !up {
                // Unterseiten laufen von oben gesehen andersherum
                flat.reverse();
            }
            found[i].push(flat);
        }
    }
    found
        .into_iter()
        .map(|loops| Region::new(loops).grown(SLACK))
        .collect()
}

/// Der Teil eines Vielecks über (`side` 1) oder unter (−1) einer Höhe.
fn half(shape: &[[f64; 3]], z: f64, side: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(shape.len() + 1);
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        let (da, db) = ((a[2] - z) * side, (b[2] - z) * side);
        if da >= 0.0 {
            out.push(*a);
        }
        if da * db < 0.0 {
            let k = da / (da - db);
            out.push(std::array::from_fn(|n| a[n] + (b[n] - a[n]) * k));
        }
    }
    out
}

/// Je Schicht die Schnittlinien.
pub(crate) fn lines(triangles: &[Triangle], planes: &[f64]) -> Vec<Vec<[Spot; 2]>> {
    let mut out = vec![Vec::new(); planes.len()];
    for t in triangles {
        let [low, high] = span(t);
        let from = planes.partition_point(|z| *z < low);
        for (z, found) in planes[from..].iter().zip(&mut out[from..]) {
            if *z > high {
                break;
            }
            let ends: Vec<Spot> = (0..3)
                .filter_map(|k| {
                    let [a, b] = [t[k], t[(k + 1) % 3]].map(|p| p.map(f64::from));
                    let k = (z - a[2]) / (b[2] - a[2]);
                    ((a[2] >= *z) != (b[2] >= *z))
                        .then(|| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k])
                })
                .collect();
            if let [a, b] = ends[..] {
                found.push([a, b]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heights;

    #[test]
    fn a_flat_underside_belongs_to_the_layer_it_starts() {
        let painted = Painted {
            held: vec![[[0.0, 0.0, 2.0], [0.0, 10.0, 2.0], [10.0, 0.0, 2.0]]],
            ..Painted::default()
        };
        let m = marks(&painted, &heights(4.0, 0.2, 0.2));
        let with: Vec<usize> = (0..m.len()).filter(|i| !m[*i].held.is_empty()).collect();
        assert_eq!(with, [10]);
        assert!((m[10].held.area() - 50.0).abs() < 3.0);
    }

    #[test]
    fn a_slope_is_spread_over_its_layers_without_loss() {
        let painted = Painted {
            bare: vec![[[0.0, 0.0, 1.0], [0.0, 10.0, 1.0], [10.0, 0.0, 3.0]]],
            ..Painted::default()
        };
        let m = marks(&painted, &heights(4.0, 0.2, 0.2));
        let all = Region::all(m.iter().map(|m| &m.bare));
        assert!((all.area() - 50.0).abs() < 3.0, "{}", all.area());
        assert!(m[..5].iter().chain(&m[16..]).all(|m| m.bare.is_empty()));
        assert!(marks(&Painted::default(), &heights(4.0, 0.2, 0.2)).is_empty());
    }
}
