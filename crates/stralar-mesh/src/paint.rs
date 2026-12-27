//! Aufgemalte Stellen: wo Stützen oder die Naht hin sollen und wo nicht, und Materialien.
//!
//! Das Netz bleibt, wie es ist. Nur berührte Dreiecke werden in kleinere Felder geteilt, damit
//! der Rand der Bemalung dem Pinsel folgt.

use crate::part::{Part, apply, cross, cross3, dot};
use crate::{Point, Triangle};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Wofür eine Bemalung gilt. Alle liegen unabhängig voneinander auf dem Teil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coat {
    Support,
    Seam,
    Color,
}

impl Coat {
    pub const ALL: [Coat; 3] = [Coat::Support, Coat::Seam, Coat::Color];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Here,
    Never,
    /// Nummer des Materials, nur bei [`Coat::Color`].
    Color(u8),
}

/// Der Pinsel: eine Kugel auf der Oberfläche.
#[derive(Debug, Clone, Copy)]
pub struct Brush {
    pub radius: f32,
    /// `None` wischt weg.
    pub mark: Option<Mark>,
}

/// Ein Stück eines Dreiecks, in den Maßen des Netzes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Field {
    pub at: Triangle,
    pub mark: Option<Mark>,
}

/// Bemalte Dreiecke und ihre Felder. Was fehlt, ist nicht bemalt.
#[derive(Debug, Clone, Default)]
pub(crate) struct Paint(pub Arc<BTreeMap<u32, Arc<[Field]>>>);

/// Unterseiten sind Flächen, die mindestens so weit nach unten zeigen.
const DOWN: f32 = -0.02;
/// Knicke bis zu diesem Winkel gehören noch zur selben Fläche: Rundungen bestehen daraus.
const SMOOTH: f32 = 20.0;

impl Part {
    /// Ob auf einer Fläche dieser Richtung gemalt werden kann. Stützen tragen nur Unterseiten.
    fn takes(coat: Coat, normal: Point) -> bool {
        coat != Coat::Support || normal[2] < DOWN
    }

    /// Ob an der getroffenen Stelle gemalt werden kann.
    pub fn can_paint(&self, coat: Coat, index: usize) -> bool {
        Self::takes(coat, self.normal(index))
    }

    /// Malt rund um einen Punkt der Druckplatte, aus der Richtung `look` gesehen. Die
    /// Rückseite einer dünnen Wand bleibt frei. `true`, wenn sich etwas geändert hat.
    pub fn dab(&mut self, coat: Coat, at: Point, look: Point, brush: Brush) -> bool {
        let center = self.to_mesh(at);
        let radius = brush.radius / self.scale;
        // Feiner als der Pinsel, damit sein Rand rund aussieht
        let finest = (brush.radius * 0.1).clamp(0.2, 1.5) / self.scale;
        let mesh = Arc::clone(&self.mesh);
        let mut changed = false;
        for (i, t) in mesh.iter().enumerate() {
            let near = (0..3).all(|k| {
                let (low, high) = (
                    t[0][k].min(t[1][k]).min(t[2][k]),
                    t[0][k].max(t[1][k]).max(t[2][k]),
                );
                low - radius <= center[k] && center[k] <= high + radius
            });
            if !near || distance(center, t) > radius {
                continue;
            }
            let normal = self.normal(i);
            if dot(normal, look) >= 0.0 || !Self::takes(coat, normal) {
                continue;
            }
            let paint = Arc::make_mut(&mut self.paint[coat as usize].0);
            let whole = [Field { at: *t, mark: None }];
            let before = paint.get(&(i as u32)).map_or(&whole[..], |f| f);
            if before.iter().all(|f| f.mark == brush.mark) {
                continue;
            }
            let mut fields = Vec::with_capacity(before.len() + 16);
            let mut touched = false;
            for f in before {
                touched |= spread(*f, center, radius, finest, brush.mark, &mut fields);
            }
            if touched {
                changed = true;
                set(paint, i, *t, fields);
            }
        }
        changed
    }

    /// Bemalt die ganze zusammenhängende glatte Fläche um das Dreieck `index`.
    pub fn flood(&mut self, coat: Coat, index: usize, mark: Option<Mark>) {
        let mesh = Arc::clone(&self.mesh);
        let key = |p: Point| p.map(|v| (v + 0.0).to_bits());
        let mut edges: HashMap<_, Vec<u32>> = HashMap::with_capacity(mesh.len() * 3);
        for (i, t) in mesh.iter().enumerate() {
            for k in 0..3 {
                let edge = (key(t[k]), key(t[(k + 1) % 3]));
                edges.entry(edge).or_default().push(i as u32);
            }
        }
        let least = SMOOTH.to_radians().cos();
        let mut seen = vec![false; mesh.len()];
        let mut next = vec![index];
        seen[index] = true;
        while let Some(i) = next.pop() {
            let normal = self.normal(i);
            if Self::takes(coat, normal) {
                let whole = Field { at: mesh[i], mark };
                set(
                    Arc::make_mut(&mut self.paint[coat as usize].0),
                    i,
                    mesh[i],
                    vec![whole],
                );
            }
            let t = &mesh[i];
            for k in 0..3 {
                let across = edges.get(&(key(t[(k + 1) % 3]), key(t[k])));
                for n in across.into_iter().flatten().map(|n| *n as usize) {
                    if !seen[n] && dot(normal, self.normal(n)) >= least {
                        seen[n] = true;
                        next.push(n);
                    }
                }
            }
        }
    }

    /// Die so bemalten Felder an ihrem Platz auf der Druckplatte.
    pub fn painted(&self, coat: Coat, mark: Mark) -> impl Iterator<Item = Triangle> + '_ {
        let place = self.placing();
        let fields = self.paint[coat as usize].0.values().flat_map(|f| f.iter());
        fields
            .filter(move |f| f.mark == Some(mark))
            .map(move |f| place(&f.at))
    }

    /// Die ganze Oberfläche nach Material, an ihrem Platz auf der Druckplatte. Was weder
    /// bemalt ist noch zu einem Teil mit eigenem Material gehört, bekommt `None`.
    pub fn colored(&self) -> impl Iterator<Item = (Option<u8>, Triangle)> + '_ {
        let place = self.placing();
        let paint = &self.paint[Coat::Color as usize].0;
        self.mesh.iter().enumerate().flat_map(move |(i, t)| {
            let own = match paint.get(&(i as u32)) {
                Some(f) => f.to_vec(),
                None => vec![Field { at: *t, mark: None }],
            };
            let place = &place;
            let pieces = own.into_iter().map(move |f| match f.mark {
                Some(Mark::Color(c)) => (Some(c), place(&f.at)),
                _ => (self.color, place(&f.at)),
            });
            pieces.collect::<Vec<_>>()
        })
    }

    /// Welche Materialien an der Oberfläche vorkommen, `None` wie bei [`Self::colored`].
    pub fn colors(&self) -> Vec<Option<u8>> {
        let paint = &self.paint[Coat::Color as usize].0;
        let mut out = Vec::new();
        if paint.len() < self.mesh.len() {
            out.push(self.color);
        }
        for f in paint.values().flat_map(|f| f.iter()) {
            let c = match f.mark {
                Some(Mark::Color(c)) => Some(c),
                _ => self.color,
            };
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out.sort_unstable();
        out
    }

    pub fn is_painted(&self, coat: Coat) -> bool {
        !self.paint[coat as usize].0.is_empty()
    }

    pub fn wipe(&mut self, coat: Coat) {
        self.paint[coat as usize] = Paint::default();
    }

    /// Richtung, in die ein Dreieck auf der Platte zeigt.
    fn normal(&self, index: usize) -> Point {
        let n = apply(&self.turn, cross(&self.mesh[index]));
        let long = dot(n, n).sqrt().max(1e-20);
        n.map(|v| v / long)
    }
}

/// Merkt sich die Felder eines Dreiecks, wo möglich als eines.
pub(crate) fn set(
    paint: &mut BTreeMap<u32, Arc<[Field]>>,
    i: usize,
    whole: Triangle,
    fields: Vec<Field>,
) {
    let first = fields[0].mark;
    let key = i as u32;
    if fields.iter().any(|f| f.mark != first) {
        paint.insert(key, fields.into());
    } else if first.is_some() {
        paint.insert(
            key,
            [Field {
                at: whole,
                mark: first,
            }]
            .into(),
        );
    } else {
        paint.remove(&key);
    }
}

/// Teilt ein Feld, bis die Stücke ganz im Pinsel liegen, ganz draußen oder klein genug sind.
/// `true`, wenn der Pinsel etwas daran geändert hat.
fn spread(
    f: Field,
    center: Point,
    radius: f32,
    finest: f32,
    mark: Option<Mark>,
    out: &mut Vec<Field>,
) -> bool {
    if f.mark == mark || distance(center, &f.at) > radius {
        out.push(f);
        return false;
    }
    let long = [0, 1, 2].map(|k| far(f.at[k], f.at[(k + 1) % 3]));
    let k = (0..3)
        .max_by(|a, b| long[*a].total_cmp(&long[*b]))
        .unwrap_or(0);
    let inside = f.at.iter().all(|p| far(*p, center) <= radius);
    if inside || long[k] <= finest {
        let middle = std::array::from_fn(|i| (f.at[0][i] + f.at[1][i] + f.at[2][i]) / 3.0);
        let hit = inside || far(middle, center) <= radius;
        out.push(Field {
            at: f.at,
            mark: if hit { mark } else { f.mark },
        });
        return hit;
    }
    // Immer die längste Seite halbieren: So werden auch lange Splitter zu brauchbaren Stücken
    let (a, b, c) = (f.at[k], f.at[(k + 1) % 3], f.at[(k + 2) % 3]);
    let m = std::array::from_fn(|i| (a[i] + b[i]) / 2.0);
    let from = out.len();
    let mut any = false;
    for at in [[a, m, c], [m, b, c]] {
        any |= spread(
            Field { at, mark: f.mark },
            center,
            radius,
            finest,
            mark,
            out,
        );
    }
    if !any {
        // Der Pinsel streift nur: nichts unnötig zerteilen
        out.truncate(from);
        out.push(f);
    }
    any
}

pub(crate) fn far(a: Point, b: Point) -> f32 {
    let d: Point = std::array::from_fn(|i| a[i] - b[i]);
    dot(d, d).sqrt()
}

/// Abstand eines Punkts von einem Dreieck.
fn distance(p: Point, t: &Triangle) -> f32 {
    let sub = |a: Point, b: Point| -> Point { std::array::from_fn(|i| a[i] - b[i]) };
    let n = cross(t);
    let above = (0..3).all(|k| dot(cross3(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n) >= 0.0);
    let long = dot(n, n).sqrt();
    if above && long > 0.0 {
        return (dot(sub(p, t[0]), n) / long).abs();
    }
    (0..3)
        .map(|k| {
            let (a, d) = (t[k], sub(t[(k + 1) % 3], t[k]));
            let s = (dot(sub(p, a), d) / dot(d, d).max(1e-20)).clamp(0.0, 1.0);
            far(p, std::array::from_fn(|i| a[i] + d[i] * s))
        })
        .fold(f32::MAX, f32::min)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Eine Platte 100 × 100 × 2 aus nur zwölf Dreiecken.
    pub fn plate() -> Part {
        let p = |i: usize| -> Point {
            std::array::from_fn(|k| {
                if i >> k & 1 == 1 {
                    [100.0, 100.0, 2.0][k]
                } else {
                    0.0
                }
            })
        };
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let mesh = quads.iter().flat_map(|q| {
            let q = q.map(p);
            [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
        });
        Part::new("Platte".into(), mesh.collect())
    }

    fn area(p: &Part, coat: Coat, mark: Mark) -> f32 {
        let one = |t: Triangle| dot(cross(&t), cross(&t)).sqrt() / 2.0;
        p.painted(coat, mark).map(one).sum()
    }

    const TOP: Point = [0.0, 0.0, 2.0];
    const DOWNWARD: Point = [0.0, 0.0, -1.0];

    #[test]
    fn a_brush_paints_a_round_spot_on_one_side_only() {
        for scale in [1.0, 3.0] {
            let mut p = plate();
            p.set_scale(scale);
            let at = [5.0, 7.0, 2.0 * scale];
            let brush = Brush {
                radius: 6.0,
                mark: Some(Mark::Here),
            };
            assert!(p.dab(Coat::Seam, at, DOWNWARD, brush));
            let want = std::f32::consts::PI * 36.0;
            let got = area(&p, Coat::Seam, Mark::Here);
            assert!((got - want).abs() < want * 0.05, "{got}");
            assert!(
                p.painted(Coat::Seam, Mark::Here)
                    .flatten()
                    .all(|q| (q[2] - 2.0 * scale).abs() < 1e-3)
            );
            assert!(
                !p.dab(Coat::Seam, at, DOWNWARD, brush),
                "nothing left to do"
            );
            assert!(!p.is_painted(Coat::Support));
        }
    }

    #[test]
    fn wiping_leaves_nothing_behind() {
        let mut p = plate();
        let dab =
            |p: &mut Part, radius, mark| p.dab(Coat::Seam, TOP, DOWNWARD, Brush { radius, mark });
        dab(&mut p, 5.0, Some(Mark::Here));
        dab(&mut p, 2.0, Some(Mark::Never));
        assert!(area(&p, Coat::Seam, Mark::Never) > 10.0);
        dab(&mut p, 90.0, None);
        assert!(!p.is_painted(Coat::Seam));
    }

    #[test]
    fn a_whole_face_is_painted_up_to_its_edges() {
        let mut p = plate();
        p.flood(Coat::Seam, 2, Some(Mark::Here));
        assert!((area(&p, Coat::Seam, Mark::Here) - 10_000.0).abs() < 1.0);
        // Oben kann keine Stütze hin, nach dem Umdrehen schon
        p.flood(Coat::Support, 2, Some(Mark::Here));
        assert!(!p.can_paint(Coat::Support, 2) && !p.is_painted(Coat::Support));
        p.turn(0, 180.0);
        p.flood(Coat::Support, 2, Some(Mark::Here));
        assert!(p.can_paint(Coat::Support, 2) && p.is_painted(Coat::Support));
        p.mirror(2);
        assert!(
            !p.can_paint(Coat::Support, 2),
            "the painted side is on top now"
        );
    }

    #[test]
    fn colours_cover_the_whole_surface_once() {
        let mut p = plate();
        assert_eq!(p.colors(), [None]);
        let brush = Brush {
            radius: 6.0,
            mark: Some(Mark::Color(2)),
        };
        assert!(p.dab(Coat::Color, TOP, DOWNWARD, brush));
        assert_eq!(p.colors(), [None, Some(2)]);
        let area = |p: &Part, c| -> f32 {
            let own = p.colored().filter(|f| f.0 == c);
            own.map(|f| dot(cross(&f.1), cross(&f.1)).sqrt() / 2.0)
                .sum()
        };
        let spot = std::f32::consts::PI * 36.0;
        assert!((area(&p, Some(2)) - spot).abs() < 6.0);
        assert!((area(&p, None) + area(&p, Some(2)) - 20_800.0).abs() < 1.0);
        p.color = Some(1);
        assert_eq!(p.colors(), [Some(1), Some(2)]);
        for i in 0..12 {
            p.flood(Coat::Color, i, Some(Mark::Color(2)));
        }
        assert_eq!(p.colors(), [Some(2)], "nothing of the part itself is left");
    }

    #[test]
    fn paint_moves_with_the_part() {
        let mut p = plate();
        p.dab(
            Coat::Seam,
            [20.0, 0.0, 2.0],
            DOWNWARD,
            Brush {
                radius: 3.0,
                mark: Some(Mark::Here),
            },
        );
        p.at = [50.0, 0.0];
        p.turn(2, 90.0);
        let middle = |k: usize| {
            let all: Vec<f32> = p
                .painted(Coat::Seam, Mark::Here)
                .flatten()
                .map(|q| q[k])
                .collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        assert!((middle(0) - 50.0).abs() < 0.5 && (middle(1) - 20.0).abs() < 0.5);
    }
}
