//! Repariert Netze aus dem Internet: Risse, verdrehte Flächen und Löcher.
//!
//! Ein Loch kostet sonst in jeder Schicht, die es berührt, den ganzen Umriss. Die Dreiecke
//! behalten ihre Nummern, denn daran hängt die Bemalung. Neue kommen hinten dazu.

use crate::patch::{Corner, patch};
use crate::solid::{cross, dot, minus};
use crate::{Point, Triangle};
use std::collections::{HashMap, HashSet};

/// Was an einem Netz zu tun war.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Mends {
    /// Geschlossene Löcher. Haarrisse zählen nicht.
    pub holes: usize,
    /// Dreiecke, deren Innenseite außen lag.
    pub turned: usize,
    /// Löcher, die offen bleiben mussten.
    pub open: usize,
}

impl Mends {
    pub fn plus(self, o: Self) -> Self {
        Self {
            holes: self.holes + o.holes,
            turned: self.turned + o.turned,
            open: self.open + o.open,
        }
    }
}

/// So weit rücken Ecken an einem Rand zusammen, erst wenig und dann mehr, in mm.
const NEAR: [f32; 3] = [0.002, 0.01, 0.05];
/// Kleinere Löcher sind Haarrisse, in mm².
const CRACK: f64 = 0.001;
/// Ränder mit mehr Ecken dauern zu lange.
const LONGEST: usize = 6000;
/// Ab diesem Anteil verdrehter Dreiecke sagt die Mehrheit nichts mehr.
const UNSURE: f64 = 0.3;
/// Höchstens so viele Stücke werden darauf geprüft, ob sie Hohlräume sind, mit so vielen Ecken.
const PIECES: usize = 40;
const SAMPLES: usize = 9;

/// Ein Dreieck und die Kante darin, `back` läuft sie von der größeren Ecke zur kleineren.
#[derive(Clone, Copy)]
struct Side {
    ends: [u32; 2],
    face: u32,
    back: bool,
}

struct Net<'a> {
    mesh: &'a mut Vec<Triangle>,
    spots: Vec<Point>,
    faces: Vec<[u32; 3]>,
    /// Alle Kanten, dieselben Strecken beieinander.
    sides: Vec<Side>,
}

/// Repariert, was zu reparieren ist. Ein heiles Netz bleibt, wie es war.
pub fn mend(mesh: &mut Vec<Triangle>) -> Mends {
    let mut net = Net::new(mesh);
    let mut out = Mends::default();
    if !net.is_closed() {
        net.weld();
        out.turned += net.align();
        (out.holes, out.open) = net.close();
    }
    out.turned += net.face_out();
    out
}

impl<'a> Net<'a> {
    fn new(mesh: &'a mut Vec<Triangle>) -> Self {
        let mut order: Vec<(Point, u32)> = (0u32..)
            .zip(mesh.iter().flatten())
            // Plus 0 macht aus −0 eine 0
            .map(|(i, p)| (p.map(|v| v + 0.0), i))
            .collect();
        let place = |a: &Point, b: &Point| {
            let k = (0..3).find(|k| a[*k] != b[*k]).unwrap_or(0);
            a[k].total_cmp(&b[k])
        };
        order.sort_unstable_by(|a, b| place(&a.0, &b.0));
        let mut faces = vec![[0; 3]; mesh.len()];
        let mut spots: Vec<Point> = Vec::with_capacity(mesh.len() / 2 + 3);
        for (p, i) in order {
            if spots.last() != Some(&p) {
                spots.push(p);
            }
            faces[i as usize / 3][i as usize % 3] = spots.len() as u32 - 1;
        }
        let mut net = Net {
            mesh,
            spots,
            faces,
            sides: Vec::new(),
        };
        net.sort();
        net
    }

    fn sort(&mut self) {
        let faces = (0u32..).zip(&self.faces);
        self.sides = faces
            .flat_map(|(face, f)| [[f[0], f[1]], [f[1], f[2]], [f[2], f[0]]].map(|e| (face, e)))
            .filter(|(_, [a, b])| a != b)
            .map(|(face, [a, b])| Side {
                ends: [a.min(b), a.max(b)],
                face,
                back: a > b,
            })
            .collect();
        self.sides.sort_unstable_by_key(|s| (s.ends, s.back));
    }

    /// Je Strecke alle Dreiecke daran.
    fn lines(&self) -> impl Iterator<Item = &[Side]> {
        self.sides.chunk_by(|a, b| a.ends == b.ends)
    }

    fn is_closed(&self) -> bool {
        self.lines().all(|l| excess(l) == 0)
    }

    /// Rückt Ecken an freien Rändern zusammen, die dieselbe sein sollten.
    fn weld(&mut self) {
        for near in NEAR {
            let alone = self.lines().filter(|l| l.len() == 1);
            let mut rim: Vec<u32> = alone.flat_map(|l| l[0].ends).collect();
            if rim.is_empty() {
                return;
            }
            rim.sort_unstable();
            rim.dedup();
            let cell = |p: Point| p.map(|v| (v / near).floor() as i64);
            let mut kept: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
            let mut moved: HashMap<u32, u32> = HashMap::new();
            for v in rim {
                let p = self.spots[v as usize];
                let c = cell(p);
                let around =
                    (0..27).map(|i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
                let close = around.filter_map(|c| kept.get(&c)).flatten();
                let best = close
                    .map(|k| (far(self.spots[*k as usize], p), *k))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .filter(|b| b.0 <= near);
                match best {
                    Some((_, k)) => {
                        moved.insert(v, k);
                    }
                    None => kept.entry(c).or_default().push(v),
                }
            }
            if moved.is_empty() {
                continue;
            }
            for (f, t) in self.faces.iter_mut().zip(self.mesh.iter_mut()) {
                for (v, p) in f.iter_mut().zip(t) {
                    if let Some(k) = moved.get(v) {
                        (*v, *p) = (*k, self.spots[*k as usize]);
                    }
                }
            }
            self.sort();
        }
    }

    fn turn(&mut self, face: usize) {
        self.faces[face].swap(1, 2);
        self.mesh[face].swap(1, 2);
    }

    /// Dreiecke, die über eine Kante zu zweit zusammenhängen, und ob sie sich dort einig sind.
    fn neighbours(&self) -> Vec<Vec<(u32, bool)>> {
        let mut out = vec![Vec::new(); self.faces.len()];
        for l in self.lines() {
            if let [a, b] = l {
                let agree = a.back != b.back;
                out[a.face as usize].push((b.face, agree));
                out[b.face as usize].push((a.face, agree));
            }
        }
        out
    }

    /// Dreht einzelne Dreiecke so wie ihre Nachbarn.
    fn align(&mut self) -> usize {
        let near = self.neighbours();
        let mut side: Vec<Option<bool>> = vec![None; self.faces.len()];
        let mut turned = 0;
        for first in 0..self.faces.len() {
            if side[first].is_some() {
                continue;
            }
            side[first] = Some(false);
            let mut piece = vec![first];
            let mut at = 0;
            while let Some(&i) = piece.get(at) {
                at += 1;
                let own = side[i] == Some(true);
                for (n, agree) in &near[i] {
                    let n = *n as usize;
                    if side[n].is_none() {
                        side[n] = Some(own == *agree);
                        piece.push(n);
                    }
                }
            }
            let is = |f: &usize| side[*f] == Some(true);
            let odd = piece.iter().filter(|f| is(f)).count();
            let share = odd as f64 / piece.len() as f64;
            let wrong = if (UNSURE..=1.0 - UNSURE).contains(&share) {
                // Dann soll das Stück außen haben, was außen ist
                let volume = |f: &usize| self.volume(*f) * if is(f) { -1.0 } else { 1.0 };
                piece.iter().map(volume).sum::<f64>() > 0.0
            } else {
                share < 0.5
            };
            for f in piece.into_iter().filter(|f| is(f) == wrong) {
                self.turn(f);
                turned += 1;
            }
        }
        if turned > 0 {
            self.sort();
        }
        turned
    }

    /// Rauminhalt zwischen einem Dreieck und dem Nullpunkt, mal sechs.
    fn volume(&self, face: usize) -> f64 {
        let [a, b, c] = self.mesh[face].map(|p| p.map(f64::from));
        dot(a, cross(b, c))
    }

    /// Schließt alle Löcher. Gibt zurück, wie viele es waren und wie viele bleiben.
    fn close(&mut self) -> (usize, usize) {
        let (mut holes, mut open) = (0, 0);
        // Doppelte Flächen haben auch einen Rand, aber dahinter ist kein Loch
        let alone = self.lines().filter(|l| l.len() == 1).map(|l| l[0].ends);
        let alone: HashSet<[u32; 2]> = alone.collect();
        for ring in self.rims() {
            if ring.len() > LONGEST {
                open += 1;
                continue;
            }
            let p: Vec<[f64; 3]> = ring
                .iter()
                .map(|v| self.spots[*v as usize].map(f64::from))
                .collect();
            // Die Richtung, aus der das Loch am größten aussieht
            let mut n = [0.0; 3];
            for i in 1..p.len() - 1 {
                let c = cross(minus(p[i], p[0]), minus(p[i + 1], p[0]));
                n = std::array::from_fn(|k| n[k] + c[k]);
            }
            let size = dot(n, n).sqrt();
            let next = ring.iter().cycle().skip(1);
            let gap = ring
                .iter()
                .zip(next)
                .any(|(a, b)| alone.contains(&[*a.min(b), *a.max(b)]));
            holes += usize::from(gap && size / 2.0 > CRACK);
            let flat = |v: [f64; 3]| -> [f64; 2] {
                let k = (0..3).max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs()));
                let (x, y) = match k {
                    Some(0) => (v[1], v[2]),
                    Some(1) => (v[2], v[0]),
                    _ => (v[0], v[1]),
                };
                if n[k.unwrap_or(2)] < 0.0 {
                    [y, x]
                } else {
                    [x, y]
                }
            };
            let corners: Vec<Corner> = p.iter().map(|v| flat(*v)).enumerate().collect();
            for t in patch(vec![corners]) {
                let f = t.map(|i| ring[i]);
                self.mesh.push(f.map(|v| self.spots[v as usize]));
                self.faces.push(f);
            }
        }
        if self.faces.len() * 3 > self.sides.len() {
            self.sort();
        }
        (holes, open)
    }

    /// Die Ränder der Löcher, so herum, wie neue Flächen sie brauchen. Bis auf die gemeinsame
    /// Ecke hängen sie nicht zusammen.
    fn rims(&self) -> Vec<Vec<u32>> {
        let mut starts: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut firsts = Vec::new();
        for l in self.lines() {
            let more = excess(l);
            let [low, high] = l[0].ends;
            let (from, to) = if more > 0 { (high, low) } else { (low, high) };
            for _ in 0..more.abs() {
                starts.entry(from).or_default().push(to);
                firsts.push(from);
            }
        }
        let mut out = Vec::new();
        for first in firsts {
            let mut way = vec![first];
            let mut place = HashMap::from([(first, 0)]);
            while let Some(to) = way.last().and_then(|v| starts.get_mut(v)?.pop()) {
                if let Some(from) = place.get(&to).copied() {
                    let ring: Vec<u32> = way.drain(from + 1..).collect();
                    for v in &ring {
                        place.remove(v);
                    }
                    out.push(std::iter::once(to).chain(ring).collect());
                } else {
                    place.insert(to, way.len());
                    way.push(to);
                }
            }
        }
        out
    }

    /// Dreht ganze Körper um, deren Innenseite außen liegt. Hohlräume bleiben, wie sie sind.
    fn face_out(&mut self) -> usize {
        let whole: f64 = (0..self.faces.len()).map(|f| self.volume(f)).sum();
        if whole < 0.0 {
            (0..self.faces.len()).for_each(|f| self.turn(f));
        }
        let mut turned = if whole < 0.0 { self.faces.len() } else { 0 };
        let mut wrong: Vec<(f64, Vec<usize>)> = self
            .pieces()
            .into_iter()
            .map(|p| (p.iter().map(|f| self.volume(*f)).sum::<f64>(), p))
            .filter(|p| p.0 < 0.0)
            .collect();
        wrong.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, piece) in wrong.into_iter().take(PIECES) {
            let mut own = vec![false; self.faces.len()];
            piece.iter().for_each(|f| own[*f] = true);
            let step = (piece.len() / SAMPLES).max(1);
            let mut some = piece.iter().step_by(step).take(SAMPLES);
            if some.all(|f| self.is_inside(self.mesh[*f][0], &own)) {
                continue;
            }
            turned += piece.len();
            piece.into_iter().for_each(|f| self.turn(f));
        }
        turned
    }

    /// Die Dreiecke jedes zusammenhängenden Stücks.
    fn pieces(&self) -> Vec<Vec<usize>> {
        let mut root: Vec<u32> = (0..self.spots.len() as u32).collect();
        fn top(root: &mut [u32], mut v: u32) -> usize {
            while root[v as usize] != v {
                root[v as usize] = root[root[v as usize] as usize];
                v = root[v as usize];
            }
            v as usize
        }
        for f in &self.faces {
            let a = top(&mut root, f[0]);
            for v in &f[1..] {
                let b = top(&mut root, *v);
                root[b] = a as u32;
            }
        }
        let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            out.entry(top(&mut root, f[0])).or_default().push(i);
        }
        out.into_values().collect()
    }

    /// Ob ein Punkt im Körper liegt, ohne die Dreiecke in `but`. Zählt, was senkrecht darüber
    /// hinein- und hinausführt.
    fn is_inside(&self, p: Point, but: &[bool]) -> bool {
        // Etwas daneben, damit der Strahl keine Ecke trifft
        let p = [
            f64::from(p[0]) + 1.3e-4,
            f64::from(p[1]) + 0.7e-4,
            f64::from(p[2]),
        ];
        let mut depth = 0;
        for (t, but) in self.mesh.iter().zip(but) {
            if *but {
                continue;
            }
            let [a, b, c] = t.map(|q| q.map(f64::from));
            let twist = |a: [f64; 3], b: [f64; 3]| {
                (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
            };
            let w = [twist(b, c), twist(c, a), twist(a, b)];
            let up = w.iter().all(|v| *v > 0.0);
            if !up && !w.iter().all(|v| *v < 0.0) {
                continue;
            }
            let sum: f64 = w.iter().sum();
            if (w[0] * a[2] + w[1] * b[2] + w[2] * c[2]) / sum > p[2] {
                depth += if up { 1 } else { -1 };
            }
        }
        depth != 0
    }
}

/// Um wie viel öfter eine Strecke hin- als zurückläuft.
fn excess(line: &[Side]) -> i64 {
    let back = line.iter().filter(|s| s.back).count() as i64;
    line.len() as i64 - 2 * back
}

fn far(a: Point, b: Point) -> f32 {
    let d: f32 = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum();
    d.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::split::tests::{prism, square};

    fn volume(m: &[Triangle]) -> f64 {
        let one = |t: &Triangle| {
            let [a, b, c] = t.map(|p| p.map(f64::from));
            dot(a, cross(b, c)) / 6.0
        };
        m.iter().map(one).sum()
    }

    fn block(from: f32, to: f32) -> Vec<Triangle> {
        prism(&[square(from, to)], from, to)
    }

    fn mended(mut m: Vec<Triangle>) -> (Vec<Triangle>, Mends) {
        let note = mend(&mut m);
        assert!(Net::new(&mut m).is_closed());
        (m, note)
    }

    #[test]
    fn a_whole_mesh_stays_as_it_is() {
        let m = block(0.0, 10.0);
        assert_eq!(mended(m.clone()), (m, Mends::default()));
    }

    #[test]
    fn every_missing_triangle_is_put_back() {
        for gone in 0..12 {
            let mut m = block(0.0, 10.0);
            m.remove(gone);
            let (m, note) = mended(m);
            assert_eq!((m.len(), note.holes, note.open), (12, 1, 0));
            assert!((volume(&m) - 1000.0).abs() < 1e-3);
        }
        // Eine ganze Seite fehlt
        let flat = |t: &Triangle| t.iter().all(|p| p[2] == 10.0);
        let mut m = block(0.0, 10.0);
        m.retain(|t| !flat(t));
        assert!((volume(&mended(m).0) - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn turned_triangles_are_turned_back() {
        for wrong in 0..12 {
            let mut m = block(0.0, 10.0);
            m[wrong].swap(1, 2);
            let (m, note) = mended(m);
            assert_eq!(
                note,
                Mends {
                    turned: 1,
                    ..Mends::default()
                }
            );
            assert!((volume(&m) - 1000.0).abs() < 1e-3);
        }
        let mut m = block(0.0, 10.0);
        m.iter_mut().for_each(|t| t.swap(1, 2));
        assert!((volume(&mended(m).0) - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn cracks_close_without_a_word() {
        let mut m = block(0.0, 10.0);
        // Jedes Dreieck mit etwas anderen Ecken
        for (i, v) in m.iter_mut().flatten().flatten().enumerate() {
            *v += [0.0, 0.004, -0.003, 0.002][i % 4];
        }
        let (m, note) = mended(m);
        assert_eq!(note, Mends::default());
        assert!((volume(&m) - 1000.0).abs() < 3.0);
    }

    #[test]
    fn a_hollow_stays_hollow_and_a_neighbour_is_turned() {
        let inside = |m: Vec<Triangle>| m.into_iter().map(|[a, b, c]| [a, c, b]);
        let mut m = block(0.0, 20.0);
        m.extend(inside(block(5.0, 10.0)));
        assert_eq!(mended(m.clone()), (m, Mends::default()));
        let mut m = block(0.0, 20.0);
        m.extend(inside(block(30.0, 40.0)));
        let (m, note) = mended(m);
        assert_eq!(note.turned, 12);
        assert!((volume(&m) - 9000.0).abs() < 1e-2);
    }

    #[test]
    fn a_doubled_face_is_no_hole() {
        let mut m = block(0.0, 10.0);
        m.push(m[3]);
        let (m, note) = mended(m);
        assert_eq!(note, Mends::default());
        assert!((volume(&m) - 1000.0).abs() < 1e-3);
    }

    #[test]
    fn a_sheet_without_a_body_ends_as_nothing() {
        let (m, _) = mended(vec![[[0.0; 3], [5.0, 0.0, 0.0], [0.0, 5.0, 0.0]]]);
        assert!(volume(&m).abs() < 1e-9);
    }
}
