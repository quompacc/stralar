//! Rechnet zwei Teile zu einem zusammen: verbinden, abziehen, überschneiden.

use crate::patch::{Corner, patch};
use crate::solid::{Solid, Spot3, dot, minus};
use crate::touch::{Stab, Touch};
use crate::wear::Coated;
use crate::{Bounds, Part, Triangle};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Beide werden eins.
    Both,
    /// Das zweite wird aus dem ersten herausgenommen.
    Less,
    /// Nur was in beiden steckt, bleibt.
    Shared,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinError {
    /// Das Netz dieses Teils hat Lücken.
    Open(String),
    /// Es bliebe nichts übrig.
    Empty,
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open(name) => write!(f, "{name} hat Lücken und lässt sich nicht verrechnen"),
            Self::Empty => f.write_str("Davon bliebe nichts übrig"),
        }
    }
}

impl Part {
    /// Rechnet dieses Teil mit einem anderen zusammen, so wie beide auf der Platte stehen.
    /// Das Ergebnis bleibt am selben Ort und behält den Namen dieses Teils.
    /// Teile ohne eigenes Material sind aus `base`.
    pub fn join(&self, other: &Part, how: Join, base: u8) -> Result<Part, JoinError> {
        let b = Solid::new(other.placed()).ok_or_else(|| JoinError::Open(other.name.clone()))?;
        let mut old = self.coated(None);
        let [a, c] = [self, other].map(|p| p.color.unwrap_or(base));
        old.extend(other.coated((a != c).then_some(c)));
        self.join_solid(&b, how, &old)
    }

    /// Wie [`Part::join`], mit einem geschlossenen Netz an seinem Platz auf der Platte.
    /// `old` ist die Bemalung, die das Ergebnis übernimmt.
    pub(crate) fn join_mesh(
        &self,
        mesh: Vec<Triangle>,
        how: Join,
        old: &[Coated],
    ) -> Result<Part, JoinError> {
        self.join_solid(&Solid::new(mesh).ok_or(JoinError::Empty)?, how, old)
    }

    fn join_solid(&self, b: &Solid, how: Join, old: &[Coated]) -> Result<Part, JoinError> {
        let a = Solid::new(self.placed()).ok_or_else(|| JoinError::Open(self.name.clone()))?;
        let mesh = join(&a, b, how);
        if mesh.is_empty() {
            return Err(JoinError::Empty);
        }
        let place = Bounds::of(mesh.iter().flatten().copied());
        let mut part = Part::new(self.name.clone(), mesh);
        part.at = std::array::from_fn(|i| (place.min[i] + place.max[i]) / 2.0);
        part.lift = place.min[2].max(0.0);
        part.color = self.color;
        part.wear(old);
        Ok(part)
    }
}

/// Ein Ende einer neuen Kante. `far` ordnet sie auf ihrer Linie.
struct End {
    spot: usize,
    far: f64,
    begins: bool,
}

/// Verbindet Anfänge und Enden der Reihe nach.
fn pairs(ends: Vec<End>) -> impl Iterator<Item = [usize; 2]> {
    let (mut from, mut to): (Vec<End>, Vec<End>) = ends.into_iter().partition(|e| e.begins);
    from.sort_by(|a, b| a.far.total_cmp(&b.far));
    to.sort_by(|a, b| a.far.total_cmp(&b.far));
    from.into_iter().zip(to).map(|(a, b)| [a.spot, b.spot])
}

/// Sammelt das Ergebnis: Ecken und je altem Dreieck die Kanten, die davon bleiben.
struct Build {
    spots: Vec<Spot3>,
    /// Erst die Dreiecke des ersten Körpers, dann die des zweiten.
    faces: Vec<Vec<[usize; 2]>>,
    /// Linien, an denen sich je ein Dreieck beider Körper trifft.
    seams: BTreeMap<[usize; 2], Vec<End>>,
}

fn join(p: &Solid, q: &Solid, how: Join) -> Vec<Triangle> {
    // Aneinander stoßende Körper sollen verschmelzen, ein Abzug soll ganz durchgehen
    let grow = if how == Join::Both { 1.0 } else { -1.0 };
    let touch = Touch { p, q, grow };
    let [keep_p, keep_q, sign] = match how {
        Join::Both => [1, 1, -1],
        Join::Less => [1, 0, -1],
        Join::Shared => [0, 0, 1],
    };
    let mut build = Build {
        spots: Vec::new(),
        faces: vec![Vec::new(); p.faces.len() + q.faces.len()],
        seams: BTreeMap::new(),
    };
    for (own, s, first, keep) in [(true, p, 0, keep_p), (false, q, p.faces.len(), keep_q)] {
        let stay = touch
            .depth(own)
            .into_iter()
            .map(|d| keep + sign * d)
            .collect();
        build.add(s, own, [first, p.faces.len()], stay, touch.stabs(own), sign);
    }
    build.finish(p, q)
}

impl Build {
    /// Übernimmt Ecken und Kanten eines Körpers. `stay` sagt je Ecke, wie oft sie im
    /// Ergebnis vorkommt, negativ mit der Innenseite nach außen.
    fn add(
        &mut self,
        s: &Solid,
        own: bool,
        [first, others]: [usize; 2],
        stay: Vec<i32>,
        stabs: Vec<Stab>,
        sign: i32,
    ) {
        let mut place = Vec::with_capacity(s.spots.len());
        for (at, n) in s.spots.iter().zip(&stay) {
            place.push(self.spots.len());
            self.spots.extend((0..n.abs()).map(|_| *at));
        }
        let mut cuts: BTreeMap<usize, Vec<End>> = BTreeMap::new();
        for c in stabs {
            let count = c.count * sign;
            let along = |e: usize| {
                let [a, b] = s.edge(e).map(|v| s.spots[v]);
                dot(minus(c.at, a), minus(b, a))
            };
            let seam = |e: usize| {
                if own {
                    [e / 3, others + c.face]
                } else {
                    [c.face, others + e / 3]
                }
            };
            let back = count < 0;
            for _ in 0..count.abs() {
                let spot = self.spots.len();
                self.spots.push(c.at);
                let end = |begins: bool, far: f64| End { spot, far, begins };
                cuts.entry(c.edge)
                    .or_default()
                    .push(end(back, along(c.edge)));
                for (e, begins) in [(s.mates[c.edge], back != !own), (c.edge, back != own)] {
                    self.seams
                        .entry(seam(e))
                        .or_default()
                        .push(end(begins, 0.0));
                }
            }
        }
        for e in (0..s.mates.len()).filter(|e| s.leads(*e)) {
            let [a, b] = s.edge(e);
            let faces = [first + e / 3, first + s.mates[e] / 3];
            let mut ends = cuts.remove(&e).unwrap_or_default();
            if ends.is_empty() {
                // Ohne Durchstich bleiben beide Enden gleich oft
                for i in 0..stay[a].unsigned_abs() as usize {
                    let line = [place[a] + i, place[b] + i];
                    self.line(faces, line, stay[a] < 0);
                }
                continue;
            }
            let way = minus(s.spots[b], s.spots[a]);
            for (v, far, begins) in [(a, 0.0, stay[a] > 0), (b, dot(way, way), stay[b] < 0)] {
                ends.extend((0..stay[v].unsigned_abs() as usize).map(|i| End {
                    spot: place[v] + i,
                    far,
                    begins,
                }));
            }
            for line in pairs(ends) {
                self.line(faces, line, false);
            }
        }
    }

    /// Eine Kante gehört zu zwei Dreiecken, im zweiten läuft sie zurück.
    fn line(&mut self, [left, right]: [usize; 2], [a, b]: [usize; 2], back: bool) {
        let (a, b) = if back { (b, a) } else { (a, b) };
        self.faces[left].push([a, b]);
        self.faces[right].push([b, a]);
    }

    fn finish(mut self, p: &Solid, q: &Solid) -> Vec<Triangle> {
        for (faces, mut ends) in std::mem::take(&mut self.seams) {
            let at = |e: &End, i: usize| self.spots[e.spot][i];
            let wide = |i: usize| {
                let v = || ends.iter().map(|e| at(e, i));
                v().fold(f64::MIN, f64::max) - v().fold(f64::MAX, f64::min)
            };
            let axis = (0..3)
                .max_by(|a, b| wide(*a).total_cmp(&wide(*b)))
                .unwrap_or(0);
            let far: Vec<f64> = ends.iter().map(|e| at(e, axis)).collect();
            for (e, far) in ends.iter_mut().zip(far) {
                e.far = far;
            }
            for line in pairs(ends) {
                self.line(faces, line, false);
            }
        }
        let mut out = Vec::new();
        for (f, lines) in self.faces.iter().enumerate() {
            if lines.is_empty() {
                continue;
            }
            let normal = match f.checked_sub(p.faces.len()) {
                None => p.out[f],
                Some(f) => q.out[f],
            };
            // Von der Seite gesehen, auf der die Fläche am größten erscheint
            let axis = (0..3)
                .max_by(|a, b| normal[*a].abs().total_cmp(&normal[*b].abs()))
                .unwrap_or(2);
            let (mut u, mut v) = ((axis + 1) % 3, (axis + 2) % 3);
            if normal[axis] < 0.0 {
                (u, v) = (v, u);
            }
            let corner = |i: usize| -> Corner { (i, [self.spots[i][u], self.spots[i][v]]) };
            for t in patch(rings(lines, corner)) {
                let t = t.map(|i| self.spots[i].map(|v| v as f32));
                if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                    out.push(t);
                }
            }
        }
        out
    }
}

/// Hängt die Kanten einer Fläche zu Ringen aneinander.
fn rings(lines: &[[usize; 2]], corner: impl Fn(usize) -> Corner) -> Vec<Vec<Corner>> {
    let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for [a, b] in lines {
        next.entry(*a).or_default().push(*b);
    }
    let mut out = Vec::new();
    for [start, _] in lines {
        let mut ring = Vec::new();
        let mut at = *start;
        while let Some(to) = next.get_mut(&at).and_then(Vec::pop) {
            ring.push(corner(at));
            at = to;
        }
        debug_assert!(ring.is_empty() || at == *start, "every ring closes");
        out.push(ring);
    }
    out
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
