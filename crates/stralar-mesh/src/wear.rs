//! Bemalung auf ein neues Netz übertragen, nach dem Schneiden, Verrechnen und Beschriften.
//!
//! Das neue Netz ist anders eingeteilt, seine Flächen liegen aber genau auf den alten. Jedes
//! neue Dreieck übernimmt, was dort vorher lag.

use crate::paint::{Coat, Field, Mark, far, set};
use crate::part::{Part, cross, cross3, dot};
use crate::{Point, Triangle};
use std::collections::HashMap;
use std::sync::Arc;

/// Eine bemalte Fläche an ihrem Platz auf der Druckplatte.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Coated {
    pub coat: Coat,
    pub mark: Mark,
    pub face: Triangle,
}

/// So weit dürfen alte und neue Fläche auseinanderliegen, in mm.
const NEAR: f32 = 0.01;
/// Kleinster Kosinus zwischen ihren Richtungen.
const SAME: f32 = 0.9995;
/// Feiner wird am Rand der Bemalung nicht geteilt, in mm.
const FINE: f32 = 0.25;
/// Fächer, in denen nach alten Flächen gesucht wird: so viele auf die längste Seite.
const CELLS: f32 = 40.0;

impl Part {
    /// Alle bemalten Stellen. Mit `color` zählt auch der Rest der Oberfläche, mit diesem
    /// Material.
    pub(crate) fn coated(&self, color: Option<u8>) -> Vec<Coated> {
        let place = self.placing();
        let mut out = Vec::new();
        for coat in Coat::ALL {
            let fields = self.paint[coat as usize].0.values().flat_map(|f| f.iter());
            out.extend(fields.filter_map(|f| {
                Some(Coated {
                    coat,
                    mark: f.mark?,
                    face: place(&f.at),
                })
            }));
        }
        let Some(color) = color else { return out };
        let paint = &self.paint[Coat::Color as usize].0;
        for (i, t) in self.mesh.iter().enumerate() {
            let whole = [Field { at: *t, mark: None }];
            let fields = paint.get(&(i as u32)).map_or(&whole[..], |f| f);
            let bare = fields.iter().filter(|f| f.mark.is_none());
            out.extend(bare.map(|f| Coated {
                coat: Coat::Color,
                mark: Mark::Color(color),
                face: place(&f.at),
            }));
        }
        out
    }

    /// Übernimmt die Bemalung, die an derselben Stelle auf anderen Teilen lag.
    pub(crate) fn wear(&mut self, old: &[Coated]) {
        for coat in Coat::ALL {
            let own: Vec<Old> = old
                .iter()
                .filter(|c| c.coat == coat)
                .filter_map(|c| Old::new(c.face, c.mark))
                .collect();
            if own.is_empty() {
                continue;
            }
            let b = self.bounds().size();
            let grid = Grid::new(&own, b[0].max(b[1]).max(b[2]).max(1.0) / CELLS);
            let mesh = Arc::clone(&self.mesh);
            let placed: Vec<Triangle> = self.placed().collect();
            for (i, t) in placed.iter().enumerate() {
                let n = cross(t);
                let long = dot(n, n).sqrt();
                if long <= 0.0 {
                    continue;
                }
                let n = n.map(|v| v / long);
                let near: Vec<&Old> = grid
                    .around(t)
                    .into_iter()
                    .map(|k| &own[k as usize])
                    .filter(|o| dot(o.normal, n) > SAME && o.away(t) < NEAR)
                    .collect();
                if near.is_empty() {
                    continue;
                }
                let mut fields = Vec::new();
                sort(*t, &near, &mut fields);
                if fields.iter().all(|f| f.mark.is_none()) {
                    continue;
                }
                for p in fields.iter_mut().flat_map(|f| &mut f.at) {
                    *p = self.to_mesh(*p);
                }
                if self.is_mirrored() {
                    fields.iter_mut().for_each(|f| f.at.swap(1, 2));
                }
                let paint = Arc::make_mut(&mut self.paint[coat as usize].0);
                set(paint, i, mesh[i], fields);
            }
        }
    }
}

/// Eine alte Fläche.
struct Old {
    face: Triangle,
    mark: Mark,
    normal: Point,
    /// Je Kante die Richtung ins Innere, Länge 1.
    inward: Triangle,
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

impl Old {
    /// `None` für Dreiecke ohne Fläche.
    fn new(face: Triangle, mark: Mark) -> Option<Self> {
        let unit = |v: Point| {
            let long = dot(v, v).sqrt();
            (long > 1e-12).then(|| v.map(|c| c / long))
        };
        let normal = unit(cross(&face))?;
        let side = |k: usize| unit(cross3(normal, sub(face[(k + 1) % 3], face[k])));
        Some(Self {
            face,
            mark,
            normal,
            inward: [side(0)?, side(1)?, side(2)?],
        })
    }

    /// Größter Abstand der Ecken von `t` zur Ebene der Fläche.
    fn away(&self, t: &Triangle) -> f32 {
        let far = |p: &Point| dot(sub(*p, self.face[0]), self.normal).abs();
        t.iter().map(far).fold(0.0, f32::max)
    }

    /// Wie weit `p` innerhalb der Kante `k` liegt, außerhalb negativ.
    fn inside(&self, k: usize, p: Point) -> f32 {
        dot(sub(p, self.face[k]), self.inward[k])
    }

    fn holds(&self, p: Point) -> bool {
        (0..3).all(|k| self.inside(k, p) > -1e-3)
    }

    /// Ob `t` die Fläche sicher nicht berührt.
    fn misses(&self, t: &Triangle) -> bool {
        (0..3).any(|k| t.iter().all(|p| self.inside(k, *p) < 1e-3))
    }
}

/// Teilt `t`, bis jedes Stück zu einer alten Fläche gehört oder klein genug ist.
fn sort(t: Triangle, old: &[&Old], out: &mut Vec<Field>) {
    let near: Vec<&Old> = old.iter().copied().filter(|o| !o.misses(&t)).collect();
    let whole = near.iter().find(|o| t.iter().all(|p| o.holds(*p)));
    if near.is_empty() || whole.is_some() {
        let mark = whole.map(|o| o.mark);
        return out.push(Field { at: t, mark });
    }
    let long = [0, 1, 2].map(|k| far(t[k], t[(k + 1) % 3]));
    let k = (0..3)
        .max_by(|a, b| long[*a].total_cmp(&long[*b]))
        .unwrap_or(0);
    if long[k] <= FINE {
        let middle = std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        let mark = near.iter().find(|o| o.holds(middle)).map(|o| o.mark);
        return out.push(Field { at: t, mark });
    }
    let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
    let m = std::array::from_fn(|i| (a[i] + b[i]) / 2.0);
    let from = out.len();
    sort([a, m, c], &near, out);
    sort([m, b, c], &near, out);
    // Lag überall dasselbe, war das Teilen umsonst
    let first = out[from].mark;
    if out[from..].iter().all(|f| f.mark == first) {
        out.truncate(from);
        out.push(Field { at: t, mark: first });
    }
}

/// Die alten Flächen in Würfeln.
struct Grid {
    size: f32,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl Grid {
    fn new(old: &[Old], size: f32) -> Self {
        let mut grid = Self {
            size,
            cells: HashMap::new(),
        };
        for (i, o) in old.iter().enumerate() {
            for c in grid.touched(&o.face) {
                grid.cells.entry(c).or_default().push(i as u32);
            }
        }
        grid
    }

    /// Die Würfel, durch die ein Dreieck höchstens geht.
    fn touched(&self, t: &Triangle) -> Vec<[i32; 3]> {
        let cell = |v: f32| (v / self.size).floor() as i32;
        let low = [0, 1, 2].map(|k| cell(t[0][k].min(t[1][k]).min(t[2][k]) - NEAR));
        let high = [0, 1, 2].map(|k| cell(t[0][k].max(t[1][k]).max(t[2][k]) + NEAR));
        let n = cross(t);
        let reach = self.size / 2.0 * n.iter().map(|v| v.abs()).sum::<f32>();
        let reach = reach + NEAR * dot(n, n).sqrt();
        let mut out = Vec::new();
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    let middle = [x, y, z].map(|c| (c as f32 + 0.5) * self.size);
                    if dot(sub(middle, t[0]), n).abs() <= reach {
                        out.push([x, y, z]);
                    }
                }
            }
        }
        out
    }

    fn around(&self, t: &Triangle) -> Vec<u32> {
        let cells = self.touched(t);
        let mut out: Vec<u32> = cells
            .iter()
            .filter_map(|c| self.cells.get(c))
            .flatten()
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::join::Join;
    use crate::paint::{Brush, Coat, Mark, tests::plate};
    use crate::part::{Part, cross, dot};
    use crate::{Spot, Triangle};

    fn area(faces: impl Iterator<Item = Triangle>) -> f32 {
        faces.map(|t| dot(cross(&t), cross(&t)).sqrt() / 2.0).sum()
    }

    fn colored(p: &Part, c: Option<u8>) -> f32 {
        area(p.colored().filter(|f| f.0 == c).map(|f| f.1))
    }

    /// Eine Platte mit einem Farbfleck um die Mitte ihrer Oberseite.
    fn spotted(mirrored: bool) -> Part {
        let mut p = plate();
        if mirrored {
            p.mirror(0);
        }
        let brush = Brush {
            radius: 10.0,
            mark: Some(Mark::Color(1)),
        };
        assert!(p.dab(Coat::Color, [0.0, 0.0, 2.0], [0.0, 0.0, -1.0], brush));
        p
    }

    #[test]
    fn cutting_keeps_the_paint_on_both_halves() {
        for mirrored in [false, true] {
            let p = spotted(mirrored);
            let all = colored(&p, Some(1));
            // Schräg zur Einteilung, etwas neben der Mitte
            let [a, b] = p.split(0, 3.0, &[]).unwrap();
            let (left, right) = (colored(&a, Some(1)), colored(&b, Some(1)));
            assert!(
                (left + right - all).abs() < all * 0.02,
                "{left} {right} {all}"
            );
            assert!(left > right * 1.3);
            // Waagerecht: Das obere Stück steht danach wieder auf der Platte
            let [low, high] = p.split(2, 1.0, &[]).unwrap();
            assert_eq!(colored(&low, Some(1)), 0.0);
            assert!((colored(&high, Some(1)) - all).abs() < all * 0.02);
        }
    }

    #[test]
    fn joined_parts_bring_their_materials_along() {
        let p = spotted(false);
        let mut pin = plate();
        pin.set_scale(0.1);
        pin.lift = 2.0 - 0.1;
        pin.at = [30.0, 0.0];
        pin.color = Some(2);
        let both = p.join(&pin, Join::Both, 0).unwrap();
        assert_eq!(both.colors(), [None, Some(1), Some(2)]);
        // Oben 10 × 10, dazu der Rand bis zur Platte
        assert!((colored(&both, Some(2)) - 104.0).abs() < 0.5);
        assert!((colored(&both, Some(1)) - colored(&p, Some(1))).abs() < 5.0);
        // Andersherum hat das Ergebnis das Material des ersten, der Rest wird bemalt
        let other = pin.join(&p, Join::Both, 0).unwrap();
        assert_eq!(other.color, Some(2));
        assert_eq!(other.colors(), [Some(0), Some(1), Some(2)]);
        assert!((colored(&other, Some(2)) - 104.0).abs() < 0.5);
    }

    #[test]
    fn writing_has_its_own_material_raised_and_sunk() {
        let ring = vec![vec![
            [-20.0, 20.0],
            [-40.0, 20.0],
            [-40.0, 10.0],
            [-20.0, 10.0],
        ]];
        let spot = Spot {
            at: [0.0, 0.0, 2.0],
            out: [0.0, 0.0, 1.0],
            angle: 0.0,
        };
        for sunk in [false, true] {
            let p = spotted(false);
            let new = p.stamped(&ring, spot, 0.5, sunk, Some(3)).unwrap();
            // Fläche und Ränder der Schrift, sonst nichts
            let letter = colored(&new, Some(3));
            assert!((letter - 230.0).abs() < 1.0, "{sunk}: {letter}");
            assert!((colored(&new, Some(1)) - colored(&p, Some(1))).abs() < 5.0);
        }
    }
}
