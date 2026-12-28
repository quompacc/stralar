//! Teil für Teil: Wer kommt wann dran, und kommt der Druckkopf an den fertigen vorbei?
//!
//! Der fertige G-Code wird danach noch einmal unabhängig davon geprüft, siehe `clear.rs` in
//! `stralar-gcode`. Dort zählen auch Stützen und Ränder mit.

use crate::Job;
use stralar_data::Place::Process;
use stralar_mesh::Part;

type Spot = [f32; 2];

/// Teile, die enger stehen, gehören zusammen und werden gemeinsam gedruckt.
const TOGETHER: f32 = 0.5;

/// Was am Stück gedruckt wird.
struct Group<'a> {
    parts: Vec<&'a Part>,
    /// Umriss von oben, je Teil ohne seine Buchten.
    hulls: Vec<Vec<Spot>>,
    top: f32,
}

impl Group<'_> {
    fn away(&self, other: &Self) -> f32 {
        let pairs = self.hulls.iter().flat_map(|a| {
            let others = other.hulls.iter();
            others.map(move |b| apart(a, b))
        });
        pairs.fold(f32::MAX, f32::min)
    }

    fn back(&self) -> f32 {
        self.hulls
            .iter()
            .flatten()
            .map(|p| p[1])
            .fold(0.0, f32::max)
    }
}

/// Ob Teil für Teil gedruckt wird. Bei nur einem ist es dasselbe wie Schicht für Schicht.
pub fn one_by_one(job: &Job) -> bool {
    job.settings.get(Process, "printSequence") == "by object" && groups(&job.parts).len() > 1
}

/// Für jeden Abschnitt ein Druck mit seinen Teilen, in der Reihenfolge.
pub(crate) fn turns(job: &Job) -> Vec<Job> {
    if !one_by_one(job) {
        return vec![job.clone()];
    }
    let all = in_order(groups(&job.parts), job.printer.clearance.rods);
    let own = all.into_iter().map(|g| Job {
        parts: g.parts.into_iter().cloned().collect(),
        ..job.clone()
    });
    own.collect()
}

/// Warum es Teil für Teil nicht geht.
pub(crate) fn obstacle(job: &Job) -> Option<String> {
    if !one_by_one(job) {
        return None;
    }
    if job.tool_order().len() > 1 {
        return Some("Teil für Teil geht nur mit einem Material".into());
    }
    let head = job.printer.clearance;
    let all = groups(&job.parts);
    for (i, a) in all.iter().enumerate() {
        if let Some(b) = all[..i].iter().find(|b| a.away(b) < head.radius) {
            return Some(format!(
                "{} und {} stehen zu eng: Teil für Teil braucht {:.0} mm Abstand",
                b.parts[0].name, a.parts[0].name, head.radius
            ));
        }
    }
    let tall = all.iter().filter(|g| g.top > head.rods).count();
    (tall > 1).then(|| {
        format!(
            "Teil für Teil darf nur ein Teil höher als {:.0} mm sein",
            head.rods
        )
    })
}

/// Das hohe kommt zuletzt, sonst stießen die Stangen daran. Die übrigen gehen von vorn nach
/// hinten: Hält der Drucker an, fährt der Kopf nach hinten, und dort steht noch nichts.
fn in_order(mut all: Vec<Group>, rods: f32) -> Vec<Group> {
    all.sort_by(|a, b| {
        let tall = |g: &Group| g.top > rods;
        tall(a).cmp(&tall(b)).then(a.back().total_cmp(&b.back()))
    });
    all
}

fn groups(parts: &[Part]) -> Vec<Group<'_>> {
    let mut out: Vec<Group> = Vec::new();
    for p in parts {
        let spots = p.placed().flatten().map(|v| [v[0], v[1]]);
        let mut new = Group {
            parts: vec![p],
            hulls: vec![hull(spots.collect())],
            top: p.bounds().max[2],
        };
        // Es kann mehrere verbinden, die bisher getrennt waren
        while let Some(i) = out.iter().position(|g| g.away(&new) < TOGETHER) {
            let mut old = out.remove(i);
            old.parts.append(&mut new.parts);
            old.hulls.append(&mut new.hulls);
            old.top = old.top.max(new.top);
            new = old;
        }
        out.push(new);
    }
    out
}

fn turn(a: Spot, b: Spot, c: Spot) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Die kleinste Fläche ohne Buchten um alle Punkte, gegen den Uhrzeigersinn.
fn hull(mut spots: Vec<Spot>) -> Vec<Spot> {
    spots.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    spots.dedup();
    if spots.len() < 3 {
        return spots;
    }
    let half = |spots: &mut dyn Iterator<Item = Spot>| {
        let mut out: Vec<Spot> = Vec::new();
        for p in spots {
            while out.len() > 1 && turn(out[out.len() - 2], out[out.len() - 1], p) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut spots.iter().copied());
    out.extend(half(&mut spots.iter().rev().copied()));
    out
}

/// Abstand zweier Flächen ohne Buchten, 0 wenn sie sich berühren.
fn apart(a: &[Spot], b: &[Spot]) -> f32 {
    let inside = |p: Spot, l: &[Spot]| {
        l.len() > 2 && (0..l.len()).all(|i| turn(l[i], l[(i + 1) % l.len()], p) >= 0.0)
    };
    if a.iter().any(|p| inside(*p, b)) || b.iter().any(|p| inside(*p, a)) {
        return 0.0;
    }
    let sides = |l: &[Spot]| -> Vec<[Spot; 2]> {
        (0..l.len()).map(|i| [l[i], l[(i + 1) % l.len()]]).collect()
    };
    let (sides_a, sides_b) = (sides(a), sides(b));
    let crosses = |[p, q]: &[Spot; 2], [r, s]: &[Spot; 2]| {
        turn(*p, *q, *r) * turn(*p, *q, *s) < 0.0 && turn(*r, *s, *p) * turn(*r, *s, *q) < 0.0
    };
    if sides_a
        .iter()
        .any(|x| sides_b.iter().any(|y| crosses(x, y)))
    {
        return 0.0;
    }
    let near = |spots: &[Spot], sides: &[[Spot; 2]]| {
        let all = spots
            .iter()
            .flat_map(|p| sides.iter().map(|s| to_side(*p, s)));
        all.fold(f32::MAX, f32::min)
    };
    near(a, &sides_b).min(near(b, &sides_a))
}

fn to_side(p: Spot, [a, b]: &[Spot; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0] * d[0] + d[1] * d[1];
    let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length.max(1e-12);
    let t = t.clamp(0.0, 1.0);
    (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, size: f32) -> Vec<Spot> {
        let (r, t) = (x + size, y + size);
        // Mit einem Punkt innen und einem auf der Kante, die beide wegfallen
        hull(vec![
            [x, y],
            [r, t],
            [x, t],
            [r, y],
            [x + 1.0, y + 1.0],
            [x + 1.0, y],
        ])
    }

    #[test]
    fn distances_are_measured_from_edge_to_edge() {
        let a = square(0.0, 0.0, 10.0);
        assert_eq!(a.len(), 4);
        assert!((apart(&a, &square(30.0, 0.0, 10.0)) - 20.0).abs() < 1e-4);
        assert!((apart(&a, &square(13.0, 14.0, 10.0)) - 5.0).abs() < 1e-4);
        assert_eq!(apart(&a, &square(2.0, 2.0, 3.0)), 0.0);
        // Ein Kreuz: Kein Eckpunkt liegt im anderen
        let wide = hull(vec![[-5.0, 4.0], [15.0, 4.0], [15.0, 6.0], [-5.0, 6.0]]);
        let tall = hull(vec![[4.0, -5.0], [6.0, -5.0], [6.0, 15.0], [4.0, 15.0]]);
        assert_eq!(apart(&wide, &tall), 0.0);
    }
}
