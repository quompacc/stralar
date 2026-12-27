//! Mehrere Materialien auf der Oberfläche: welche Stelle einer Schicht aus welchem ist.
//!
//! Sichtbar ist nur die Haut. Wände nehmen das Material der Außenfläche, der sie am nächsten
//! liegen, Ober- und Unterseiten reichen einige Schichten tief, bis nichts mehr durchscheint.

use crate::Watch;
use crate::marks::{exposed, lines};
use crate::region::{Region, Spot};
use crate::walls::Wall;
use std::collections::HashMap;
use stralar_mesh::Triangle;

/// Alle Außenflächen eines Drucks nach Material.
pub type Faces = Vec<(usize, Vec<Triangle>)>;

/// Die Materialien einer Schicht. Leer, wenn der ganze Druck aus einem ist.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tint {
    rim: Rim,
    /// Was in dieser Schicht von oben zu sehen ist.
    top: Vec<(usize, Region)>,
    /// Was so knapp unter einer Oberseite oder über einer Unterseite liegt, dass es
    /// durchscheint. Enthält `top`.
    pub(crate) deep: Vec<(usize, Region)>,
}

/// So tief reicht das Material einer Fläche ins Teil, in mm.
const DEPTH: f64 = 1.0;
/// Steilere Flächen brauchen keine Tiefe, dort stehen die Wände. Senkrechter Anteil der
/// Flächenrichtung.
const FLAT: f32 = 0.64;
/// Kantenlänge der Fächer, in denen nach der nächsten Außenfläche gesucht wird, in mm.
const CELL: f64 = 1.0;
/// Weiter weg wird nicht Fach für Fach gesucht.
const RINGS: i32 = 8;
/// So nah beieinander gelten zwei Außenflächen als gleich weit entfernt, in mm.
const EVEN: f64 = 0.03;
/// Abstand der Stellen, an denen eine Wand geprüft wird, in mm.
const STEP: f64 = 0.25;
/// Kürzere Stücke einer Wand bekommen kein eigenes Material, in Bahnbreiten.
const LEAST: f64 = 1.5;

/// Verteilt die Materialien auf die Schichten. `layers` sind Oberkante und Höhe. `None`,
/// wenn `watch` abbricht.
pub fn tints(faces: &Faces, layers: &[(f64, f64)], watch: Watch) -> Option<Vec<Tint>> {
    if faces.len() < 2 {
        return Some(Vec::new());
    }
    let planes: Vec<f64> = layers.iter().map(|(z, h)| z - h / 2.0).collect();
    let found: Vec<_> = faces
        .iter()
        .map(|(tool, all)| {
            let flat = |up: bool| -> Vec<Triangle> {
                let far = |t: &&Triangle| if up { rise(t) > FLAT } else { rise(t) < -FLAT };
                all.iter().filter(far).copied().collect()
            };
            let [over, under] = [true, false].map(|up| exposed(&flat(up), &planes, up));
            (*tool, lines(all, &planes), over, under)
        })
        .collect();
    crate::parallel(layers.len(), watch, |i| {
        let near = |k: &usize| (layers[*k].0 - layers[i].0).abs() < DEPTH - 1e-6;
        let mut above = (i..layers.len()).take_while(near);
        let mut below = (0..=i).rev().take_while(near);
        // Das Nächstliegende zuerst: Es verdeckt, was tiefer liegt
        let mut deep: Vec<(usize, Region)> =
            found.iter().map(|f| (f.0, Region::default())).collect();
        let mut taken = Region::default();
        loop {
            let (a, b) = (above.next(), below.next());
            if a.is_none() && b.is_none() {
                break;
            }
            for (k, up) in [(a, true), (b, false)] {
                let Some(k) = k else { continue };
                let new: Vec<Region> = found
                    .iter()
                    .map(|f| if up { &f.2[k] } else { &f.3[k] }.minus(&taken))
                    .collect();
                for (r, d) in new.iter().zip(&mut deep) {
                    d.1 = d.1.plus(r);
                    taken = taken.plus(r);
                }
            }
        }
        let top = found.iter().map(|f| (f.0, f.2[i].clone()));
        Tint {
            rim: Rim::new(found.iter().map(|f| (f.0, &f.1[i][..]))),
            top: top.filter(|t| !t.1.is_empty()).collect(),
            deep: deep.into_iter().filter(|t| !t.1.is_empty()).collect(),
        }
    })
}

/// Senkrechter Anteil der Richtung, in die ein Dreieck zeigt.
fn rise(t: &Triangle) -> f32 {
    let [a, b] = [1, 2].map(|k| [0, 1, 2].map(|i| t[k][i] - t[0][i]));
    let n = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    n[2] / n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-20)
}

impl Tint {
    /// Material einer Wand an dieser Stelle. Außen zählt die Seite des Teils, nur ganz oben
    /// die Oberseite.
    pub(crate) fn at(&self, p: Spot, outer: bool) -> usize {
        let areas = if outer { &self.top } else { &self.deep };
        let over = areas.iter().find(|(_, r)| r.contains(p));
        over.map_or_else(|| self.rim.nearest(p), |a| a.0)
    }

    /// Material eines Stücks der Schicht im Inneren: das, was außen den längsten Rand hat.
    /// Es wird in dieser Schicht ohnehin gebraucht, kostet also keinen Wechsel.
    pub(crate) fn inside(&self, island: &Region) -> usize {
        let mut sums: Vec<(usize, f64)> = Vec::new();
        for l in island.loops() {
            let edge = Wall::ring(l, 0, STEP);
            for (tool, long) in runs(&edge, |p| self.rim.nearest(p)) {
                match sums.iter_mut().find(|s| s.0 == tool) {
                    Some(s) => s.1 += long,
                    None => sums.push((tool, long)),
                }
            }
        }
        // Bei Gleichstand die kleinere Nummer, damit es nicht hin und her springt
        let better = |a: &(usize, f64), b: &(usize, f64)| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0));
        sums.into_iter().max_by(better).map_or(0, |s| s.0)
    }

    /// Teilt eine Wand an den Grenzen der Materialien. Eine Wand aus einem bleibt ganz.
    /// `shift` verschiebt die Grenzen entlang der Wand.
    pub(crate) fn divide(&self, w: &Wall, shift: f64) -> Vec<(usize, Wall)> {
        let pick = |p| self.at(p, w.index == 0);
        let found = runs(w, pick);
        if let [(tool, _)] = found[..] {
            return vec![(tool, w.clone())];
        }
        let length = w.length();
        let mut edges = Vec::with_capacity(found.len() + 1);
        let mut at = 0.0;
        for (_, long) in &found {
            edges.push(at);
            at += long;
        }
        let exact = |k: usize| sharp(w, edges[k], pick) + shift;
        let count = found.len();
        // Der Anfang einer geschlossenen Wand ist nur eine Grenze, wenn sich dort etwas ändert
        let open_start = !w.closed || found[0].0 == found[count - 1].0;
        let cuts: Vec<f64> = (0..count)
            .map(|k| match (k, w.closed) {
                (0, _) if open_start => 0.0,
                (_, true) => exact(k),
                _ => exact(k).clamp(0.0, length),
            })
            .collect();
        let mut out: Vec<(usize, Wall)> = Vec::with_capacity(count);
        for k in 0..count {
            // Über den Anfang hinweg ist es ein Stück
            if w.closed && open_start && k == 0 {
                continue;
            }
            let to = match k + 1 {
                n if n < count => cuts[n],
                _ if !w.closed => length,
                _ if open_start => length + cuts[1],
                _ => length + cuts[0],
            };
            if to - cuts[k] > 1e-3 {
                out.push((found[k].0, piece(w, cuts[k], to)));
            }
        }
        out
    }
}

/// Die Stücke einer Wand mit gleichem Material und ihre Länge, der Reihe nach. Kurze
/// gehören zum längeren Nachbarn.
fn runs(w: &Wall, pick: impl Fn(Spot) -> usize) -> Vec<(usize, f64)> {
    let length = w.length();
    let count = (length / STEP).ceil().max(1.0) as usize;
    let step = length / count as f64;
    let mut out: Vec<(usize, f64)> = Vec::new();
    let mut add = |tool: usize, long: f64| match out.last_mut() {
        Some(o) if o.0 == tool => o.1 += long,
        _ => out.push((tool, long)),
    };
    let mut walk = Walk::new(w);
    for i in 0..count {
        add(pick(walk.to((i as f64 + 0.5) * step).0), step);
    }
    let wide = w.widths.iter().copied().fold(0.0, f64::max);
    let around = |out: &[(usize, f64)], i: usize| -> f64 {
        // Das erste und das letzte Stück einer geschlossenen Wand hängen zusammen
        let n = out.len();
        let other = if i == 0 { n - 1 } else { 0 };
        let joined = w.closed && (i == 0 || i == n - 1) && other != i && out[0].0 == out[n - 1].0;
        out[i].1 + if joined { out[other].1 } else { 0.0 }
    };
    while out.len() > 1 {
        let n = out.len();
        let least = (0..n).min_by(|a, b| around(&out, *a).total_cmp(&around(&out, *b)));
        let Some(i) = least.filter(|i| around(&out, *i) < LEAST * wide) else {
            break;
        };
        let sides = [i.checked_sub(1).or(w.closed.then_some(n - 1)), {
            let next = if w.closed { (i + 1) % n } else { i + 1 };
            (next < n).then_some(next)
        }];
        let other = sides
            .into_iter()
            .flatten()
            .filter(|k| out[*k].0 != out[i].0);
        let Some(k) = other.max_by(|a, b| out[*a].1.total_cmp(&out[*b].1)) else {
            break;
        };
        out[i].0 = out[k].0;
        out.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                a.1 += b.1;
            }
            same
        });
    }
    out
}

/// Die genaue Stelle eines Wechsels, der höchstens [`STEP`] neben `at` liegt.
fn sharp(w: &Wall, at: f64, pick: impl Fn(Spot) -> usize) -> f64 {
    let length = w.length();
    let spot = |s: f64| {
        let s = if w.closed {
            s.rem_euclid(length)
        } else {
            s.clamp(0.0, length)
        };
        Walk::new(w).to(s).0
    };
    let (mut low, mut high) = (at - STEP / 2.0, at + STEP / 2.0);
    let first = pick(spot(low));
    if first == pick(spot(high)) {
        return at;
    }
    for _ in 0..5 {
        let middle = (low + high) / 2.0;
        if pick(spot(middle)) == first {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.0
}

/// Läuft eine Wand entlang, nur vorwärts.
struct Walk<'a> {
    w: &'a Wall,
    /// Aktuelles gerades Stück und der Weg bis zu seinem Anfang.
    i: usize,
    gone: f64,
}

impl<'a> Walk<'a> {
    fn new(w: &'a Wall) -> Self {
        Self { w, i: 0, gone: 0.0 }
    }

    /// Stelle und Breite nach dem Weg `s`.
    fn to(&mut self, s: f64) -> (Spot, f64) {
        let n = self.w.points.len();
        let last = if self.w.closed { n } else { n.max(2) - 1 } - 1;
        loop {
            let k = (self.i + 1) % n;
            let (a, b) = (self.w.points[self.i], self.w.points[k]);
            let long = (a[0] - b[0]).hypot(a[1] - b[1]);
            if s <= self.gone + long || self.i >= last {
                let t = ((s - self.gone) / long.max(1e-12)).clamp(0.0, 1.0);
                let mix = |a: f64, b: f64| a + (b - a) * t;
                let at = [mix(a[0], b[0]), mix(a[1], b[1])];
                return (at, mix(self.w.widths[self.i], self.w.widths[k]));
            }
            self.gone += long;
            self.i += 1;
        }
    }
}

/// Das Stück einer Wand zwischen zwei Wegen, bei einer geschlossenen auch über den Anfang.
fn piece(w: &Wall, from: f64, to: f64) -> Wall {
    let length = w.length();
    let (from, to) = if from < 0.0 {
        (from + length, to + length)
    } else {
        (from, to)
    };
    let [start, end] = [from, to].map(|s| {
        let s = if s > length { s - length } else { s };
        Walk::new(w).to(s)
    });
    let mut list = vec![start];
    let mut gone = 0.0;
    let n = w.points.len();
    for i in 0..if w.closed { 2 * n } else { n } {
        if gone > from + 1e-6 && gone < to - 1e-6 {
            list.push((w.points[i % n], w.widths[i % n]));
        }
        let (a, b) = (w.points[i % n], w.points[(i + 1) % n]);
        gone += (a[0] - b[0]).hypot(a[1] - b[1]);
    }
    list.push(end);
    let (points, widths) = list.into_iter().unzip();
    Wall {
        points,
        widths,
        index: w.index,
        closed: false,
    }
}

/// Der Schnitt durch die Außenflächen, sortiert in Fächer.
#[derive(Debug, Clone, Default, PartialEq)]
struct Rim {
    lines: Vec<([Spot; 2], usize)>,
    cells: HashMap<[i32; 2], Vec<u32>>,
}

fn cell(v: f64) -> i32 {
    (v / CELL).floor() as i32
}

impl Rim {
    fn new<'a>(all: impl Iterator<Item = (usize, &'a [[Spot; 2]])>) -> Self {
        let mut rim = Self::default();
        for (tool, lines) in all {
            for l in lines {
                let k = rim.lines.len() as u32;
                rim.lines.push((*l, tool));
                let low = [0, 1].map(|i| cell(l[0][i].min(l[1][i])));
                let high = [0, 1].map(|i| cell(l[0][i].max(l[1][i])));
                for x in low[0]..=high[0] {
                    for y in low[1]..=high[1] {
                        rim.cells.entry([x, y]).or_default().push(k);
                    }
                }
            }
        }
        rim
    }

    /// Material der nächsten Außenfläche. Bei Gleichstand die größere Nummer: An dünnen
    /// Stellen wechselt es dann nicht dauernd.
    fn nearest(&self, p: Spot) -> usize {
        let away = |l: &[Spot; 2]| {
            let d = [0, 1].map(|k| l[1][k] - l[0][k]);
            let along = (p[0] - l[0][0]) * d[0] + (p[1] - l[0][1]) * d[1];
            let t = (along / (d[0] * d[0] + d[1] * d[1]).max(1e-18)).clamp(0.0, 1.0);
            (p[0] - l[0][0] - d[0] * t).hypot(p[1] - l[0][1] - d[1] * t)
        };
        let mut best: Option<(f64, usize)> = None;
        let mut test = |l: &([Spot; 2], usize)| {
            let d = away(&l.0);
            let wins = best
                .is_none_or(|(b, tool)| d < b - EVEN || (d <= b + EVEN && (l.1, -d) > (tool, -b)));
            if wins {
                best = Some((d, l.1));
            }
            best.map_or(f64::MAX, |b| b.0)
        };
        let [x, y] = p.map(cell);
        let mut far = f64::MAX;
        for r in 0..=RINGS {
            for i in -r..=r {
                // Nur der Rand des Quadrats, innen war es schon
                let step = if i.abs() == r { 1 } else { (2 * r).max(1) };
                for j in (-r..=r).step_by(step as usize) {
                    for k in self.cells.get(&[x + i, y + j]).into_iter().flatten() {
                        far = test(&self.lines[*k as usize]);
                    }
                }
            }
            if far + EVEN < f64::from(r) * CELL {
                break;
            }
            if r == RINGS && far == f64::MAX {
                self.lines.iter().for_each(|l| {
                    test(l);
                });
            }
        }
        best.map_or(0, |b| b.1)
    }
}

#[cfg(test)]
#[path = "tint_tests.rs"]
mod tests;
