//! Stützen: Was in der Luft hinge, bekommt Halt von unten.
//!
//! 1. `need`: wo etwas überhängt
//! 2. `room`: wo Stützen stehen dürfen, ohne das Teil zu berühren
//! 3. `tree` oder `column`: der Weg nach unten
//! 4. `paths`: Bahnen daraus

mod column;
mod need;
mod paths;
mod room;
mod tree;

use crate::Watch;
use crate::marks::Marks;
use crate::region::Region;
use crate::walls::Wall;
use crate::{Cut, Line};
use room::Room;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Säulen gerade nach unten.
    Column,
    /// Äste, die sich zu Stämmen vereinen.
    Tree,
}

/// Vorgaben für Stützen. Längen in Millimetern, Winkel in Grad.
#[derive(Debug, Clone, PartialEq)]
pub struct Support {
    pub kind: Kind,
    /// Alles stützen, was überhängt. Sonst nur, wo es aufgemalt ist.
    pub everywhere: bool,
    /// Flächen, die weiter als das von der Senkrechten abweichen, brauchen Halt.
    pub from_angle: f64,
    /// Nur Stützen, die auf dem Druckbett stehen.
    pub plate_only: bool,
    /// Was sich von Rand zu Rand überbrücken lässt, bleibt frei.
    pub skip_bridges: bool,
    /// Längste solche Brücke, 0 ohne Grenze.
    pub longest_bridge: f64,
    /// Seitlicher Abstand zum Teil.
    pub side_gap: f64,
    /// Luft über und unter der Stütze. Gerundet auf ganze Schichten, mindestens eine. Mit 0
    /// liegt sie an, das geht nur mit einem Material, das nicht haftet.
    pub gap: f64,
    /// Um so viel breiter als der Überhang.
    pub grow: f64,
    /// Füllung der Säulen, 0 bis 1.
    pub density: f64,
    /// Dichte Schichten unter dem Teil.
    pub roof: usize,
    /// Dichte Schichten, wo eine Stütze auf dem Teil steht.
    pub floor: usize,
    /// Abstand der Linien in den dichten Schichten, 0 für geschlossen.
    pub roof_spacing: f64,
    /// Größte Neigung der Äste.
    pub branch_angle: f64,
    /// Dicke eines Astes kurz unter dem Teil.
    pub branch: f64,
    /// Wände der Äste, 0 nach Dicke.
    pub walls: usize,
}

impl Default for Support {
    fn default() -> Self {
        Self {
            kind: Kind::Tree,
            everywhere: true,
            from_angle: 50.0,
            plate_only: false,
            skip_bridges: false,
            longest_bridge: 0.0,
            side_gap: 0.5,
            gap: 0.2,
            grow: 0.0,
            density: 0.15,
            roof: 3,
            floor: 2,
            roof_spacing: 0.0,
            branch_angle: 40.0,
            branch: 2.0,
            walls: 1,
        }
    }
}

/// Stützen in einer Schicht.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SupportLayer {
    /// Alles zusammen, mit `dense`.
    pub area: Region,
    /// Trennschicht zum Teil.
    pub dense: Region,
    /// Wie viele Schichten die Trennschicht vom Teil entfernt ist, 0 berührt es fast.
    pub level: Option<usize>,
    pub walls: Vec<Wall>,
    pub lines: Vec<Line>,
    pub dense_walls: Vec<Wall>,
    pub dense_lines: Vec<Line>,
}

/// Flächen einer Schicht, bevor Bahnen daraus werden.
#[derive(Debug, Clone, Default)]
struct Shape {
    base: Region,
    dense: Region,
    level: Option<usize>,
    /// Voll zu druckende Standfläche.
    foot: Region,
    /// Wo sich Äste unter der Trennschicht weiten, gehört zu `base`, und wie viele Schichten es
    /// von dort zum Teil sind.
    crown: Region,
    below: usize,
}

impl Shape {
    fn add_dense(&mut self, r: &Region, level: usize) {
        self.dense = self.dense.plus(r);
        self.level = Some(self.level.map_or(level, |l| l.min(level)));
    }
}

/// `outlines` sind die Umrisse zu `cuts`, `marks` ist die Bemalung oder leer, `width` ist die Bahnbreite und `first_width`
/// die der ersten Schicht. `None`, wenn `watch` abbricht.
pub fn support(
    outlines: &[Region],
    cuts: &[Cut],
    s: &Support,
    marks: &[Marks],
    [width, first_width]: [f64; 2],
    watch: Watch,
) -> Option<Vec<SupportLayer>> {
    let contacts = need::contacts(outlines, cuts, s, marks, width, watch.part(0.0, 0.1))?;
    if contacts.iter().all(Region::is_empty) {
        return Some(vec![SupportLayer::default(); cuts.len()]);
    }
    let room = Room::new(outlines, cuts, s, watch.part(0.1, 0.2))?;
    let shapes = match s.kind {
        Kind::Tree => {
            let ground = Ground {
                outlines,
                under: grounds(s, cuts),
            };
            let watch = watch.part(0.2, 0.9);
            tree::shapes(&contacts, room, &ground, cuts, s, width, watch)?
        }
        Kind::Column => column::shapes(&contacts, &room, s, width, watch.part(0.2, 0.9))?,
    };
    let shapes = standing(shapes, outlines, s, cuts);
    crate::parallel(cuts.len(), watch.part(0.9, 1.0), |i| {
        let width = if i == 0 { first_width } else { width };
        paths::layer(&shapes[i], s, width)
    })
}

/// Die oberste Schicht der Stütze unter Schicht `t` des Teils. Dazwischen liegt so viel
/// Luft wie verlangt, gerundet auf ganze Schichten.
fn under(s: &Support, cuts: &[Cut], t: usize) -> Option<usize> {
    let mut k = t.checked_sub(1)?;
    if s.gap <= 0.0 {
        return Some(k);
    }
    let mut air = 0.0;
    loop {
        let more = air + cuts[k].height;
        if air > 0.0 && (more - s.gap).abs() > (air - s.gap).abs() + 1e-6 {
            return Some(k);
        }
        air = more;
        k = k.checked_sub(1)?;
    }
}

/// Die unterste Schicht der Stütze über Schicht `b` des Teils.
fn over(s: &Support, cuts: &[Cut], b: usize) -> usize {
    let mut k = b + 1;
    let mut air = 0.0;
    while s.gap > 0.0 && k < cuts.len() {
        let more = air + cuts[k].height;
        if air > 0.0 && (more - s.gap).abs() > (air - s.gap).abs() + 1e-6 {
            break;
        }
        air = more;
        k += 1;
    }
    k
}

/// Je Schicht das höchste Stück Teil, auf dem eine Stütze dort beginnen kann.
fn grounds(s: &Support, cuts: &[Cut]) -> Vec<Option<usize>> {
    let mut foot = vec![None; cuts.len() + 1];
    for b in 0..cuts.len() {
        foot[over(s, cuts, b).min(cuts.len())] = Some(b);
    }
    foot
}

/// Das Teil als Boden für Stützen.
struct Ground<'a> {
    outlines: &'a [Region],
    under: Vec<Option<usize>>,
}

impl Ground<'_> {
    /// Worauf eine Stütze steht, die in Schicht `i` beginnt.
    fn at(&self, i: usize) -> Option<&Region> {
        self.under[i].map(|b| &self.outlines[b])
    }
}

/// So weit darf eine Säule je Schicht überstehen, in Millimetern.
const LEAN: f64 = 0.02;

/// Lässt weg, was selbst in der Luft hinge: Jedes Stück braucht etwas unter sich.
fn standing(mut shapes: Vec<Shape>, outlines: &[Region], s: &Support, cuts: &[Cut]) -> Vec<Shape> {
    let foot = grounds(s, cuts);
    let slope = s.branch_angle.clamp(1.0, 80.0).to_radians().tan();
    let mut below = Region::default();
    for (i, shape) in shapes.iter_mut().enumerate() {
        if i > 0 {
            let mut ground = vec![&below];
            if let Some(k) = foot[i].filter(|_| !s.plate_only) {
                ground.push(&outlines[k]);
            }
            if s.kind == Kind::Tree {
                // Weiter als ein Ast sich neigt, trägt die Schicht darunter nicht. Der Spalt
                // zwischen Stütze und Teil zählt mit, sonst bliebe er darüber offen.
                // Wo das Teil weitergeht, ist es Wand und kein Boden.
                let top = foot[i].filter(|_| !s.plate_only);
                let top = top.map(|k| outlines[k].minus(&outlines[i]));
                let held = Region::all([&below].into_iter().chain(&top));
                let held = held.without_slits(2.0 * s.side_gap);
                shape.base = shape
                    .base
                    .within(&held.grown(cuts[i].height * slope + LEAN));
            }
            let all = shape.base.plus(&shape.dense);
            below = if s.plate_only && s.kind == Kind::Column {
                // Ein Zipfel, der durch ein Loch zum Bett reicht, trägt nicht die ganze Fläche
                all.within(&below.grown(LEAN))
            } else {
                all.touching(&ground, 0.05)
            };
            shape.base = shape.base.within(&below);
            shape.dense = shape.dense.within(&below);
        } else {
            below = shape.base.plus(&shape.dense);
        }
    }
    shapes
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
