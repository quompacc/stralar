//! Vase: Die Außenwand steigt ohne Absatz und ohne Naht wie eine Schraube.

use crate::bead::{Bead, mix};
use crate::plan::LayerPlan;
use crate::region::Region;
use crate::seam::nearest;
use crate::thin::far;
use crate::walls::Wall;

/// Weiter von der Runde darunter entfernt gibt es keinen Übergang, in Bahnbreiten.
const REACH: f64 = 2.0;
/// Längere Stücke werden geteilt, damit der Übergang gleichmäßig läuft.
const STEP: f64 = 2.0;
/// Kleinere Stücke einer Schicht sind Splitter aus dem Netz, in mm².
const SPLINTER: f64 = 0.5;

/// Ob eine einzige Wand für das ganze Teil reicht: Jede Schicht ist aus einem Stück.
pub fn vase_fits<'a>(layers: impl IntoIterator<Item = &'a Region>) -> bool {
    layers.into_iter().all(|r| {
        let islands = r.without_holes().islands();
        islands.iter().filter(|r| r.area() > SPLINTER).count() <= 1
    })
}

/// Merkt vor, welche Schichten steigen: alle über dem Boden mit genau einer Wand.
pub fn mark(plans: &mut [LayerPlan], bottom: usize) {
    // Die erste Schicht liegt immer flach auf
    for l in plans.iter_mut().skip(bottom.max(1)) {
        let mut walls = l.walls();
        let one = walls.next().is_some_and(|w| w.closed) && walls.next().is_none();
        drop(walls);
        l.spiral = one;
    }
}

/// Eine steigende Runde und was darunter liegt.
#[derive(Clone, Copy)]
pub struct Turn<'a> {
    below: Option<&'a Wall>,
    /// Darunter ist es flach.
    first: bool,
    /// Darüber kommt nichts Steigendes mehr.
    last: bool,
}

impl<'a> Turn<'a> {
    pub fn of(plans: &'a [LayerPlan], i: usize) -> Option<Self> {
        plans[i].spiral.then(|| {
            let below = i.checked_sub(1).map(|i| &plans[i]);
            Self {
                below: below.and_then(|l| l.walls().find(|w| w.index == 0)),
                first: below.is_none_or(|l| !l.spiral),
                last: plans.get(i + 1).is_none_or(|l| !l.spiral),
            }
        })
    }

    /// Hebt einen geschlossenen Ring auf seiner Länge um eine Schicht an. Dabei geht er von
    /// der Form der Runde darunter in seine eigene über.
    pub fn climb(&self, ring: &[Bead]) -> Vec<Bead> {
        let length: f64 = ring.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
        let mut out = Vec::new();
        let mut upto = 0.0;
        let mut add = |b: &Bead, gone: f64| {
            let rise = (gone / length).min(1.0);
            let mut b = Bead {
                rise,
                // Über dem flachen Boden ist am Anfang noch gar kein Platz
                flow: if self.first { rise } else { 1.0 },
                ..*b
            };
            if let Some(w) = self.below.filter(|w| w.closed) {
                let (_, _, away, at) = nearest(&w.points, b.at);
                if away < REACH * b.width {
                    b.at = [0, 1].map(|k| at[k] + (b.at[k] - at[k]) * rise);
                }
            }
            out.push(b);
        };
        for w in ring.windows(2) {
            let d = far(w[0].at, w[1].at);
            let n = (d / STEP).ceil().max(1.0) as usize;
            for k in 0..n {
                let share = k as f64 / n as f64;
                add(&mix(&w[0], &w[1], share), upto + d * share);
            }
            upto += d;
        }
        out.extend(ring.last().map(|b| Bead { rise: 1.0, ..*b }));
        if self.last {
            // Die letzte Runde bleibt oben und füllt, was die Schräge offen lässt
            let mut gone = 0.0;
            for w in ring.windows(2) {
                gone += far(w[0].at, w[1].at);
                out.push(Bead {
                    flow: (1.0 - gone / length).max(0.0),
                    ..w[1]
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Watch;
    use crate::cut::tests::cuboid;
    use crate::{Kind, Params, cut, heights, order, plan};

    #[test]
    fn a_vase_is_one_climbing_line_with_the_right_volume() {
        let cuts = cut(
            &cuboid([0.0, 0.0, 0.0], [20.0, 20.0, 6.0]),
            &heights(6.0, 0.2, 0.2),
            Watch::idle(),
        )
        .unwrap();
        assert!(vase_fits(cuts.iter().map(|c| &c.region)));
        let p = Params {
            walls: 1,
            adaptive_walls: false,
            top_layers: 0,
            bottom_layers: 3,
            density: 0.0,
            vase: true,
            ..Params::default()
        };
        let steps = order(&plan(&cuts, &p, Watch::idle()).unwrap(), &p, Watch::idle()).unwrap();
        assert!(steps[2].iter().any(|s| s.path.kind != Kind::OuterWall));
        let mut at = None;
        let mut volume = 0.0;
        for (i, l) in steps.iter().enumerate().skip(3) {
            assert_eq!(l.len(), 1, "layer {i}");
            let b = &l[0].path.beads;
            // Hier geht es genau da weiter, wo die Runde darunter aufhört
            assert!(b[0].rise == 0.0 && at.is_none_or(|at| far(at, b[0].at) < 1e-6));
            assert!(b.is_sorted_by(|a, b| a.rise <= b.rise));
            at = b.last().map(|b| b.at);
            let area = |w: &[Bead]| far(w[0].at, w[1].at) * (w[0].flow + w[1].flow) / 2.0;
            volume += b.windows(2).map(area).sum::<f64>();
        }
        // 27 Runden, und die Schräge am Anfang und am Ende ergibt zusammen genau diese
        let ring = 4.0 * 19.6;
        assert!((volume / ring - 27.0).abs() < 0.05, "{}", volume / ring);
        let two = [[0.0, 0.0], [9.0, 0.0]].map(|[x, y]| crate::region::square(x, y, 5.0));
        assert!(!vase_fits([&two[0].plus(&two[1])]));
    }
}
