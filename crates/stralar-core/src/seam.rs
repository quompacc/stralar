//! Die Naht: wo eine geschlossene Außenwand beginnt und endet.
//!
//! Dort bleibt immer eine kleine Spur. Sie fällt am wenigsten auf, wenn sie in einer
//! Ecke liegt und über alle Schichten eine gerade Linie bildet.

use crate::Watch;
use crate::marks::SeamMarks;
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

/// Auf einer bemalten Wand kommt mindestens so oft ein Punkt für die Naht in Frage, in mm.
const FINE: f64 = 0.5;
/// Zugabe zur halben Wandbreite beim Suchen der Bemalung neben der Wand.
const BESIDE: f64 = 0.15;

/// Eine Außenwand mit allem, was für die Wahl der Naht zählt.
struct Loop {
    points: Vec<Spot>,
    /// Nur diese Punkte sind erlaubt. `None` ohne Bemalung.
    allowed: Option<Vec<Spot>>,
    /// Mitte der Stelle, an der die Naht liegen soll.
    wanted: Option<Spot>,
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
    fn new(w: &Wall, below: Option<&Region>, marks: &SeamMarks) -> Self {
        let near = w.widths.iter().copied().fold(0.0, f64::max) / 2.0 + BESIDE;
        let [here, never] = [&marks.here, &marks.never].map(|l| beside(&w.points, l, near));
        let painted = !here.is_empty() || !never.is_empty();
        let points = if painted {
            dense(&w.points)
        } else {
            w.points.clone()
        };
        let mut allowed = None;
        let mut wanted = None;
        if painted {
            let meets = |p: Spot, l: &[[Spot; 2]]| l.iter().any(|s| gap(p, *s) <= near);
            let free = |p: &Spot| !meets(*p, &never);
            let mut list: Vec<Spot> = points.iter().copied().filter(free).collect();
            let good: Vec<Spot> = list.iter().copied().filter(|p| meets(*p, &here)).collect();
            if !good.is_empty() {
                wanted = centre(&good);
                list = good;
            }
            // Ist alles verboten, muss die Naht trotzdem irgendwohin
            allowed = Some(list).filter(|l| !l.is_empty());
        }
        let may = |p: Spot| allowed.as_ref().is_none_or(|a: &Vec<Spot>| a.contains(&p));
        let held = |p: Spot| may(p) && below.is_none_or(|b| b.contains(p));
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
            allowed,
            wanted,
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
        let points = self.allowed.as_ref().unwrap_or(&self.points);
        self.wanted
            .or_else(|| rearmost(points.iter().filter(held).copied()))
            .or_else(|| rearmost(points.iter().copied()))
            .unwrap_or_default()
    }

    /// Die Stelle für eine Naht, die sich an keiner anderen ausrichtet.
    fn own(&self, below: Option<&Region>) -> Spot {
        self.sharpest().map_or_else(|| self.back(below), |c| c.1)
    }

    fn near(&self, p: Spot) -> Option<(f64, Spot)> {
        let close = (0..2).all(|k| p[k] >= self.low[k] - JUMP && p[k] <= self.high[k] + JUMP);
        if !close {
            return None;
        }
        let (_, _, d, at) = nearest(&self.points, p);
        if let Some(a) = &self.allowed {
            let best = a
                .iter()
                .min_by(|a, b| far(**a, at).total_cmp(&far(**b, at)))?;
            // Zwischen zwei erlaubten Punkten bleibt die Linie gerade
            if far(*best, at) > FINE / 2.0 {
                return Some((far(*best, p), *best));
            }
        }
        Some((d, at))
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

/// Setzt auf langen Stücken Punkte dazwischen.
fn dense(ring: &[Spot]) -> Vec<Spot> {
    let mut out = Vec::new();
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let n = (far(*a, b) / FINE).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| {
            let t = k as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    }
    out
}

/// Abstand eines Punkts von einer Strecke.
fn gap(p: Spot, [a, b]: [Spot; 2]) -> f64 {
    let d = minus(b, a);
    let t = (dot(minus(p, a), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
    far(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

/// Die Linien, die an dieser Wand liegen.
fn beside(ring: &[Spot], lines: &[[Spot; 2]], near: f64) -> Vec<[Spot; 2]> {
    let touches = |l: &&[Spot; 2]| {
        let middle = [(l[0][0] + l[1][0]) / 2.0, (l[0][1] + l[1][1]) / 2.0];
        nearest(ring, middle).2 <= near
    };
    lines.iter().filter(touches).copied().collect()
}

/// Der Punkt, der der Mitte aller am nächsten liegt.
fn centre(points: &[Spot]) -> Option<Spot> {
    let sum = points
        .iter()
        .fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let mid = sum.map(|v| v / points.len() as f64);
    let near = points
        .iter()
        .min_by(|a, b| far(**a, mid).total_cmp(&far(**b, mid)));
    near.copied()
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
pub fn seams(plans: &[LayerPlan], s: &Seam, watch: Watch) -> Option<Vec<Vec<Option<Spot>>>> {
    let mut out: Vec<Vec<Option<Spot>>> = plans
        .iter()
        .map(|l| vec![None; l.walls().count()])
        .collect();
    // Auf dem Bett und auf einem Floß hält jede Stelle
    let under = |i: usize| {
        let below = &plans[i.checked_sub(1)?].outline;
        (s.off_overhangs && !below.is_empty()).then_some(below)
    };
    let loops: Vec<Vec<(usize, Loop)>> = crate::parallel(plans.len(), watch, |i| {
        let outer = plans[i].walls().enumerate();
        outer
            .filter(|(_, w)| w.closed && w.index == 0)
            .map(|(k, w)| (k, Loop::new(w, under(i), &plans[i].seam)))
            .collect()
    })?;
    if s.at != SeamAt::Aligned {
        for (i, layer) in loops.iter().enumerate() {
            for (k, l) in layer {
                out[i][*k] = match s.at {
                    // Bemalung geht vor
                    _ if l.wanted.is_some() => Some(l.own(under(i))),
                    SeamAt::Nearest => l.allowed.as_ref().map(|_| l.own(under(i))),
                    SeamAt::Random => {
                        let w = plans[i].walls().nth(*k);
                        let p = w.map(|w| anywhere(w, i, *k, under(i)));
                        p.and_then(|p| l.near(p)).map(|n| n.1)
                    }
                    SeamAt::Sharpest => Some(l.own(under(i))),
                    _ => Some(l.back(under(i))),
                };
            }
        }
        return Some(out);
    }
    // Die besten Ecken zuerst. Von dort läuft die Naht nach unten und nach oben weiter
    let mut order: Vec<(f64, usize, usize)> = Vec::new();
    for (i, layer) in loops.iter().enumerate() {
        for (j, (_, l)) in layer.iter().enumerate() {
            // Aufgemaltes zuerst: Von dort aus richtet sich der Rest aus
            let first = if l.wanted.is_some() { 1000.0 } else { 0.0 };
            order.push((first + l.sharpest().map_or(0.0, |c| c.0), i, j));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, i, j) in order {
        let (k, l) = &loops[i][j];
        if out[i][*k].is_some() {
            continue;
        }
        let start = l.own(under(i));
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
#[path = "seam_tests.rs"]
mod tests;
