//! Der Reinigungsturm auf der Platte: wo er steht und wie man ihn verschiebt.
//!
//! Wie groß er wird, weiß erst die Berechnung. Danach steht er bei den Teilen und lässt sich
//! ziehen. Passt er nicht an seinen Platz, weicht er beim Berechnen aus.

use crate::state::State;
use stralar_mesh::Point;

/// Weiter weg gilt als ausgewichen, in mm.
const MOVED: f32 = 1.0;

#[derive(Debug, Default)]
pub struct Tower {
    /// Von Hand gewählte Mitte, `None` überlässt den Platz der Rechnung.
    pub at: Option<[f32; 2]>,
    /// Größe und Mitte bei der letzten Berechnung.
    last: Option<([f32; 3], [f32; 2])>,
    /// Der Kasten, der gerade zu sehen ist.
    pub shown: Option<[Point; 2]>,
}

impl State {
    /// Merkt sich den Turm einer fertigen Berechnung. `true`, wenn er ausweichen musste.
    pub fn keep_tower(&mut self, found: Option<[Point; 2]>) -> bool {
        let Some([a, b]) = found else {
            self.tower.last = None;
            return false;
        };
        let middle = [0, 1].map(|i| (a[i] + b[i]) / 2.0);
        let size = [b[0] - a[0], b[1] - a[1], b[2]];
        self.tower.last = Some((size, middle));
        let wish = self.tower.at.replace(middle);
        if wish.is_none() {
            self.tower.at = None;
        }
        wish.is_some_and(|w| (w[0] - middle[0]).hypot(w[1] - middle[1]) > MOVED)
    }

    /// Von selbst sucht sich der Turm seinen Platz nach den Teilen. Liegen die anders, stimmt
    /// der alte nicht mehr.
    pub fn forget_tower(&mut self) {
        if self.tower.at.is_none() {
            self.tower.last = None;
        }
    }

    pub fn follow_tower(&mut self) {
        let last = self.tower.last.filter(|_| self.job().wants_tower());
        self.tower.shown = last.map(|(size, middle)| {
            let [x, y] = self.tower.at.unwrap_or(middle);
            let [w, d] = [size[0] / 2.0, size[1] / 2.0];
            [[x - w, y - d, 0.0], [x + w, y + d, size[2]]]
        });
    }

    /// Schiebt den Turm, aber nicht über den Rand der Platte.
    pub fn move_tower(&mut self, to: [f32; 2]) {
        let Some([a, b]) = self.tower.shown else {
            return;
        };
        self.remember_once("tower", 0);
        let bed = [self.printer.bed_size.x, self.printer.bed_size.y];
        let at = [0, 1].map(|i| {
            let half = (b[i] - a[i]) / 2.0;
            to[i].clamp(half, (bed[i] - half).max(half))
        });
        self.tower.at = Some(at);
        self.changed();
    }

    /// Überlässt den Platz wieder der Rechnung.
    pub fn free_tower(&mut self) {
        self.remember();
        self.tower.at = None;
        self.changed();
    }
}

/// Wie weit es bis zu einem Kasten ist, wenn der Blick ihn trifft.
pub fn hit([a, b]: [Point; 2], from: Point, dir: Point) -> Option<f32> {
    let (mut near, mut far) = (0.0f32, f32::MAX);
    for i in 0..3 {
        if dir[i].abs() < 1e-9 {
            if from[i] < a[i] || from[i] > b[i] {
                return None;
            }
            continue;
        }
        let [p, q] = [a[i], b[i]].map(|v| (v - from[i]) / dir[i]);
        near = near.max(p.min(q));
        far = far.min(p.max(q));
    }
    (near <= far).then_some(near)
}

/// Die Flächen eines Kastens mit einer Ecke im Nullpunkt.
pub fn faces(size: Point) -> Vec<[Point; 3]> {
    let at = |i: usize| -> Point {
        std::array::from_fn(|k| if i >> k & 1 == 1 { size[k] } else { 0.0 })
    };
    let sides = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let halves = |[a, b, c, d]: [usize; 4]| [[at(a), at(b), at(c)], [at(a), at(c), at(d)]];
    sides.into_iter().flat_map(halves).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_meets_the_box_or_not() {
        let b = [[10.0, 10.0, 0.0], [20.0, 20.0, 5.0]];
        assert_eq!(hit(b, [15.0, 15.0, 30.0], [0.0, 0.0, -1.0]), Some(25.0));
        assert_eq!(hit(b, [25.0, 15.0, 30.0], [0.0, 0.0, -1.0]), None);
        assert_eq!(hit(b, [15.0, 0.0, 2.0], [0.0, -1.0, 0.0]), None);
    }
}
