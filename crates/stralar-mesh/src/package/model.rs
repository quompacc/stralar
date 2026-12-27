//! Die Modelldatei einer 3MF: Netze, Zusammensetzungen und was auf der Platte liegt.

use super::xml::{Tag, tags};
use crate::stl::{LoadError, MOST};
use crate::{Point, Triangle};
use std::collections::HashMap;

/// Drehung, Größe und Ort, wie 3MF sie schreibt: vier Zeilen zu drei Zahlen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move([[f64; 3]; 4]);

impl Move {
    const NONE: Move = Move([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]]);

    fn read(tag: &Tag) -> Result<Move, LoadError> {
        let Some(text) = tag.get("transform") else {
            return Ok(Move::NONE);
        };
        let mut n = text.split_whitespace().map(str::parse::<f64>);
        let mut out = [[0.0; 3]; 4];
        for v in out.iter_mut().flatten() {
            *v = n.next().and_then(Result::ok).ok_or(LoadError::Broken)?;
        }
        Ok(Move(out))
    }

    /// Erst diese Bewegung, dann `next`.
    pub fn then(&self, next: &Move) -> Move {
        let m = &next.0;
        Move(std::array::from_fn(|i| {
            std::array::from_fn(|k| {
                let sum: f64 = (0..3).map(|j| self.0[i][j] * m[j][k]).sum();
                sum + if i == 3 { m[3][k] } else { 0.0 }
            })
        }))
    }

    fn point(&self, p: Point) -> Point {
        let m = &self.0;
        std::array::from_fn(|k| {
            let sum: f64 = (0..3).map(|j| f64::from(p[j]) * m[j][k]).sum();
            (sum + m[3][k]) as f32
        })
    }

    /// Ein Dreieck an seinem Platz. Gespiegelt zeigte es sonst nach innen.
    pub fn face(&self, t: &Triangle) -> Triangle {
        let m = &self.0;
        let turn = |a: usize, b: usize| m[1][a] * m[2][b] - m[1][b] * m[2][a];
        let flips = m[0][0] * turn(1, 2) + m[0][1] * turn(2, 0) + m[0][2] * turn(0, 1) < 0.0;
        let [a, b, c] = t.map(|p| self.point(p));
        if flips { [a, c, b] } else { [a, b, c] }
    }
}

/// Ein Verweis auf ein Objekt, auch in einer anderen Datei des Archivs.
#[derive(Debug, Clone)]
pub struct Link {
    pub file: Option<String>,
    pub object: u32,
    pub place: Move,
}

#[derive(Debug, Default)]
pub struct Object {
    pub name: Option<String>,
    pub triangles: Vec<Triangle>,
    pub children: Vec<Link>,
}

#[derive(Debug, Default)]
pub struct Model {
    pub objects: HashMap<u32, Object>,
    pub items: Vec<Link>,
    /// Ein anderer Slicer hat hier Stützen, Naht oder Farben aufgemalt.
    pub painted: bool,
}

impl Model {
    /// Die anderen Dateien, auf die verwiesen wird.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        let children = self.objects.values().flat_map(|o| &o.children);
        children
            .chain(&self.items)
            .filter_map(|l| l.file.as_deref())
    }
}

/// So heißt Bemalung bei Bambu Studio, OrcaSlicer und PrusaSlicer.
const PAINT: [&str; 6] = [
    "paint_supports",
    "paint_seam",
    "paint_color",
    "custom_supports",
    "custom_seam",
    "mmu_segmentation",
];

/// Millimeter je Einheit der Datei.
fn unit(name: &str) -> Option<f32> {
    Some(match name {
        "micron" => 0.001,
        "millimeter" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        _ => return None,
    })
}

fn link(tag: &Tag) -> Result<Link, LoadError> {
    let id = tag.get("objectid").and_then(|v| v.trim().parse().ok());
    Ok(Link {
        file: tag.get("path").map(|p| p.into_owned()),
        object: id.ok_or(LoadError::Broken)?,
        place: Move::read(tag)?,
    })
}

pub fn read_model(text: &str) -> Result<Model, LoadError> {
    let mut out = Model::default();
    let mut scale = 1.0;
    let mut open: Option<(u32, Object)> = None;
    let mut points: Vec<Point> = Vec::new();
    for tag in tags(text) {
        if tag.closes {
            if tag.name == "object"
                && let Some((id, o)) = open.take()
            {
                out.objects.insert(id, o);
                points.clear();
            }
            continue;
        }
        match (tag.name, &mut open) {
            ("vertex", Some(_)) => {
                let p: Point = tag.three(["x", "y", "z"]).ok_or(LoadError::Broken)?;
                points.push(p.map(|v| v * scale));
                if points.len() > MOST {
                    return Err(LoadError::TooLarge);
                }
            }
            ("triangle", Some((_, o))) => {
                let k: [usize; 3] = tag.three(["v1", "v2", "v3"]).ok_or(LoadError::Broken)?;
                let [a, b, c] = k.map(|k| points.get(k).copied());
                let whole = a.zip(b).zip(c).ok_or(LoadError::Broken)?;
                let ((a, b), c) = whole;
                o.triangles.push([a, b, c]);
                if o.triangles.len() > MOST {
                    return Err(LoadError::TooLarge);
                }
                out.painted = out.painted || PAINT.iter().any(|p| tag.has(p));
            }
            ("component", Some((_, o))) => {
                let mut l = link(&tag)?;
                l.place = l.place.scaled(scale);
                o.children.push(l);
            }
            ("object", None) => {
                let id = tag.get("id").and_then(|v| v.trim().parse().ok());
                let name = tag.get("name").map(|n| n.trim().to_owned());
                let object = Object {
                    name: name.filter(|n| !n.is_empty()),
                    ..Object::default()
                };
                let id = id.ok_or(LoadError::Broken)?;
                if tag.empty {
                    out.objects.insert(id, object);
                } else {
                    open = Some((id, object));
                }
            }
            ("item", None) => {
                let mut l = link(&tag)?;
                l.place = l.place.scaled(scale);
                out.items.push(l);
            }
            ("model", None) => {
                if let Some(u) = tag.get("unit") {
                    scale = unit(&u).ok_or(LoadError::Broken)?;
                }
            }
            _ => {}
        }
    }
    // Ein offenes Objekt heißt: Der Text hört mittendrin auf
    if open.is_some() {
        return Err(LoadError::Broken);
    }
    Ok(out)
}

impl Move {
    /// Der Ort steht in der Einheit der Datei, die Drehung hat keine.
    fn scaled(mut self, by: f32) -> Move {
        self.0[3] = self.0[3].map(|v| v * f64::from(by));
        self
    }
}
