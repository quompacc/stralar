//! Was das Teil auf dem Druckbett hält: Rand, Umrandung und Floß.

use crate::infill::{Fill, fill};
use crate::order::Kind;
use crate::params::{Params, Pattern};
use crate::plan::LayerPlan;
use crate::region::{Region, Spot, disk};
use crate::support::SupportLayer;
use crate::thin::{dot, far, minus};
use crate::walls::Wall;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brim {
    /// Außen und in Löchern.
    Both,
    Outside,
    /// Nur Scheiben an den Ecken.
    Ears,
}

/// Vorgaben für die Haftung. Längen in Millimetern.
#[derive(Debug, Clone, PartialEq)]
pub struct Adhesion {
    pub brim: Brim,
    /// 0 für keinen Rand.
    pub brim_width: f64,
    /// Luft zwischen Rand und Teil.
    pub brim_gap: f64,
    /// Nur spitzere Ecken bekommen eine Scheibe, in Grad.
    pub ear_angle: f64,
    /// Auf dieser Länge wird die Ecke gemessen.
    pub ear_reach: f64,
    pub skirt_loops: usize,
    /// Schichten der Umrandung.
    pub skirt_layers: usize,
    pub skirt_gap: f64,
    /// Schichten unter dem Teil.
    pub raft: usize,
}

impl Default for Adhesion {
    fn default() -> Self {
        Self {
            brim: Brim::Both,
            brim_width: 0.0,
            brim_gap: 0.1,
            ear_angle: 125.0,
            ear_reach: 1.0,
            skirt_loops: 0,
            skirt_layers: 1,
            skirt_gap: 2.0,
            raft: 0,
        }
    }
}

/// So weit steht das Floß über.
const RAFT_BEYOND: f64 = 3.0;
/// Luft zwischen Floß und Teil, damit es sich lösen lässt.
const RAFT_GAP: f64 = 0.1;

/// Alles, was in dieser Schicht steht, ohne Rand und Umrandung.
fn footprint(l: &LayerPlan) -> Region {
    l.outline.plus(&l.support.area)
}

/// Legt Rand und Umrandung um fertige Schichten.
pub fn surround(plans: &mut [LayerPlan], p: &Params) {
    let a = &p.adhesion;
    let width = p.first_layer_width.unwrap_or(p.line_width);
    let Some(first) = plans.first() else {
        return;
    };
    let foot = footprint(first);
    let brim = brim(&foot, a, width);
    let layers = a.skirt_layers.clamp(1, plans.len());
    if a.skirt_loops > 0 {
        // Eine hohe Umrandung muss auch an dem vorbei, was erst weiter oben herausragt
        let mut spots: Vec<Spot> = foot
            .grown(if brim.is_empty() {
                0.0
            } else {
                a.brim_gap + a.brim_width
            })
            .loops()
            .flatten()
            .collect();
        for l in &plans[1..layers] {
            spots.extend(footprint(l).loops().flatten());
        }
        let hull = Region::new([hull(spots)]);
        for (i, l) in plans[..layers].iter_mut().enumerate() {
            let w = if i == 0 { width } else { p.line_width };
            l.skirt = (0..a.skirt_loops)
                .flat_map(|k| {
                    let by = a.skirt_gap + (k as f64 + 0.5) * width;
                    let loops: Vec<_> = hull.rounded(by, 0.05).loops().collect();
                    loops.into_iter().map(move |l| Wall::ring(l, k, w))
                })
                .collect();
        }
    }
    plans[0].brim = brim;
}

fn brim(foot: &Region, a: &Adhesion, width: f64) -> Vec<Wall> {
    let rings =
        |r: Region, k: usize| -> Vec<Wall> { r.loops().map(|l| Wall::ring(l, k, width)).collect() };
    let foot = if a.brim == Brim::Both {
        foot.clone()
    } else {
        foot.without_holes()
    };
    let count = (a.brim_width / width).round() as usize;
    if a.brim != Brim::Ears {
        // Von außen nach innen, der letzte Ring liegt am Teil an
        return (0..count)
            .rev()
            .flat_map(|k| rings(foot.grown(a.brim_gap + (k as f64 + 0.5) * width), k))
            .collect();
    }
    let disks: Vec<Region> = foot
        .loops()
        .flat_map(|l| corners(&l, a.ear_angle, a.ear_reach))
        .map(|at| disk(at, a.brim_width))
        .collect();
    // Eine Scheibe ganz fertig, dann die nächste
    let ears = Region::all(&disks).minus(&foot.grown(a.brim_gap)).islands();
    ears.iter()
        .flat_map(|ear| (0..count.max(1)).map(move |k| (ear, k)))
        .flat_map(|(ear, k)| rings(ear.grown(-(k as f64 + 0.5) * width), k))
        .collect()
}

/// Ecken, die nach außen zeigen und spitzer sind als `angle` Grad.
fn corners(l: &[Spot], angle: f64, reach: f64) -> Vec<Spot> {
    let n = l.len();
    let walk = |from: usize, step: usize| {
        let (mut at, mut left) = (from, reach);
        for _ in 0..n {
            let next = (at + step) % n;
            let d = far(l[at], l[next]);
            if d >= left {
                let t = left / d;
                return [0, 1].map(|k| l[at][k] + (l[next][k] - l[at][k]) * t);
            }
            left -= d;
            at = next;
        }
        l[at]
    };
    (0..n)
        .filter(|i| {
            let (a, b) = (minus(walk(*i, n - 1), l[*i]), minus(walk(*i, 1), l[*i]));
            let cos = dot(a, b) / (a[0].hypot(a[1]) * b[0].hypot(b[1])).max(1e-12);
            let outward = b[0] * a[1] - b[1] * a[0] > 0.0;
            outward && cos.clamp(-1.0, 1.0).acos().to_degrees() < angle
        })
        .map(|i| l[i])
        .collect()
}

/// Das kleinste Vieleck ohne Einbuchtung um alle Punkte.
fn hull(mut spots: Vec<Spot>) -> Vec<Spot> {
    spots.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut out: Vec<Spot> = Vec::new();
    for back in [false, true] {
        let from = out.len();
        for i in 0..spots.len() {
            let p = spots[if back { spots.len() - 1 - i } else { i }];
            while let [.., a, b] = out[from..] {
                let (u, v) = (minus(b, a), minus(p, a));
                if u[0] * v[1] - u[1] * v[0] > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

/// Stellt alles auf ein Floß. Unten hält es mit breiten Lücken am Bett, die oberste
/// Schicht ist geschlossen.
pub fn on_raft(plans: Vec<LayerPlan>, p: &Params) -> Vec<LayerPlan> {
    let n = p.adhesion.raft;
    let Some(first) = plans.first().filter(|_| n > 0) else {
        return plans;
    };
    let area = footprint(first)
        .rounded(2.0 * RAFT_BEYOND, 0.05)
        .grown(-RAFT_BEYOND);
    let height = |k: usize| {
        if k == 0 {
            p.first_layer_height
        } else {
            p.layer_height
        }
    };
    let mut z = 0.0;
    let mut out: Vec<LayerPlan> = (0..n)
        .map(|k| {
            z += height(k);
            let width = p.width(Kind::Support, k);
            let last = k + 1 == n;
            let lines = fill(
                &area.grown(-width),
                &Fill {
                    density: match k {
                        _ if last => 1.0,
                        0 => 0.7,
                        _ => 0.5,
                    },
                    link: 2.5,
                    ..Fill::full(
                        Pattern::Lines,
                        width,
                        if (n - k).is_multiple_of(2) { 0.0 } else { 90.0 },
                    )
                },
            );
            let ring = area.grown(-width / 2.0);
            let walls = ring.loops().map(|l| Wall::ring(l, 0, width)).collect();
            LayerPlan {
                z,
                height: height(k),
                support: SupportLayer {
                    area: area.clone(),
                    walls,
                    lines,
                    ..SupportLayer::default()
                },
                ..LayerPlan::default()
            }
        })
        .collect();
    out.extend(plans.into_iter().map(|mut l| {
        l.z += z + RAFT_GAP;
        l
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn params(adhesion: Adhesion) -> Params {
        Params {
            adhesion,
            ..Params::default()
        }
    }

    /// Ein Ring unten, darüber eine größere Platte.
    fn plans() -> Vec<LayerPlan> {
        let ring = square(0.0, 0.0, 30.0).minus(&square(5.0, 5.0, 20.0));
        (0..10)
            .map(|i| LayerPlan {
                z: 0.2 * f64::from(i + 1),
                height: 0.2,
                outline: if i < 5 {
                    ring.clone()
                } else {
                    square(-5.0, -5.0, 40.0)
                },
                ..LayerPlan::default()
            })
            .collect()
    }

    fn printed(walls: &[Wall]) -> f64 {
        walls.iter().map(Wall::area).sum()
    }

    #[test]
    fn a_brim_fills_its_width_and_leaves_a_gap() {
        let mut a = Adhesion {
            brim_width: 4.0,
            ..Adhesion::default()
        };
        let mut l = plans();
        surround(&mut l, &params(a.clone()));
        let foot = l[0].outline.grown(0.1);
        let want = foot.grown(4.0).area() - foot.area();
        assert!((printed(&l[0].brim) / want - 1.0).abs() < 0.02);
        for w in &l[0].brim {
            assert!(w.points.iter().all(|p| !foot.contains(*p)));
        }
        assert!(l[1..].iter().all(|l| l.brim.is_empty()));
        a.brim = Brim::Outside;
        let both = printed(&l[0].brim);
        surround(&mut l, &params(a));
        let outer = printed(&l[0].brim);
        assert!((outer - (38.2f64.powi(2) - 30.2f64.powi(2))).abs() < 5.0);
        assert!(both > outer + 200.0);
    }

    #[test]
    fn ears_sit_on_the_four_outer_corners() {
        let mut l = plans();
        let a = Adhesion {
            brim: Brim::Ears,
            brim_width: 5.0,
            ..Adhesion::default()
        };
        surround(&mut l, &params(a));
        assert_eq!(l[0].brim.iter().filter(|w| w.index == 0).count(), 4);
        // Drei Viertel eines Kreises je Ecke
        let want = 4.0 * 0.75 * std::f64::consts::PI * 25.0;
        assert!((printed(&l[0].brim) / want - 1.0).abs() < 0.1);
    }

    #[test]
    fn a_tall_skirt_clears_what_sticks_out_above() {
        for (layers, from) in [(1, 0.0), (usize::MAX, 5.0)] {
            let mut l = plans();
            let a = Adhesion {
                skirt_loops: 2,
                skirt_layers: layers,
                ..Adhesion::default()
            };
            surround(&mut l, &params(a));
            let n = l.iter().filter(|l| !l.skirt.is_empty()).count();
            assert_eq!(n, layers.min(10));
            assert_eq!(l[0].skirt.len(), 2);
            let low = l[0].skirt[0].points.iter().map(|p| p[0]);
            let low = low.fold(f64::MAX, f64::min);
            assert!((low + from + 2.2).abs() < 0.01, "{low}");
        }
    }

    #[test]
    fn a_raft_lifts_everything() {
        let p = params(Adhesion {
            raft: 3,
            ..Adhesion::default()
        });
        let l = on_raft(plans(), &p);
        assert_eq!(l.len(), 13);
        assert!((l[3].z - 0.9).abs() < 1e-9);
        assert!(l[2].outline.is_empty() && !l[2].support.lines.is_empty());
        let foot = l[0].support.area.area();
        // Außen rund herum 3 mm mehr, das Loch in der Mitte 3 mm enger
        let want = 36.0 * 36.0 - 14.0 * 14.0;
        assert!((foot - want).abs() < 15.0, "{foot}");
    }
}
