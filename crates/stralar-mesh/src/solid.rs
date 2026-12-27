//! Ein geschlossener Körper: gemeinsame Ecken und zu jeder Kante ihre Gegenkante.

use crate::{Point, Triangle};
use std::collections::HashMap;

pub type Spot3 = [f64; 3];

pub fn minus(a: Spot3, b: Spot3) -> Spot3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn dot(a: Spot3, b: Spot3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Spot3, b: Spot3) -> Spot3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Kante `3 * f + i` läuft im Dreieck `f` von Ecke `i` zur nächsten.
#[derive(Debug, Default)]
pub struct Solid {
    pub spots: Vec<Spot3>,
    pub faces: Vec<[usize; 3]>,
    /// Zu jeder Kante die des Nachbarn, die dieselbe Strecke zurückläuft.
    pub mates: Vec<usize>,
    /// Richtung nach außen je Dreieck.
    pub out: Vec<Spot3>,
    /// Richtung nach außen je Ecke, nach dem Winkel der Dreiecke gewichtet.
    pub lean: Vec<Spot3>,
}

impl Solid {
    /// `None`, wenn das Netz offen ist. Überzählige Flächen, die nur an einem Rand im
    /// Körper hängen, fallen weg.
    pub fn new(mesh: impl IntoIterator<Item = Triangle>) -> Option<Self> {
        let mut s = Solid::default();
        // Plus 0 macht aus −0 eine 0
        let points = mesh.into_iter().flatten().map(|p| p.map(|v| v + 0.0));
        let mut order: Vec<(Point, usize)> = points.enumerate().map(|(i, p)| (p, i)).collect();
        let place = |a: &Point, b: &Point| {
            let k = (0..3).find(|k| a[*k] != b[*k]).unwrap_or(0);
            a[k].total_cmp(&b[k])
        };
        order.sort_unstable_by(|a, b| place(&a.0, &b.0));
        let mut corners = vec![0; order.len()];
        for (k, (p, i)) in order.iter().enumerate() {
            if k == 0 || order[k - 1].0 != *p {
                s.spots.push(p.map(f64::from));
            }
            corners[*i] = s.spots.len() - 1;
        }
        let faces = corners.as_chunks::<3>().0.iter().copied();
        s.faces = faces
            .filter(|f| f[0] != f[1] && f[1] != f[2] && f[2] != f[0])
            .collect();
        if s.pair().is_none() {
            s.drop_loose();
            s.pair()?;
        }
        s.lean();
        (!s.faces.is_empty()).then_some(s)
    }

    pub fn edge(&self, e: usize) -> [usize; 2] {
        let f = &self.faces[e / 3];
        [f[e % 3], f[(e + 1) % 3]]
    }

    /// Von jedem Kantenpaar zählt eine Seite.
    pub fn leads(&self, e: usize) -> bool {
        let [a, b] = self.edge(e);
        a < b
    }

    /// Entfernt vom freien Rand her alles, was keinen Nachbarn hat.
    fn drop_loose(&mut self) {
        let edges = |f: &[usize; 3]| [[f[0], f[1]], [f[1], f[2]], [f[2], f[0]]];
        let mut at: HashMap<[usize; 2], Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            for e in edges(f) {
                at.entry(e).or_default().push(i);
            }
        }
        let free = |at: &HashMap<_, Vec<usize>>, [a, b]: [usize; 2]| {
            at.get(&[b, a]).is_none_or(Vec::is_empty)
        };
        let mut todo: Vec<usize> = (0..self.faces.len())
            .filter(|i| edges(&self.faces[*i]).iter().any(|e| free(&at, *e)))
            .collect();
        let mut gone = vec![false; self.faces.len()];
        while let Some(i) = todo.pop() {
            if std::mem::replace(&mut gone[i], true) {
                continue;
            }
            for [a, b] in edges(&self.faces[i]) {
                if let Some(l) = at.get_mut(&[a, b]) {
                    l.retain(|k| *k != i);
                    if l.is_empty() {
                        todo.extend(at.get(&[b, a]).into_iter().flatten());
                    }
                }
            }
        }
        let mut gone = gone.into_iter();
        self.faces.retain(|_| !gone.next().unwrap_or(false));
    }

    /// Findet zu jeder Kante die Gegenkante. `None`, wenn eine keine hat.
    fn pair(&mut self) -> Option<()> {
        // Beide Richtungen einer Strecke liegen nach dem Sortieren beieinander
        let mut all: Vec<([usize; 2], bool, usize)> = (0..self.faces.len() * 3)
            .map(|e| {
                let [a, b] = self.edge(e);
                ([a.min(b), a.max(b)], a > b, e)
            })
            .collect();
        all.sort_unstable();
        self.mates = vec![0; all.len()];
        for same in all.chunk_by(|a, b| a.0 == b.0) {
            let (there, back) = same.split_at(same.partition_point(|e| !e.1));
            if there.len() != back.len() {
                return None;
            }
            for (a, b) in there.iter().zip(back) {
                (self.mates[a.2], self.mates[b.2]) = (b.2, a.2);
            }
        }
        Some(())
    }

    fn lean(&mut self) {
        self.lean = vec![[0.0; 3]; self.spots.len()];
        for f in &self.faces {
            let p = f.map(|v| self.spots[v]);
            let n = unit(cross(minus(p[1], p[0]), minus(p[2], p[0])));
            self.out.push(n);
            for i in 0..3 {
                let a = unit(minus(p[(i + 1) % 3], p[i]));
                let b = unit(minus(p[(i + 2) % 3], p[i]));
                let angle = dot(a, b).clamp(-1.0, 1.0).acos();
                for (k, v) in self.lean[f[i]].iter_mut().enumerate() {
                    *v += n[k] * angle;
                }
            }
        }
    }
}

fn unit(v: Spot3) -> Spot3 {
    let l = dot(v, v).sqrt();
    if l > 0.0 { v.map(|c| c / l) } else { [0.0; 3] }
}
