//! Legt ein Teil so hin, wie es sich am besten drucken lässt.

use crate::part::{Part, cross, dot};
use crate::{Point, Triangle};
use std::collections::HashMap;

/// So viele Flächen kommen als Standfläche infrage, die größten zuerst.
const FACES: usize = 64;
/// Was näher am Bett liegt, steht darauf, in mm.
const TOUCH: f32 = 0.05;
/// Steiler nach unten braucht eine Fläche Stützen: Kosinus des Winkels zur Senkrechten.
const OVERHANG: f32 = 0.766;
/// Anteil des Raums unter einem Überhang, den Stützen füllen.
const SUPPORT_FILL: f32 = 0.15;
/// Was ein Millimeter Höhe an Zeit kostet, in mm³ Material.
const HEIGHT: f32 = 5.0;
/// Wie sehr ein hohes Teil auf kleinem Fuß stört.
const WOBBLE: f32 = 2.0;
/// So viel besser muss eine andere Lage sein, damit das Teil nicht liegen bleibt.
const GAIN: f32 = 0.99;

/// Ein Dreieck mit seiner Richtung nach außen und seiner Fläche in mm².
struct Face {
    corners: Triangle,
    normal: Point,
    area: f32,
}

impl Part {
    /// Legt das Teil auf die Fläche, auf der es am wenigsten Stützen braucht, sicher
    /// steht und nicht unnötig hoch wird.
    pub fn lay_for_print(&mut self) {
        let faces: Vec<Face> = self
            .mesh
            .iter()
            .filter_map(|t| face(t, self.scale))
            .collect();
        let mut sides: HashMap<[i32; 3], (Point, f32)> = HashMap::new();
        for f in &faces {
            let key = f.normal.map(|v| (v * 100.0).round() as i32);
            sides.entry(key).or_insert((f.normal, 0.0)).1 += f.area;
        }
        let mut sides: Vec<(Point, f32)> = sides.into_values().collect();
        sides.sort_by(|a, b| {
            let tie = || a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal);
            b.1.total_cmp(&a.1).then_with(tie)
        });
        self.lift = 0.0;
        let now = self.down();
        let mut best = cost(&faces, now).map(|c| (now, c));
        for (side, _) in sides.into_iter().take(FACES) {
            if let Some(c) = cost(&faces, side)
                && best.is_none_or(|(_, b)| c < GAIN * b)
            {
                best = Some((side, c));
            }
        }
        if let Some((side, _)) = best.filter(|(side, _)| *side != now) {
            self.stand_on(side);
        }
    }
}

fn face(t: &Triangle, scale: f32) -> Option<Face> {
    let corners = t.map(|p| p.map(|v| v * scale));
    let c = cross(&corners);
    let double = dot(c, c).sqrt();
    (double > 1e-9).then(|| Face {
        corners,
        normal: c.map(|v| v / double),
        area: double / 2.0,
    })
}

/// Aufwand in mm³ Material, wenn `down` nach unten zeigt. `None`, wenn das Teil dort
/// auf keiner Fläche steht.
fn cost(faces: &[Face], down: Point) -> Option<f32> {
    let reach = |f: &Face| f.corners.map(|p| dot(p, down));
    let (mut low, mut top) = (f32::MIN, f32::MAX);
    for v in faces.iter().flat_map(reach) {
        low = low.max(v);
        top = top.min(v);
    }
    let (mut foot, mut support) = (0.0, 0.0);
    for f in faces {
        let steep = dot(f.normal, down);
        if steep < OVERHANG {
            continue;
        }
        let above = reach(f).map(|v| low - v);
        if steep > 0.99 && above.iter().all(|h| *h < TOUCH) {
            foot += f.area;
        } else {
            let h = above.iter().sum::<f32>() / 3.0;
            // Der Raum darunter und die rauere Fläche, die Stützen hinterlassen
            support += f.area * steep * (SUPPORT_FILL * h + h.min(1.0));
        }
    }
    let height = low - top;
    (foot > 1.0).then(|| support + HEIGHT * height + WOBBLE * height * height / foot.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(from: Point, to: Point) -> Vec<Triangle> {
        let p = |i: usize| -> Point {
            std::array::from_fn(|k| if i >> k & 1 == 0 { from[k] } else { to[k] })
        };
        [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ]
        .iter()
        .flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]])
        .collect()
    }

    /// Ein flaches Profil wie ein Handyständer: große Grundplatte, darauf ein Pfosten
    /// mit weit überstehendem Arm.
    fn stand() -> Part {
        let mut m = block([0.0, 0.0, 0.0], [110.0, 70.0, 5.0]);
        m.extend(block([20.0, 0.0, 5.0], [30.0, 70.0, 60.0]));
        m.extend(block([30.0, 0.0, 50.0], [90.0, 70.0, 60.0]));
        Part::new("Ständer".into(), m)
    }

    #[test]
    fn fewer_supports_beat_a_larger_foot() {
        let mut p = stand();
        assert!((p.size()[2] - 60.0).abs() < 1e-3);
        p.lay_for_print();
        // Auf der Seite wird aus dem Profil ein Turm ganz ohne Überhang
        assert!((p.size()[2] - 70.0).abs() < 1e-3, "{:?}", p.size());
    }

    #[test]
    fn a_bar_lies_down_and_then_stays() {
        let mut p = Part::new("Stab".into(), block([0.0; 3], [10.0, 10.0, 100.0]));
        p.lay_for_print();
        assert!((p.size()[2] - 10.0).abs() < 1e-3, "{:?}", p.size());
        let first = p.placed().next();
        p.lay_for_print();
        assert_eq!(p.placed().next(), first);
    }

    #[test]
    fn a_shell_stands_with_its_opening_up() {
        // Boden unten, vier Wände: über Kopf hinge der Boden in der Luft
        let mut m = block([0.0; 3], [50.0, 50.0, 2.0]);
        m.extend(block([0.0, 0.0, 2.0], [2.0, 50.0, 30.0]));
        m.extend(block([48.0, 0.0, 2.0], [50.0, 50.0, 30.0]));
        m.extend(block([2.0, 0.0, 2.0], [48.0, 2.0, 30.0]));
        m.extend(block([2.0, 48.0, 2.0], [48.0, 50.0, 30.0]));
        let mut p = Part::new("Schale".into(), m);
        let first = p.placed().next();
        p.lay_for_print();
        assert_eq!(p.placed().next(), first);
        p.stand_on([0.0, 0.0, 1.0]);
        p.lay_for_print();
        assert_eq!(p.down(), [0.0, 0.0, -1.0]);
    }
}
