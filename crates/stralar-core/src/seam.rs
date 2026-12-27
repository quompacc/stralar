//! Die Naht: wo eine geschlossene Außenwand beginnt und endet.
//!
//! Dort bleibt immer eine kleine Spur. Sie fällt am wenigsten auf, wenn sie in einer
//! Ecke liegt und über alle Schichten eine gerade Linie bildet.

use crate::plan::LayerPlan;
use crate::region::{Region, Spot};
use crate::thin::{dot, far, minus};
use crate::walls::Wall;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamAt {
    /// Eine Linie über alle Schichten, möglichst in einer Ecke.
    Aligned,
    /// Wo die Düse gerade ist.
    Nearest,
    /// Je Schicht in der schärfsten Ecke.
    Sharpest,
    Back,
    Random,
}

/// Anfang und Ende der Wand laufen schräg übereinander, statt aneinanderzustoßen.
#[derive(Debug, Clone, PartialEq)]
pub struct Scarf {
    pub outer_only: bool,
    /// Höhe am Anfang, Anteil der Schichthöhe.
    pub from: f64,
    pub length: f64,
    /// Nur wo die Wand mindestens so flach weiterläuft, in Grad. 180 ist gerade.
    pub angle: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seam {
    pub at: SeamAt,
    /// Nicht dort anfangen, wo darunter nichts ist.
    pub off_overhangs: bool,
    pub scarf: Option<Scarf>,
}

impl Default for Seam {
    fn default() -> Self {
        Self {
            at: SeamAt::Aligned,
            off_overhangs: false,
            scarf: None,
        }
    }
}

/// Auf dieser Länge wird gemessen, wie scharf eine Ecke ist.
const REACH: f64 = 1.0;
/// Flachere Knicke sind keine Ecke, in Grad.
const CORNER: f64 = 25.0;
/// Weiter darf die Naht zur nächsten Schicht nicht springen.
const JUMP: f64 = 1.5;
/// In diesem Umkreis zieht eine Ecke die Naht an.
const SNAP: f64 = 0.8;
/// Vorteil einer Innenecke, in Grad. Darin ist die Naht kaum zu sehen.
const INNER: f64 = 30.0;

/// Eine Außenwand mit allem, was für die Wahl der Naht zählt.
struct Loop {
    points: Vec<Spot>,
    low: Spot,
    high: Spot,
    /// Ecken und wie gut sich eine Naht dort versteckt.
    corners: Vec<(f64, Spot)>,
}

/// Wie weit die Wand bei Punkt `i` abknickt, in Grad. Nach außen positiv.
pub fn turn(points: &[Spot], i: usize) -> f64 {
    let n = points.len();
    let walk = |step: usize| {
        let (mut at, mut left) = (i, REACH);
        for _ in 0..n {
            let next = (at + step) % n;
            let d = far(points[at], points[next]);
            if d >= left {
                let t = left / d;
                return [0, 1].map(|k| points[at][k] + (points[next][k] - points[at][k]) * t);
            }
            left -= d;
            at = next;
        }
        points[at]
    };
    let (a, b) = (minus(points[i], walk(n - 1)), minus(walk(1), points[i]));
    (a[0] * b[1] - a[1] * b[0]).atan2(dot(a, b)).to_degrees()
}

impl Loop {
    /// `below` ist die Schicht darunter, wenn die Naht nicht überhängen soll.
    fn new(w: &Wall, below: Option<&Region>) -> Self {
        let points = w.points.clone();
        let held = |p: Spot| below.is_none_or(|b| b.contains(p));
        let corners = (0..points.len())
            .filter_map(|i| {
                let t = turn(&points, i);
                let hides = t.abs() + if t < 0.0 { INNER } else { 0.0 };
                (t.abs() >= CORNER && held(points[i])).then_some((hides, points[i]))
            })
            .collect();
        let bound =
            |k: usize, f: fn(f64, f64) -> f64| points.iter().map(|p| p[k]).reduce(f).unwrap_or(0.0);
        Self {
            low: [bound(0, f64::min), bound(1, f64::min)],
            high: [bound(0, f64::max), bound(1, f64::max)],
            points,
            corners,
        }
    }

    /// Die beste Ecke. Bei fast gleich guten die hintere, dann die linke.
    fn sharpest(&self) -> Option<(f64, Spot)> {
        let rank = |c: &(f64, Spot)| (c.0 / 10.0).round();
        let best = self.corners.iter().map(rank).reduce(f64::max)?;
        let same = self.corners.iter().filter(|c| rank(c) == best);
        let at = rearmost(same.map(|c| c.1))?;
        Some((best * 10.0, at))
    }

    fn back(&self, below: Option<&Region>) -> Spot {
        let held = |p: &&Spot| below.is_none_or(|b| b.contains(**p));
        rearmost(self.points.iter().filter(held).copied())
            .or_else(|| rearmost(self.points.iter().copied()))
            .unwrap_or_default()
    }

    fn near(&self, p: Spot) -> Option<(f64, Spot)> {
        let close = (0..2).all(|k| p[k] >= self.low[k] - JUMP && p[k] <= self.high[k] + JUMP);
        close
            .then(|| nearest(&self.points, p))
            .map(|(_, _, d, at)| (d, at))
    }

    /// Wo die Naht weiterläuft, wenn sie in der Nachbarschicht bei `at` war.
    fn follow(&self, at: Spot) -> Spot {
        self.corners
            .iter()
            .filter(|c| far(c.1, at) < SNAP)
            .min_by(|a, b| far(a.1, at).total_cmp(&far(b.1, at)))
            .map_or(at, |c| c.1)
    }
}

/// Der hinterste Punkt, bei gleicher Tiefe der linke.
fn rearmost(points: impl Iterator<Item = Spot>) -> Option<Spot> {
    points.reduce(|a, b| {
        let level = (a[1] - b[1]).abs() < 0.02;
        if (level && b[0] < a[0]) || (!level && b[1] > a[1]) {
            b
        } else {
            a
        }
    })
}

/// Der nächste Ort auf einer geschlossenen Wand: Stück, Anteil darauf, Abstand, Ort.
pub fn nearest(points: &[Spot], p: Spot) -> (usize, f64, f64, Spot) {
    let mut best = (0, 0.0, f64::MAX, p);
    for (i, a) in points.iter().enumerate() {
        let d = minus(points[(i + 1) % points.len()], *a);
        let t = (dot(minus(p, *a), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
        let q = [a[0] + d[0] * t, a[1] + d[1] * t];
        let away = far(p, q);
        if away < best.2 {
            best = (i, t, away, q);
        }
    }
    best
}

/// Für jede Wand jeder Schicht der Ort der Naht. `None` heißt: egal, also am besten
/// da, wo die Düse gerade ist. Innenwände sieht niemand, sie stehen immer auf `None`.
pub fn seams(
    plans: &[LayerPlan],
    s: &Seam,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<Vec<Option<Spot>>>> {
    let mut out: Vec<Vec<Option<Spot>>> = plans.iter().map(|l| vec![None; l.walls.len()]).collect();
    if s.at == SeamAt::Nearest {
        return Some(out);
    }
    // Auf dem Bett und auf einem Floß hält jede Stelle
    let under = |i: usize| {
        let below = &plans[i.checked_sub(1)?].outline;
        (s.off_overhangs && !below.is_empty()).then_some(below)
    };
    let loops: Vec<Vec<(usize, Loop)>> = crate::parallel(plans.len(), stop, |i| {
        let outer = plans[i].walls.iter().enumerate();
        outer
            .filter(|(_, w)| w.closed && w.index == 0)
            .map(|(k, w)| (k, Loop::new(w, under(i))))
            .collect()
    })?;
    if s.at != SeamAt::Aligned {
        for (i, layer) in loops.iter().enumerate() {
            for (k, l) in layer {
                out[i][*k] = Some(match s.at {
                    SeamAt::Random => anywhere(&plans[i].walls[*k], i, *k, under(i)),
                    SeamAt::Sharpest => l.sharpest().map_or_else(|| l.back(under(i)), |c| c.1),
                    _ => l.back(under(i)),
                });
            }
        }
        return Some(out);
    }
    // Die besten Ecken zuerst. Von dort läuft die Naht nach unten und nach oben weiter
    let mut order: Vec<(f64, usize, usize)> = Vec::new();
    for (i, layer) in loops.iter().enumerate() {
        for (j, (_, l)) in layer.iter().enumerate() {
            order.push((l.sharpest().map_or(0.0, |c| c.0), i, j));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, i, j) in order {
        let (k, l) = &loops[i][j];
        if out[i][*k].is_some() {
            continue;
        }
        let start = l.sharpest().map_or_else(|| l.back(under(i)), |c| c.1);
        out[i][*k] = Some(start);
        let down: Vec<usize> = (0..i).rev().collect();
        let up: Vec<usize> = (i + 1..loops.len()).collect();
        for way in [down, up] {
            let mut at = start;
            for n in way {
                let next = loops[n]
                    .iter()
                    .filter(|(k, _)| out[n][*k].is_none())
                    .filter_map(|(k, l)| l.near(at).map(|(d, q)| (d, *k, l.follow(q))))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, k, q)) =
                    next.filter(|(d, _, q)| *d < JUMP && under(n).is_none_or(|b| b.contains(*q)))
                else {
                    break;
                };
                out[n][k] = Some(q);
                at = q;
            }
        }
    }
    Some(out)
}

/// Eine zufällige Stelle, aber für dieselbe Wand immer dieselbe.
fn anywhere(w: &Wall, layer: usize, index: usize, below: Option<&Region>) -> Spot {
    let mut seed = (layer as u64) << 20 | index as u64;
    let mut pick = || {
        // SplitMix64
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let mut left = (z ^ (z >> 31)) as f64 / u64::MAX as f64 * w.length();
        for ([a, b], _) in w.pieces() {
            let d = far(a, b);
            if d >= left && d > 0.0 {
                return [0, 1].map(|k| a[k] + (b[k] - a[k]) * left / d);
            }
            left -= d;
        }
        w.points[0]
    };
    let first = pick();
    std::iter::once(first)
        .chain((0..12).map(|_| pick()))
        .find(|p| below.is_none_or(|b| b.contains(*p)))
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;

    fn layers(shape: impl Fn(usize) -> Region) -> Vec<LayerPlan> {
        (0..30)
            .map(|i| {
                let outline = shape(i);
                let ring = outline.grown(-0.2);
                LayerPlan {
                    walls: ring.loops().map(|l| Wall::ring(l, 0, 0.4)).collect(),
                    outline,
                    ..LayerPlan::default()
                }
            })
            .collect()
    }

    fn found(l: &[LayerPlan], at: SeamAt) -> Vec<Spot> {
        let s = Seam {
            at,
            ..Seam::default()
        };
        let all = seams(l, &s, &|| false).unwrap();
        all.iter().map(|l| l[0].unwrap()).collect()
    }

    fn longest_jump(s: &[Spot]) -> f64 {
        s.windows(2).map(|w| far(w[0], w[1])).fold(0.0, f64::max)
    }

    fn circle(at: Spot, r: f64, turned: f64) -> Region {
        Region::new([(0..90)
            .map(|i| (f64::from(i) * 4.0 + turned).to_radians())
            .map(|a| [at[0] + r * a.cos(), at[1] + r * a.sin()])
            .collect()])
    }

    #[test]
    fn the_line_stays_straight_on_a_leaning_cone() {
        // Die Ecken der Kreise liegen in jeder Schicht anders
        let l = layers(|i| circle([i as f64 * 0.1, 0.0], 20.0 - i as f64 * 0.1, i as f64 * 1.7));
        let s = found(&l, SeamAt::Aligned);
        assert!(longest_jump(&s) < 0.25, "{}", longest_jump(&s));
        assert!(longest_jump(&found(&l, SeamAt::Random)) > 10.0);
    }

    #[test]
    fn it_hides_in_the_inner_corner() {
        // Ein Winkel, dessen einspringende Ecke bei 10, 10 liegt
        let l = layers(|_| square(0.0, 0.0, 20.0).minus(&square(10.0, 10.0, 20.0)));
        for at in [SeamAt::Aligned, SeamAt::Sharpest] {
            for s in found(&l, at) {
                assert!(far(s, [9.8, 9.8]) < 0.01, "{at:?} {s:?}");
            }
        }
        assert!(far(found(&l, SeamAt::Back)[3], [0.2, 19.8]) < 0.01);
    }

    #[test]
    fn it_keeps_off_the_overhang() {
        // Ab Schicht 15 ragt der hintere Teil frei heraus
        let l = layers(|i| {
            let foot = square(0.0, 0.0, 20.0);
            if i < 15 {
                foot
            } else {
                foot.plus(&square(0.0, 5.0, 20.0))
            }
        });
        let mut s = Seam {
            at: SeamAt::Back,
            ..Seam::default()
        };
        let y = |s: &Seam| seams(&l, s, &|| false).unwrap()[15][0].unwrap()[1];
        assert!(y(&s) > 24.0);
        s.off_overhangs = true;
        assert!(y(&s) < 20.0);
    }
}
