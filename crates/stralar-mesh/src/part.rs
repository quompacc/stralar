//! Ein Teil und seine Lage auf der Druckplatte.

use crate::paint::Paint;
use crate::{Point, Triangle};
use std::sync::Arc;

type Matrix = [[f32; 3]; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    pub fn of(points: impl IntoIterator<Item = Point>) -> Self {
        let mut b = Bounds {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        };
        for p in points {
            for i in 0..3 {
                b.min[i] = b.min[i].min(p[i]);
                b.max[i] = b.max[i].max(p[i]);
            }
        }
        b
    }

    pub fn size(&self) -> Point {
        std::array::from_fn(|i| self.max[i] - self.min[i])
    }
}

/// Treffer eines Strahls: Entfernung und getroffenes Dreieck.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub far: f32,
    /// Nummer des Dreiecks im Netz.
    pub index: usize,
    pub face: Triangle,
}

/// Ein Teil auf der Druckplatte. Es steht immer auf dem Bett.
#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,
    pub(crate) mesh: Arc<Vec<Triangle>>,
    pub(crate) turn: Matrix,
    /// Gespiegelt laufen die Ecken jedes Dreiecks andersherum.
    mirrored: bool,
    pub scale: f32,
    /// Mitte auf der Druckplatte.
    pub at: [f32; 2],
    bounds: Bounds,
    pub(crate) paint: [Paint; 2],
}

const UPRIGHT: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl Part {
    pub fn new(name: String, mut mesh: Vec<Triangle>) -> Self {
        // Um die Mitte herum rechnen, sonst leidet die Genauigkeit
        let b = Bounds::of(mesh.iter().flatten().copied());
        let c: Point = std::array::from_fn(|i| (b.min[i] + b.max[i]) / 2.0);
        for p in mesh.iter_mut().flatten() {
            for i in 0..3 {
                p[i] -= c[i];
            }
        }
        let mut part = Part {
            name,
            mesh: Arc::new(mesh),
            turn: UPRIGHT,
            mirrored: false,
            scale: 1.0,
            at: [0.0; 2],
            bounds: b,
            paint: Default::default(),
        };
        part.measure();
        part
    }

    fn measure(&mut self) {
        let mesh = Arc::clone(&self.mesh);
        self.bounds = Bounds::of(
            mesh.iter()
                .flatten()
                .map(|p| scaled(apply(&self.turn, *p), self.scale)),
        );
    }

    /// Dreht um eine Achse der Druckplatte.
    pub fn turn(&mut self, axis: usize, degrees: f32) {
        let (s, c) = degrees.to_radians().sin_cos();
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut m = UPRIGHT;
        m[a][a] = c;
        m[a][b] = -s;
        m[b][a] = s;
        m[b][b] = c;
        self.turn = multiply(&m, &self.turn);
        self.measure();
    }

    /// Spiegelt entlang einer Achse der Druckplatte.
    pub fn mirror(&mut self, axis: usize) {
        self.turn[axis] = self.turn[axis].map(|v| -v);
        self.mirrored = !self.mirrored;
        self.measure();
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(0.01, 100.0);
        self.measure();
    }

    /// Stellt das Teil auf die Fläche, auf der es am besten steht.
    pub fn lay_flat(&mut self) {
        let mut faces: Vec<(Point, f32)> = Vec::new();
        for t in self.mesh.iter() {
            let c = cross(t);
            let area = dot(c, c).sqrt();
            if area < 1e-9 {
                continue;
            }
            let n: Point = std::array::from_fn(|i| c[i] / area);
            match faces.iter().position(|(m, _)| dot(*m, n) > 0.9999) {
                Some(i) => faces[i].1 += area,
                None if faces.len() < 4096 => faces.push((n, area)),
                None => {}
            }
        }
        faces.sort_by(|a, b| b.1.total_cmp(&a.1));
        // Eine Standfläche muss außen liegen: Kein Punkt darf dahinter sein
        let best = faces.iter().take(64).find(|(n, _)| {
            let far = self
                .mesh
                .iter()
                .flatten()
                .map(|p| dot(*n, *p))
                .fold(f32::MIN, f32::max);
            let face = self.mesh.iter().filter(|t| {
                let c = cross(t);
                dot(c, *n) > 0.9999 * dot(c, c).sqrt()
            });
            face.flatten().any(|p| dot(*n, *p) > far - 0.01)
        });
        if let Some((n, _)) = best {
            // Erst spiegeln, dann drehen: Ein gespiegeltes Teil bleibt gespiegelt
            let mut flip = UPRIGHT;
            flip[0][0] = if self.mirrored { -1.0 } else { 1.0 };
            let turn = onto(apply(&flip, *n), [0.0, 0.0, -1.0]);
            self.turn = multiply(&turn, &flip);
            self.measure();
        }
    }

    /// Maße, so wie das Teil gerade steht.
    pub fn size(&self) -> Point {
        self.bounds.size()
    }

    pub fn bounds(&self) -> Bounds {
        let o = self.offset();
        Bounds {
            min: std::array::from_fn(|i| self.bounds.min[i] + o[i]),
            max: std::array::from_fn(|i| self.bounds.max[i] + o[i]),
        }
    }

    fn offset(&self) -> Point {
        let b = &self.bounds;
        [
            self.at[0] - (b.min[0] + b.max[0]) / 2.0,
            self.at[1] - (b.min[1] + b.max[1]) / 2.0,
            -b.min[2],
        ]
    }

    /// Rechnet Dreiecke des Netzes an ihren Platz auf der Druckplatte um.
    pub(crate) fn placing(&self) -> impl Fn(&Triangle) -> Triangle + '_ {
        let o = self.offset();
        move |t| {
            let [a, b, c] = t.map(|p| {
                let q = scaled(apply(&self.turn, p), self.scale);
                [q[0] + o[0], q[1] + o[1], q[2] + o[2]]
            });
            if self.mirrored { [a, c, b] } else { [a, b, c] }
        }
    }

    /// Die Dreiecke an ihrem Platz auf der Druckplatte.
    pub fn placed(&self) -> impl Iterator<Item = Triangle> + '_ {
        self.mesh.iter().map(self.placing())
    }

    /// Ein Punkt der Druckplatte in den Maßen des Netzes.
    pub(crate) fn to_mesh(&self, p: Point) -> Point {
        let o = self.offset();
        let q: Point = std::array::from_fn(|i| p[i] - o[i]);
        scaled(self.unturn(q), 1.0 / self.scale)
    }

    /// Nimmt Drehung und Spiegelung zurück.
    fn unturn(&self, p: Point) -> Point {
        std::array::from_fn(|i| (0..3).map(|k| self.turn[k][i] * p[k]).sum())
    }

    pub fn triangles(&self) -> usize {
        self.mesh.len()
    }

    /// Wo ein Strahl das Teil zuerst trifft.
    pub fn hit(&self, from: Point, dir: Point) -> Option<Hit> {
        let b = self.bounds();
        let (mut near, mut far) = (0.0f32, f32::MAX);
        for i in 0..3 {
            let (a, c) = ((b.min[i] - from[i]) / dir[i], (b.max[i] - from[i]) / dir[i]);
            near = near.max(a.min(c));
            far = far.min(a.max(c));
        }
        if near > far {
            return None;
        }
        // Den Strahl umrechnen statt aller Dreiecke: Das hält auch große Netze flüssig
        let (from, dir) = (self.to_mesh(from), self.unturn(dir));
        let faces = self.mesh.iter().enumerate();
        let (index, far) = faces
            .filter_map(|(i, t)| Some((i, ray(from, dir, t)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(Hit {
            far: far * self.scale,
            index,
            face: self.placing()(&self.mesh[index]),
        })
    }
}

fn ray(o: Point, d: Point, t: &Triangle) -> Option<f32> {
    let sub = |a: Point, b: Point| -> Point { std::array::from_fn(|i| a[i] - b[i]) };
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross3(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = sub(o, t[0]);
    let u = dot(s, p) / det;
    let q = cross3(s, e1);
    let v = dot(d, q) / det;
    let far = dot(e2, q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0).then_some(far)
}

pub(crate) fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross3(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn cross(t: &Triangle) -> Point {
    let sub = |a: Point, b: Point| -> Point { std::array::from_fn(|i| a[i] - b[i]) };
    cross3(sub(t[1], t[0]), sub(t[2], t[0]))
}

pub(crate) fn apply(m: &Matrix, p: Point) -> Point {
    std::array::from_fn(|i| dot(m[i], p))
}

fn scaled(p: Point, s: f32) -> Point {
    p.map(|v| v * s)
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// Die Drehung, die `a` auf `b` legt (Rodrigues).
fn onto(a: Point, b: Point) -> Matrix {
    let c = dot(a, b);
    if c > 0.99999 {
        return UPRIGHT;
    }
    if c < -0.99999 {
        return [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    }
    let v = cross3(a, b);
    let k: Matrix = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
    let kk = multiply(&k, &k);
    std::array::from_fn(|i| std::array::from_fn(|j| UPRIGHT[i][j] + k[i][j] + kk[i][j] / (1.0 + c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ein Keil: unten eine Spitze, die größte Fläche liegt schräg.
    fn wedge() -> Vec<Triangle> {
        let (a, b, c) = ([0.0, 0.0, 0.0], [10.0, 0.0, 10.0], [0.0, 0.0, 20.0]);
        let up = |p: Point| [p[0], 30.0, p[2]];
        let quad = |p: Point, q: Point| [[p, q, up(q)], [p, up(q), up(p)]];
        let mut t = vec![[a, c, b], [up(a), up(b), up(c)]];
        t.extend(quad(b, a));
        t.extend(quad(c, b));
        t.extend(quad(a, c));
        t
    }

    fn fixed(mesh: Vec<Triangle>) -> Vec<Triangle> {
        // Außen zeigt nach außen, egal wie die Punkte liefen
        let b = Bounds::of(mesh.iter().flatten().copied());
        let mid: Point = std::array::from_fn(|i| (b.min[i] + b.max[i]) / 2.0);
        mesh.into_iter()
            .map(|t| {
                let out: Point = std::array::from_fn(|i| {
                    t[0][i] + t[1][i] + t[2][i] - 3.0 * (mid[i] - if i == 0 { 1.0 } else { 0.0 })
                });
                if dot(cross(&t), out) < 0.0 {
                    [t[0], t[2], t[1]]
                } else {
                    t
                }
            })
            .collect()
    }

    #[test]
    fn a_part_always_stands_on_the_bed() {
        let mut p = Part::new("Keil".into(), fixed(wedge()));
        p.at = [128.0, 100.0];
        for (axis, by) in [(0, 33.0), (1, 71.0), (2, 10.0)] {
            p.turn(axis, by);
            p.set_scale(1.5);
            assert!(p.bounds().min[2].abs() < 1e-3);
            let low = p.placed().flatten().map(|q| q[2]).fold(f32::MAX, f32::min);
            assert!(low.abs() < 1e-3);
            let b = p.bounds();
            assert!(((b.min[0] + b.max[0]) / 2.0 - 128.0).abs() < 1e-3);
        }
    }

    #[test]
    fn laying_flat_uses_the_largest_outer_face() {
        let mut p = Part::new("Keil".into(), fixed(wedge()));
        p.lay_flat();
        // Die Fläche 20 × 30 liegt unten, der Keil ist dann 10 hoch
        assert!((p.size()[2] - 10.0).abs() < 1e-2, "{:?}", p.size());
    }

    #[test]
    fn a_mirrored_part_stays_solid_and_mirrored() {
        let mut p = Part::new("Keil".into(), fixed(wedge()));
        let volume =
            |p: &Part| -> f32 { p.placed().map(|[a, b, c]| dot(a, cross3(b, c)) / 6.0).sum() };
        let (before, first) = (volume(&p), p.placed().next().unwrap());
        assert!(before > 0.0);
        for axis in 0..3 {
            p.mirror(axis);
            assert!((volume(&p) - before).abs() < before * 1e-3);
            p.lay_flat();
            assert!((volume(&p) - before).abs() < before * 1e-3);
            assert!((p.size()[2] - 10.0).abs() < 1e-2);
        }
        let mut q = Part::new("Keil".into(), fixed(wedge()));
        q.mirror(1);
        q.mirror(1);
        assert_eq!(q.placed().next().unwrap(), first);
    }

    #[test]
    fn a_ray_from_above_hits_the_top() {
        let mut p = Part::new("Keil".into(), fixed(wedge()));
        p.lay_flat();
        let hit = p.hit([0.0, 0.0, 100.0], [0.0, 0.0, -1.0]).unwrap();
        assert!((hit.far - 90.0).abs() < 1.0);
        assert!(p.hit([50.0, 0.0, 100.0], [0.0, 0.0, -1.0]).is_none());
    }
}
