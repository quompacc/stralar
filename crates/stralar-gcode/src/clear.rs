//! Prüft, dass der Druckkopf an fertigen Teilen vorbeikommt, wenn Teil für Teil gedruckt wird.
//!
//! Die Prüfung liest nur den fertigen G-Code. Sie weiß nichts davon, was geplant war, und
//! findet deshalb auch Fehler in der Planung.

use crate::read::{Move, Program};

/// Liegt die Düse mehr als das unter etwas Gedrucktem, ist das ein fertiges Teil und nicht
/// dieselbe Schicht.
const BELOW: f32 = 1.0;
/// Abstand der Punkte, mit denen Gedrucktes gemerkt wird.
const STEP: f32 = 2.0;

type Spot = [f32; 2];

/// Etwas, das für sich gedruckt wurde.
#[derive(Default)]
struct Body {
    /// Punkte darauf mit ihrer größten Höhe.
    spots: std::collections::HashMap<[i32; 2], (Spot, f32)>,
    top: f32,
    /// Kleinste und größte Stelle.
    edge: Option<[Spot; 2]>,
}

impl Body {
    fn add(&mut self, m: &Move) {
        let count = (m.length_xy() / STEP).ceil().max(1.0) as usize;
        for k in 0..=count {
            let t = k as f32 / count as f32;
            let p = [0, 1].map(|i| m.from[i] + (m.to[i] - m.from[i]) * t);
            let key = p.map(|v| (v / STEP).floor() as i32);
            let spot = self.spots.entry(key).or_insert((p, m.to[2]));
            spot.1 = spot.1.max(m.to[2]);
            let [low, high] = self.edge.unwrap_or([p, p]);
            self.edge = Some([
                [low[0].min(p[0]), low[1].min(p[1])],
                [high[0].max(p[0]), high[1].max(p[1])],
            ]);
        }
        self.top = self.top.max(m.to[2]);
    }

    /// Ob der Kopf mit dem Umkreis `radius` auf der Fahrt `m` hier anstößt.
    fn meets(&self, m: &Move, radius: f32) -> bool {
        let z = m.from[2].min(m.to[2]) + BELOW;
        let Some([low, high]) = self.edge.filter(|_| self.top > z) else {
            return false;
        };
        let near = |i: usize| {
            let (a, b) = (m.from[i].min(m.to[i]), m.from[i].max(m.to[i]));
            a - radius < high[i] && low[i] < b + radius
        };
        // Gemerkt ist nur etwa jeder zweite Millimeter
        let reach = radius - STEP / 2.0;
        near(0) && near(1) && {
            let mut tall = self.spots.values().filter(|s| s.1 > z);
            tall.any(|s| away(s.0, m) < reach)
        }
    }
}

/// Abstand von `p` zur Fahrt `m`, von oben gesehen.
fn away(p: Spot, m: &Move) -> f32 {
    let d = [m.to[0] - m.from[0], m.to[1] - m.from[1]];
    let length = d[0] * d[0] + d[1] * d[1];
    let along = (p[0] - m.from[0]) * d[0] + (p[1] - m.from[1]) * d[1];
    let t = if length > 0.0 {
        (along / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (m.from[0] + d[0] * t - p[0]).hypot(m.from[1] + d[1] * t - p[1])
}

/// `head` ist der Umkreis des Kopfs und die Höhe der Stangen über der Düse.
pub(crate) fn collisions(
    program: &Program,
    [radius, rods]: [f32; 2],
    add: &mut impl FnMut(String, Option<u32>),
) {
    let mut done: Vec<Body> = Vec::new();
    let mut now = Body::default();
    for m in &program.moves[program.body.clone()] {
        if m.from[2].min(m.to[2]) + BELOW < now.top {
            // Ab hier entsteht das nächste. Bis dahin Gedrucktes ist fertig
            done.push(std::mem::take(&mut now));
        }
        for body in &done {
            if m.from[2].min(m.to[2]) + rods < body.top {
                let text = "Die Führung des Druckkopfs stieße gegen ein fertiges Teil";
                return add(text.into(), Some(m.line));
            }
            if body.meets(m, radius) {
                let text = "Der Druckkopf stieße gegen ein fertiges Teil";
                return add(text.into(), Some(m.line));
            }
        }
        if m.prints() {
            now.add(m);
        }
    }
}
