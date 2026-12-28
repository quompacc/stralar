//! Trennt ein Teil an einer Ebene in zwei geschlossene Hälften.

use crate::fill::{area, fill};
use crate::{Part, Pin, Point, Triangle};
use std::collections::HashMap;

/// So nahe an der Ebene gilt eine Ecke als genau darauf, in mm.
const NEAR: f32 = 0.005;
/// Offene Stellen im Netz bis zu dieser Breite schließt der Schnitt, in mm.
const GAP: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitError {
    /// Auf einer Seite der Ebene liegt nichts.
    Beside,
    /// Das Netz ist an dieser Stelle offen oder überschneidet sich.
    Broken,
}

impl std::fmt::Display for SplitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Beside => "Hier geht der Schnitt am Teil vorbei",
            Self::Broken => "Das Teil hat hier Lücken, der Schnitt geht nicht sauber",
        })
    }
}

impl Part {
    /// Schneidet quer zur Achse an der Stelle `at` der Druckplatte. Erst kommt die Hälfte
    /// darunter, dann die darüber, beide am alten Ort und auf dem Bett. Für jeden der `pins`
    /// bekommen beide ein Loch.
    pub fn split(&self, axis: usize, at: f32, pins: &[Pin]) -> Result<[Part; 2], SplitError> {
        let mesh = self.turned(axis, at);
        let on = flat_side(&mesh);
        let mut halves = [Vec::new(), Vec::new()];
        for t in &mesh {
            let over = t.map(|p| above(p, on));
            let Some(k) =
                (0..3).find(|k| over[*k] != over[(k + 1) % 3] && over[*k] != over[(k + 2) % 3])
            else {
                halves[usize::from(over[0])].push(*t);
                continue;
            };
            // Eine Ecke steht allein, die beiden anderen bilden ein Viereck
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let (ab, ac) = (crossing(a, b), crossing(a, c));
            let side = usize::from(over[k]);
            halves[side].push([a, ab, ac]);
            halves[1 - side].extend([[ab, b, c], [ab, c, ac]]);
        }
        let mut borders = rings(&lines(&mesh, on)).ok_or(SplitError::Broken)?;
        borders.extend(pins.iter().map(Pin::hole));
        let lid = fill(borders).ok_or(SplitError::Broken)?;
        for p in pins {
            halves[0].extend(p.pocket(false));
            halves[1].extend(p.pocket(true));
        }
        for t in lid {
            let [a, b, c] = t.map(|p| [p[0], p[1], 0.0]);
            halves[0].push([a, b, c]);
            halves[1].push([a, c, b]);
        }
        let coats = self.coated(None);
        let mut out = Vec::new();
        for half in halves {
            // Ohne die zu Strichen gewordenen Dreiecke
            let solid: Vec<Triangle> = half
                .into_iter()
                .filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0])
                .map(|t| t.map(|p| back(p, axis, at)))
                .collect();
            let deep = solid.iter().flatten().map(|p| (p[axis] - at).abs());
            if deep.fold(0.0, f32::max) < 2.0 * NEAR {
                return Err(SplitError::Beside);
            }
            let b = crate::Bounds::of(solid.iter().flatten().copied());
            let mut part = Part::new(self.name.clone(), solid);
            part.at = std::array::from_fn(|i| (b.min[i] + b.max[i]) / 2.0);
            part.color = self.color;
            // Erst übertragen, solange die Hälfte noch an ihrem alten Platz ist
            part.lift = b.min[2];
            part.wear(&coats);
            part.lift = 0.0;
            out.push(part);
        }
        out.try_into().map_err(|_| SplitError::Beside)
    }

    /// Die Linien, an denen ein Schnitt das Teil träfe, an ihrem Platz auf der Platte.
    pub fn outline(&self, axis: usize, at: f32) -> Vec<[Point; 2]> {
        let mesh = self.turned(axis, at);
        lines(&mesh, flat_side(&mesh))
            .into_iter()
            .map(|l| l.map(|p| back(p, axis, at)))
            .collect()
    }

    /// Die Dreiecke so getauscht, dass die Ebene waagerecht auf Höhe 0 liegt.
    pub(crate) fn turned(&self, axis: usize, at: f32) -> Vec<Triangle> {
        self.placed()
            .map(|t| {
                t.map(|p| {
                    let z = p[axis] - at;
                    let z = if z.abs() < NEAR { 0.0 } else { z };
                    [p[(axis + 1) % 3], p[(axis + 2) % 3], z]
                })
            })
            .collect()
    }
}

pub(crate) fn back(p: Point, axis: usize, at: f32) -> Point {
    let mut q = [0.0; 3];
    q[(axis + 1) % 3] = p[0];
    q[(axis + 2) % 3] = p[1];
    q[axis] = p[2] + at;
    q
}

fn above(p: Point, on: bool) -> bool {
    p[2] > 0.0 || (on && p[2] == 0.0)
}

/// Ob Ecken genau auf der Ebene nach oben gehören. Liegt dort schon eine Fläche, bleibt sie
/// so bei ihrer Hälfte, und die Schnittfläche deckt nur den Rest.
fn flat_side(mesh: &[Triangle]) -> bool {
    let up: f64 = mesh
        .iter()
        .filter(|t| t.iter().all(|p| p[2] == 0.0))
        .map(|[a, b, c]| {
            let d = |p: &Point, i: usize| f64::from(p[i]) - f64::from(a[i]);
            d(b, 0) * d(c, 1) - d(b, 1) * d(c, 0)
        })
        .sum();
    up < 0.0
}

/// Wo eine Kante die Ebene trifft. Immer in derselben Richtung gerechnet, damit beide
/// Nachbarn der Kante exakt denselben Punkt bekommen.
fn crossing(a: Point, b: Point) -> Point {
    let (a, b) = if a[2] < b[2] { (a, b) } else { (b, a) };
    if a[2] == 0.0 {
        return a;
    }
    if b[2] == 0.0 {
        return b;
    }
    let k = f64::from(a[2]) / (f64::from(a[2]) - f64::from(b[2]));
    let at = |i: usize| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * k) as f32;
    [at(0), at(1), 0.0]
}

/// Schnittlinien, das Material immer links.
fn lines(mesh: &[Triangle], on: bool) -> Vec<[Point; 2]> {
    let mut out = Vec::new();
    for t in mesh {
        let (mut from, mut to) = (None, None);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            match (above(a, on), above(b, on)) {
                (true, false) => from = Some(crossing(a, b)),
                (false, true) => to = Some(crossing(a, b)),
                _ => {}
            }
        }
        if let (Some(a), Some(b)) = (from, to)
            && a != b
        {
            out.push([a, b]);
        }
    }
    out
}

/// Hängt die Linien zu geschlossenen Rändern aneinander. `None` bei größeren Lücken.
fn rings(lines: &[[Point; 2]]) -> Option<Vec<Vec<[f32; 2]>>> {
    // Plus 0 macht aus −0 eine 0, sonst gelten gleiche Punkte als verschieden
    let key = |p: Point| [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits()];
    let mut starts: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    let mut arrives: HashMap<[u32; 2], usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        starts.entry(key(l[0])).or_default().push(i);
        *arrives.entry(key(l[1])).or_default() += 1;
    }
    // Offene Züge an ihrem Anfang beginnen, sonst zerfielen sie
    let begins = |i: &usize| {
        let k = key(lines[*i][0]);
        arrives.get(&k).copied().unwrap_or(0) < starts[&k].len()
    };
    let mut order: Vec<usize> = (0..lines.len()).filter(begins).collect();
    order.extend(0..lines.len());
    let mut used = vec![false; lines.len()];
    let (mut out, mut loose) = (Vec::new(), Vec::new());
    for first in order {
        if used[first] {
            continue;
        }
        let mut way = vec![lines[first][0]];
        let mut seen = HashMap::from([(key(way[0]), 0)]);
        let mut next = Some(first);
        while let Some(i) = next {
            used[i] = true;
            let to = lines[i][1];
            // Kommt der Weg an sich selbst vorbei, ist ein Rand fertig
            if let Some(from) = seen.get(&key(to)).copied() {
                let ring = way.split_off(from);
                ring.iter().for_each(|p| {
                    seen.remove(&key(*p));
                });
                out.push(ring.iter().map(|p| [p[0], p[1]]).collect());
            }
            seen.insert(key(to), way.len());
            way.push(to);
            next = starts
                .get(&key(to))
                .and_then(|s| s.iter().copied().find(|n| !used[*n]));
        }
        if way.len() > 1 {
            loose.push(way.iter().map(|p| [p[0], p[1]]).collect());
        }
    }
    close(loose, &mut out).then_some(out)
}

/// Verbindet offene Züge über kleine Lücken. `false`, wenn einer offen bleibt.
fn close(mut loose: Vec<Vec<[f32; 2]>>, out: &mut Vec<Vec<[f32; 2]>>) -> bool {
    let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    while let Some(mut way) = loose.pop() {
        loop {
            let end = way[way.len() - 1];
            let own = far(end, way[0]);
            let next = (0..loose.len())
                .min_by(|a, b| far(end, loose[*a][0]).total_cmp(&far(end, loose[*b][0])))
                .filter(|i| far(end, loose[*i][0]) < own.min(GAP));
            match next {
                Some(i) => way.extend(loose.swap_remove(i)),
                None if own <= GAP => break out.push(way),
                None if aside(&way, out) => break,
                None => return false,
            }
        }
    }
    true
}

/// Ob der offene Zug an einem Rand hängt: Dann steckt dort nur eine überzählige Fläche im
/// Teil. Läuft sie von Rand zu Rand, gilt der Weg mit mehr Material, damit nichts fehlt.
fn aside(way: &[[f32; 2]], rings: &mut [Vec<[f32; 2]>]) -> bool {
    for ring in rings {
        let find = |p| ring.iter().position(|q| *q == p);
        match (find(way[0]), find(way[way.len() - 1])) {
            (None, None) => continue,
            (Some(a), Some(b)) => {
                let n = ring.len();
                let rest = (1..(a + n - b) % n).map(|i| ring[(b + i) % n]);
                let other: Vec<_> = way.iter().copied().chain(rest).collect();
                if area(&other) > area(ring) {
                    *ring = other;
                }
            }
            _ => {}
        }
        return true;
    }
    false
}

#[cfg(test)]
#[path = "split_tests.rs"]
pub(crate) mod tests;
