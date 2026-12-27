//! Der Platz um das Teil: Wo darf eine Stütze sein, und von wo kommt sie zum Druckbett?

use super::{Support, gap_layers};
use crate::cut::Cut;
use crate::region::{Region, Spot};
use crate::thin::far;

/// Dicken, für die der Platz berechnet wird, als Radius. Dazwischen gilt die
/// nächstgrößere. Für jede eigens zu rechnen, wäre zu langsam.
const SIZES: [f64; 11] = [0.3, 0.6, 1.0, 1.5, 2.0, 2.7, 3.5, 4.5, 6.0, 8.0, 10.0];
/// Genauigkeit dieser Flächen.
const DETAIL: f64 = 0.03;

/// Verbotene Orte für die Mitte eines Astes einer bestimmten Dicke, je Schicht.
struct Field {
    /// Hier berührt er das Teil.
    hit: Vec<Region>,
    /// Hier kommt er nicht mehr am Teil vorbei nach unten.
    trapped: Vec<Region>,
}

pub struct Room {
    /// Je Schicht, wo keine Stütze sein darf.
    pub closed: Vec<Region>,
    fields: [Option<Field>; SIZES.len()],
    /// Größter Schritt zur Seite je Schicht.
    pub steps: Vec<f64>,
}

impl Room {
    pub fn new(
        outlines: &[Region],
        cuts: &[Cut],
        s: &Support,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Self> {
        let gap = gap_layers(s, cuts);
        let closed = crate::parallel(cuts.len(), stop, |i| {
            // Seitlich der Abstand, darüber und darunter die Luft
            let side = outlines[i].grown(s.side_gap);
            let near = i.saturating_sub(gap)..(i + gap + 1).min(cuts.len());
            Region::all(outlines[near].iter().chain([&side]))
        })?;
        let slope = s.branch_angle.clamp(1.0, 80.0).to_radians().tan();
        Some(Self {
            closed,
            fields: Default::default(),
            steps: cuts.iter().map(|c| c.height * slope).collect(),
        })
    }

    fn field(&mut self, radius: f64, stop: &(dyn Fn() -> bool + Sync)) -> Option<&Field> {
        let k = SIZES
            .iter()
            .position(|s| *s >= radius - 1e-9)
            .unwrap_or(SIZES.len() - 1);
        if self.fields[k].is_none() {
            let hit = crate::parallel(self.closed.len(), stop, |i| {
                self.closed[i].grown(SIZES[k]).simple(DETAIL)
            })?;
            let mut trapped: Vec<Region> = Vec::with_capacity(hit.len());
            for (i, h) in hit.iter().enumerate() {
                if stop() {
                    return None;
                }
                trapped.push(match trapped.last() {
                    Some(t) => h.plus(&t.grown(-self.steps[i])).simple(DETAIL),
                    None => h.clone(),
                });
            }
            self.fields[k] = Some(Field { hit, trapped });
        }
        self.fields[k].as_ref()
    }

    /// Ob ein Ast hier Platz hat und, mit `plate`, auch bis zum Druckbett kommt.
    /// Außen `None` heißt abgebrochen.
    pub fn is_free(
        &mut self,
        layer: usize,
        at: Spot,
        radius: f64,
        plate: bool,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<bool> {
        let f = self.field(radius, stop)?;
        let blocked = if plate { &f.trapped } else { &f.hit };
        Some(!blocked[layer].contains(at))
    }

    /// Der erlaubte Ort in `layer`, der `want` am nächsten kommt und von `from` in
    /// einem Schritt erreichbar ist. Innen `None`, wenn es keinen gibt.
    pub fn step(
        &mut self,
        layer: usize,
        [from, want]: [Spot; 2],
        radius: f64,
        plate: bool,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Option<Spot>> {
        let most = self.steps[layer];
        let f = self.field(radius, stop)?;
        let blocked = if plate {
            &f.trapped[layer]
        } else {
            &f.hit[layer]
        };
        if !blocked.contains(want) {
            return Some(Some(want));
        }
        let slide = blocked.nearest_edge(want).map(|p| outside(blocked, p));
        if let Some(p) = slide.filter(|p| far(*p, from) <= most) {
            return Some(Some(p));
        }
        if !blocked.contains(from) {
            return Some(Some(from));
        }
        // Wird der Ast dicker, muss er manchmal etwas weiter ausweichen
        let escape = blocked.nearest_edge(from).map(|p| outside(blocked, p));
        Some(escape.filter(|p| far(*p, from) <= 2.0 * most))
    }
}

/// Schiebt einen Punkt vom Rand knapp nach draußen.
fn outside(blocked: &Region, p: Spot) -> Spot {
    const BIT: f64 = 0.002;
    [
        [BIT, 0.0],
        [-BIT, 0.0],
        [0.0, BIT],
        [0.0, -BIT],
        [BIT, BIT],
        [-BIT, -BIT],
        [BIT, -BIT],
        [-BIT, BIT],
    ]
    .into_iter()
    .map(|d| [p[0] + d[0], p[1] + d[1]])
    .find(|p| !blocked.contains(*p))
    .unwrap_or(p)
}
