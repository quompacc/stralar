//! Findet, wo sich zwei Körper durchdringen.
//!
//! Das Verfahren von Julian Smith: Jede Frage wird auf Vergleiche einzelner Zahlen
//! zurückgeführt, und jede Antwort geht in die nächste ein. Rechenfehler verschieben
//! dadurch höchstens einen Punkt, der Körper bleibt immer geschlossen. Liegen zwei Zahlen
//! genau gleich, entscheidet die Richtung der Fläche, als wäre der erste Körper um einen
//! Hauch größer oder kleiner. So gehen auch Körper, die genau aneinander stoßen.

use crate::solid::{Solid, Spot3, dot, minus};

/// So weit neben einem Dreieck kann kein Rechenfehler mehr etwas ändern, in mm.
const CLEAR: f64 = 1e-4;

/// Eine Kante des einen Körpers sticht durch ein Dreieck des anderen.
pub struct Stab {
    pub edge: usize,
    pub face: usize,
    /// Wie oft und in welche Richtung.
    pub count: i32,
    pub at: Spot3,
}

/// Vergleicht zwei Körper. `grow` ist 1, wenn der erste bei Gleichstand größer gilt, sonst −1.
pub struct Touch<'a> {
    pub p: &'a Solid,
    pub q: &'a Solid,
    pub grow: f64,
}

/// Bis zu zwei Stützpunkte links und rechts der gesuchten Stelle.
struct Sides<T> {
    first: Option<T>,
    second: Option<T>,
    shadows: bool,
}

impl<T> Sides<T> {
    fn new() -> Self {
        Self {
            first: None,
            second: None,
            shadows: false,
        }
    }

    /// Nimmt den ersten Punkt und den ersten auf der anderen Seite.
    fn offer(&mut self, hit: bool, make: impl FnOnce() -> T) {
        if self.first.is_none() {
            (self.first, self.shadows) = (Some(make()), hit);
        } else if self.second.is_none() && hit != self.shadows {
            self.second = Some(make());
        }
    }

    fn both(self) -> Option<[T; 2]> {
        Some([self.first?, self.second?])
    }
}

fn before(p: f64, q: f64, tie: f64) -> bool {
    if p == q { tie < 0.0 } else { p < q }
}

/// Punkt einer Strecke bei `x`, von dort die beiden anderen Maße.
fn between(l: Spot3, r: Spot3, x: f64) -> [f64; 2] {
    let (dl, dr) = (x - l[0], x - r[0]);
    let left = dl.abs() < dr.abs();
    let k = (if left { dl } else { dr }) / (r[0] - l[0]);
    if !k.is_finite() {
        return [l[1], l[2]];
    }
    let from = if left { l } else { r };
    [1, 2].map(|i| k * (r[i] - l[i]) + from[i])
}

/// Wo sich zwei Strecken in x und y kreuzen, dazu die Höhe auf jeder von beiden.
fn meet(p: [Spot3; 2], q: [Spot3; 2]) -> [f64; 4] {
    let (dl, dr) = (q[0][1] - p[0][1], q[1][1] - p[1][1]);
    let left = dl.abs() < dr.abs();
    let end = usize::from(!left);
    let k = (if left { dl } else { dr }) / (dl - dr);
    let k = if k.is_finite() { k } else { 0.0 };
    let along = |s: &[Spot3; 2], i: usize| k * (s[1][i] - s[0][i]) + s[end][i];
    let flat = (p[1][1] - p[0][1]).abs() < (q[1][1] - q[0][1]).abs();
    let y = along(if flat { &p } else { &q }, 1);
    [along(&p, 0), y, along(&p, 2), along(&q, 2)]
}

impl Touch<'_> {
    fn tie(&self, v: usize, axis: usize) -> f64 {
        self.grow * self.p.lean[v][axis]
    }

    /// Ob Ecke `v` in y vor der Kante `e` liegt, gesehen entlang x. `own` sagt, dass die
    /// Ecke zum ersten Körper gehört und die Kante zum zweiten, sonst andersherum.
    fn corner_edge(&self, v: usize, e: usize, own: bool) -> (i32, Option<[f64; 2]>) {
        let (one, two) = if own {
            (self.p, self.q)
        } else {
            (self.q, self.p)
        };
        let at = one.spots[v];
        let [s, t] = two.edge(e);
        let (from, to) = (two.spots[s], two.spots[t]);
        let hit = if own {
            let tie = self.tie(v, 0);
            i32::from(before(at[0], to[0], tie)) - i32::from(before(at[0], from[0], tie))
        } else {
            i32::from(before(from[0], at[0], self.tie(s, 0)))
                - i32::from(before(to[0], at[0], self.tie(t, 0)))
        };
        if hit == 0 {
            return (0, None);
        }
        let yz = between(from, to, at[0]);
        let ahead = if own {
            before(at[1], yz[0], self.tie(v, 1))
        } else {
            let near = |p: Spot3| dot(minus(p, at), minus(p, at));
            let end = if near(from) < near(to) { s } else { t };
            before(yz[0], at[1], self.tie(end, 1))
        };
        (if ahead { hit } else { 0 }, Some(yz))
    }

    /// Ob Kante `a` des ersten Körpers von oben gesehen Kante `b` des zweiten kreuzt und
    /// darunter liegt. Dazu der Punkt und beide Höhen.
    fn edge_edge(&self, a: usize, b: usize) -> (i32, Option<[f64; 4]>) {
        let mut hit = 0;
        let mut sides = Sides::new();
        for (i, v) in self.p.edge(a).into_iter().enumerate() {
            if let (s, Some([y, z])) = self.corner_edge(v, b, true) {
                hit += if i == 0 { -s } else { s };
                let p = self.p.spots[v];
                sides.offer(s != 0, || (p, [p[0], y, z]));
            }
        }
        for (i, v) in self.q.edge(b).into_iter().enumerate() {
            if let (s, Some([y, z])) = self.corner_edge(v, a, false) {
                hit += if i == 0 { -s } else { s };
                let q = self.q.spots[v];
                sides.offer(s != 0, || ([q[0], y, z], q));
            }
        }
        let Some([(p0, q0), (p1, q1)]) = sides.both() else {
            return (0, None);
        };
        if hit == 0 {
            return (0, None);
        }
        let at = meet([p0, p1], [q0, q1]);
        let near = |v: usize| {
            let d = minus(self.p.spots[v], [at[0], at[1], at[2]]);
            dot(d, d)
        };
        let [s, t] = self.p.edge(a);
        let end = if near(s) < near(t) { s } else { t };
        let below = before(at[2], at[3], self.tie(end, 2));
        (if below { hit } else { 0 }, Some(at))
    }

    /// Ob Ecke `v` unter dem Dreieck `f` des anderen Körpers liegt, dazu dessen Höhe dort.
    fn corner_face(&self, v: usize, f: usize, own: bool) -> (i32, Option<f64>) {
        let (one, two) = if own {
            (self.p, self.q)
        } else {
            (self.q, self.p)
        };
        let at = one.spots[v];
        let corners = two.faces[f].map(|c| two.spots[c]);
        if (0..2)
            .any(|i| corners.iter().all(|c| c[i] < at[i]) || corners.iter().all(|c| c[i] > at[i]))
        {
            return (0, None);
        }
        let mut hit = 0;
        let mut sides = Sides::new();
        for e in 3 * f..3 * f + 3 {
            let leads = two.leads(e);
            let e = if leads { e } else { two.mates[e] };
            if let (s, Some(yz)) = self.corner_edge(v, e, own) {
                hit += if own == leads { -s } else { s };
                sides.offer(s != 0, || yz);
            }
        }
        let Some([a, b]) = sides.both() else {
            return (0, None);
        };
        if hit == 0 {
            return (0, None);
        }
        let z = between([a[0], a[1], 0.0], [b[0], b[1], 0.0], at[1])[0];
        let below = if own {
            before(at[2], z, self.tie(v, 2))
        } else {
            let near = |c: &usize| {
                let d = minus(two.spots[*c], at);
                dot(d, d)
            };
            let close = two.faces[f]
                .into_iter()
                .min_by(|a, b| near(a).total_cmp(&near(b)))
                .unwrap_or(0);
            before(z, at[2], self.tie(close, 2))
        };
        (if below { hit } else { 0 }, Some(z))
    }

    /// Ob Kante `e` durch das Dreieck `f` des anderen Körpers sticht und wo.
    fn edge_face(&self, e: usize, f: usize, own: bool) -> Option<Stab> {
        let (one, two) = if own {
            (self.p, self.q)
        } else {
            (self.q, self.p)
        };
        let mut hit = 0;
        let mut sides = Sides::new();
        for (i, v) in one.edge(e).into_iter().enumerate() {
            if let (s, Some(z)) = self.corner_face(v, f, own) {
                hit += if (i == 0) == own { s } else { -s };
                let [x, y, h] = one.spots[v];
                sides.offer(s != 0, || ([x, h, y], [x, z, y]));
            }
        }
        for b in 3 * f..3 * f + 3 {
            let leads = two.leads(b);
            let b = if leads { b } else { two.mates[b] };
            let (s, at) = if own {
                self.edge_edge(e, b)
            } else {
                self.edge_edge(b, e)
            };
            if let Some([x, y, z, w]) = at {
                hit -= if leads { s } else { -s };
                let (z, w) = if own { (z, w) } else { (w, z) };
                sides.offer(s != 0, || ([x, z, y], [x, w, y]));
            }
        }
        let [(a0, b0), (a1, b1)] = sides.both()?;
        (hit != 0).then(|| {
            let [x, z, y, _] = meet([a0, a1], [b0, b1]);
            Stab {
                edge: e,
                face: f,
                count: hit,
                at: [x, y, z],
            }
        })
    }

    /// Alle Stellen, an denen Kanten des einen durch Dreiecke des anderen stechen.
    pub fn stabs(&self, own: bool) -> Vec<Stab> {
        let (one, two) = if own {
            (self.p, self.q)
        } else {
            (self.q, self.p)
        };
        let grid = Grid::new(two);
        let found = parallel(one.mates.len(), |edges| {
            let mut out = Vec::new();
            let mut near = Vec::new();
            for e in edges.filter(|e| one.leads(*e)) {
                let [a, b] = one.edge(e).map(|v| one.spots[v]);
                let low: Spot3 = std::array::from_fn(|i| a[i].min(b[i]));
                let high: Spot3 = std::array::from_fn(|i| a[i].max(b[i]));
                if low[2] > grid.high[2] || high[2] < grid.low[2] {
                    continue;
                }
                near.clear();
                grid.each([low, high], |f| {
                    let t = two.faces[f].map(|v| two.spots[v]);
                    let apart = (0..3).any(|i| {
                        t.iter().all(|p| p[i] < low[i]) || t.iter().all(|p| p[i] > high[i])
                    });
                    // Weit weg von der Ebene des Dreiecks erspart es die genaue Prüfung
                    let off = |p: Spot3| dot(two.out[f], minus(p, t[0]));
                    let (u, v) = (off(a), off(b));
                    let beside = u.min(v) > CLEAR || u.max(v) < -CLEAR;
                    if !apart && !beside {
                        near.push(f);
                    }
                });
                // Große Dreiecke liegen in mehreren Feldern
                near.sort_unstable();
                near.dedup();
                out.extend(near.iter().filter_map(|f| self.edge_face(e, *f, own)));
            }
            out
        });
        found.into_iter().flatten().collect()
    }

    /// Wie oft jede Ecke im anderen Körper steckt.
    pub fn depth(&self, own: bool) -> Vec<i32> {
        let (one, two) = if own {
            (self.p, self.q)
        } else {
            (self.q, self.p)
        };
        let grid = Grid::new(two);
        let deep = |v: usize| {
            let mut n = 0;
            grid.each([one.spots[v]; 2], |f| {
                let s = self.corner_face(v, f, own).0;
                n += if own { s } else { -s };
            });
            n
        };
        let found = parallel(one.spots.len(), |all| all.map(deep).collect::<Vec<_>>());
        found.into_iter().flatten().collect()
    }
}

/// Teilt die Zahlen unter `n` auf alle Prozessorkerne auf. Die Reihenfolge bleibt.
fn parallel<T: Send>(n: usize, f: impl Fn(std::ops::Range<usize>) -> T + Sync) -> Vec<T> {
    let hands = std::thread::available_parallelism().map_or(4, usize::from);
    let each = n.div_ceil(hands).max(1000);
    std::thread::scope(|s| {
        let work = |from: usize| {
            let (f, to) = (&f, (from + each).min(n));
            s.spawn(move || f(from..to))
        };
        let hands: Vec<_> = (0..n).step_by(each).map(work).collect();
        let done = hands.into_iter().map(|h| match h.join() {
            Ok(v) => v,
            Err(e) => std::panic::resume_unwind(e),
        });
        done.collect()
    })
}

/// Dreiecke nach ihrem Platz von oben gesehen, damit nicht jedes mit jedem verglichen wird.
struct Grid {
    low: Spot3,
    high: Spot3,
    size: [f64; 2],
    count: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(s: &Solid) -> Self {
        let used = || s.faces.iter().flatten().map(|v| s.spots[*v]);
        let low = used().fold([f64::MAX; 3], |a, p| {
            std::array::from_fn(|i| a[i].min(p[i]))
        });
        let high = used().fold([f64::MIN; 3], |a, p| {
            std::array::from_fn(|i| a[i].max(p[i]))
        });
        let count = ((s.faces.len() as f64).sqrt() as usize).clamp(1, 512);
        let mut g = Grid {
            low,
            high,
            size: [0, 1].map(|i| ((high[i] - low[i]) / count as f64).max(1e-9)),
            count,
            cells: vec![Vec::new(); count * count],
        };
        for (f, t) in s.faces.iter().enumerate() {
            let t = t.map(|v| s.spots[v]);
            let a = t
                .iter()
                .fold(t[0], |a, p| std::array::from_fn(|i| a[i].min(p[i])));
            let b = t
                .iter()
                .fold(t[0], |a, p| std::array::from_fn(|i| a[i].max(p[i])));
            for c in g.around([a, b]) {
                g.cells[c].push(f as u32);
            }
        }
        g
    }

    fn around(&self, [low, high]: [Spot3; 2]) -> impl Iterator<Item = usize> + use<> {
        let cell = |v: f64, i: usize| {
            (((v - self.low[i]) / self.size[i]).max(0.0) as usize).min(self.count - 1)
        };
        let (x, y) = (
            cell(low[0], 0)..=cell(high[0], 0),
            cell(low[1], 1)..=cell(high[1], 1),
        );
        let n = self.count;
        y.flat_map(move |y| x.clone().map(move |x| y * n + x))
    }

    fn each(&self, [low, high]: [Spot3; 2], mut f: impl FnMut(usize)) {
        if (0..2).any(|i| low[i] > self.high[i] || high[i] < self.low[i]) {
            return;
        }
        for c in self.around([low, high]) {
            self.cells[c].iter().for_each(|k| f(*k as usize));
        }
    }
}
