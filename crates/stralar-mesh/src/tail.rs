//! Schwalbenschwanz: Die eine Hälfte bekommt eine Leiste, die andere die Nut dazu.
//!
//! Beide schieben sich seitlich ineinander und halten auch ohne Kleber gegen Auseinanderziehen.
//! Form und Verhältnisse sind die üblichen: Flanken mit 60°, viermal so breit wie hoch.

use crate::pins::{Slice, room, slices};
use crate::{Join, JoinError, Part, Point, Triangle};

type Spot = [f32; 2];

/// Breite in halber Höhe als Vielfaches der Höhe.
const RATIO: f32 = 4.0;
/// Höchste und niedrigste Leiste, in mm.
const HIGHEST: f32 = 10.0;
const LOWEST: f32 = 1.5;
/// Ringsum ist die Nut so viel weiter, in mm. Üblicher Richtwert für PLA, das gleiten soll. Bambu
/// Studio nimmt 0,1 in der Höhe und 0,05 je Flanke; für lange Flächen ist das knapp.
const PLAY: f32 = 0.15;
/// So viel Teil bleibt neben und über der Nut stehen, in mm.
const WALL: f32 = 2.0;
/// Auf so viel ihrer Länge muss die Leiste rundherum im Teil liegen.
const HELD: f32 = 0.7;
/// Stellen entlang und quer, an denen der Platz geprüft wird.
const ALONG: usize = 24;
const ACROSS: usize = 9;

/// Eine Leiste quer durch das ganze Teil.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tail {
    /// In welcher der beiden Richtungen der Schnittebene sie läuft, 0 oder 1.
    along: usize,
    /// Ihre Mitte in der anderen Richtung.
    middle: f32,
    /// Breite auf halber Höhe und Höhe in mm.
    pub width: f32,
    pub high: f32,
    /// Anfang und Ende des Teils in der Laufrichtung.
    ends: [f32; 2],
}

impl Tail {
    /// Halbe Breite unten und oben.
    fn halves(&self) -> [f32; 2] {
        let lean = self.high / 2.0 / 3f32.sqrt();
        [self.width / 2.0 - lean, self.width / 2.0 + lean]
    }

    /// Ein Punkt der Leiste in den Richtungen der Schnittebene.
    fn place(&self, along: f32, across: f32, z: f32) -> Point {
        let mut p = [0.0, 0.0, z];
        p[self.along] = along;
        p[1 - self.along] = self.middle + across;
        p
    }

    /// Alles über dem Schnitt außer der Leiste, ringsum um `play` weiter.
    fn above(&self, far: f32, play: f32) -> Vec<Triangle> {
        let up = self.high + play;
        let [low, top] = self.halves().map(|h| h + play);
        // Die Flanken gehen höher hinauf, sonst wäre die Nut oben enger
        let top = top + play / 3f32.sqrt();
        // Ein C um die Leiste, aus Vierecken: links, darüber, rechts
        let profile = [
            [-far, 0.0],
            [-low, 0.0],
            [-top, up],
            [top, up],
            [low, 0.0],
            [far, 0.0],
            [far, far],
            [-far, far],
        ];
        let caps = [
            [0, 1, 2],
            [0, 2, 7],
            [2, 3, 7],
            [3, 6, 7],
            [3, 5, 6],
            [3, 4, 5],
        ];
        let ends = [self.ends[0] - far, self.ends[1] + far];
        let at = |end: usize, i: usize| self.place(ends[end], profile[i][0], profile[i][1]);
        let mut out: Vec<Triangle> = Vec::new();
        for [a, b, c] in caps {
            out.push([at(0, a), at(0, b), at(0, c)]);
            out.push([at(1, a), at(1, c), at(1, b)]);
        }
        for i in 0..profile.len() {
            let k = (i + 1) % profile.len();
            out.push([at(0, i), at(1, i), at(1, k)]);
            out.push([at(0, i), at(1, k), at(0, k)]);
        }
        // Je nach Laufrichtung ist rechts und links vertauscht
        if self.along == 0 {
            out.iter_mut().for_each(|t| t.swap(1, 2));
        }
        out
    }

    /// Die Kanten der Leiste zum Zeichnen, an ihrem Platz auf der Platte.
    pub fn outline(&self, axis: usize, at: f32) -> Vec<[Point; 2]> {
        let [low, top] = self.halves();
        let ring = [[-low, 0.0], [-top, self.high], [top, self.high], [low, 0.0]];
        let place = |end: usize, i: usize| {
            let p = self.place(self.ends[end], ring[i][0], ring[i][1]);
            crate::split::back(p, axis, at)
        };
        let mut out: Vec<[Point; 2]> = Vec::new();
        for i in 0..4 {
            out.push([place(0, i), place(1, i)]);
            for end in 0..2 {
                out.push([place(end, i), place(end, (i + 1) % 4)]);
            }
        }
        out
    }

    /// Ob an einer Stelle der Länge die Leiste und die Wände der Nut im Teil liegen.
    fn held(&self, slices: &[Vec<Slice>; 2], along: f32) -> bool {
        let at = |across: f32| -> Spot {
            let p = self.place(along, across, 0.0);
            [p[0], p[1]]
        };
        let [low, top] = self.halves();
        let solid = |s: &Slice, across: f32| room(s, at(across)) > 0.0;
        let [below, over] = slices;
        let outer = top + WALL;
        let roof = (self.high + WALL).ceil() as usize;
        let sides = [-outer, -top, -low, 0.0, low, top, outer];
        let tall = (0..=roof).all(|k| sides.iter().all(|x| solid(&over[k], *x)));
        // Darunter muss die Leiste einen Fuß haben
        tall && (0..=2).all(|k| [-low, 0.0, low].iter().all(|x| solid(&below[k], *x)))
    }
}

impl Part {
    /// Die größte Leiste, die beim Schnitt quer zur Achse bei `at` ins Teil passt.
    pub fn tail(&self, axis: usize, at: f32) -> Option<Tail> {
        let mesh = self.turned(axis, at);
        let count = (HIGHEST + WALL).ceil() as usize + 1;
        let slices = slices(&mesh, count);
        let edge = || slices.iter().flat_map(|s| &s[0]).flatten();
        let end = |i: usize| {
            let v = edge().map(|p| p[i]);
            [
                v.clone().fold(f32::MAX, f32::min),
                v.fold(f32::MIN, f32::max),
            ]
        };
        let ends = [end(0), end(1)];
        let wide = ends.map(|[a, b]| b - a);
        if wide.iter().any(|w| *w <= 0.0) {
            return None;
        }
        // Steht der Schnitt, läuft die Leiste besser von unten nach oben: So druckt sie sich ohne
        // Überhang. Sonst auf dem kürzeren Weg, dann schiebt es sich leichter
        let first = match axis {
            0 => 1,
            1 => 0,
            _ => usize::from(wide[1] < wide[0]),
        };
        for along in [first, 1 - first] {
            let across = 1 - along;
            let mut high = (wide[across] * 0.4 / RATIO).min(HIGHEST);
            while high >= LOWEST {
                let fits = |middle: f32| {
                    let t = Tail {
                        along,
                        middle,
                        width: RATIO * high,
                        high,
                        ends: ends[along],
                    };
                    let step = wide[along] / ALONG as f32;
                    let places = (0..ALONG).map(|i| ends[along][0] + (i as f32 + 0.5) * step);
                    let mut spare = ((1.0 - HELD) * ALONG as f32) as i32;
                    let good = places.into_iter().all(|p| {
                        spare -= i32::from(!t.held(&slices, p));
                        spare >= 0
                    });
                    good.then_some(t)
                };
                // Von der Mitte nach außen
                let middle = (ends[across][0] + ends[across][1]) / 2.0;
                let step = wide[across] / 2.0 / (ACROSS + 1) as f32;
                let aside = (0..=ACROSS).flat_map(|i| [i as f32 * step, -(i as f32) * step]);
                if let Some(t) = aside.map(|a| middle + a).find_map(fits) {
                    return Some(t);
                }
                high *= 0.8;
            }
        }
        None
    }

    /// Trennt mit einem Schwalbenschwanz: erst die Hälfte mit der Leiste, dann die mit der Nut.
    pub fn split_tail(&self, axis: usize, at: f32, tail: &Tail) -> Result<[Part; 2], JoinError> {
        let size = self.size();
        // Etwas krumm, damit keine Fläche des Teils genau auf der des Werkzeugs liegt
        let far = 2.0 * (size[0] + size[1] + size[2]) + 10.37;
        let coats = self.coated(None);
        let cut = |play: f32, how: Join| {
            let tool = tail.above(far, play).into_iter();
            let tool = tool.map(|t| t.map(|p| crate::split::back(p, axis, at)));
            let mut half = self.join_mesh(tool.collect(), how, &coats)?;
            half.lift = 0.0;
            Ok(half)
        };
        Ok([cut(0.0, Join::Less)?, cut(PLAY, Join::Shared)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::split::tests::{is_tight, prism, square, volume};

    fn block(size: f32) -> Part {
        let mut p = Part::new("Klotz".into(), prism(&[square(0.0, size)], 0.0, size));
        p.at = [100.0, 100.0];
        p
    }

    #[test]
    fn both_halves_are_closed_and_only_the_play_is_missing() {
        let p = block(40.0);
        for axis in 0..3 {
            let at = p.bounds().min[axis] + 20.0;
            let tail = p.tail(axis, at).unwrap();
            assert_eq!((tail.width, tail.high), (16.0, 4.0));
            let [low, high] = p.split_tail(axis, at, &tail).unwrap();
            assert!(is_tight(&low) && is_tight(&high), "axis {axis}");
            // Die Leiste gehört zur ersten Hälfte
            assert!((volume(&low) - 32000.0 - 16.0 * 4.0 * 40.0).abs() < 1.0);
            let gone = volume(&p) - volume(&low) - volume(&high);
            let wide = 16.0 + 2.0 * PLAY + PLAY / 3f32.sqrt();
            let want = f64::from(wide * (4.0 + PLAY) - 16.0 * 4.0) * 40.0;
            assert!((gone / want - 1.0).abs() < 0.01, "{gone} {want}");
            let size = low.size();
            let across = (0..3)
                .filter(|i| *i != axis)
                .all(|i| (size[i] - 40.0).abs() < 0.01);
            assert!(across && (size[axis] - 24.0).abs() < 0.01, "{size:?}");
        }
    }

    #[test]
    fn a_standing_cut_slides_upwards() {
        let p = block(40.0);
        for axis in 0..2 {
            let tail = p.tail(axis, 100.0).unwrap();
            let lines = tail.outline(axis, 100.0);
            let up = lines.iter().any(|[a, b]| (a[2] - b[2]).abs() > 39.0);
            assert!(up, "axis {axis}");
        }
    }

    #[test]
    fn no_room_is_said_so() {
        // Zu dünn, und zu nahe an der Oberseite
        assert!(block(8.0).tail(2, 4.0).is_none());
        assert!(block(40.0).tail(2, 38.5).is_none());
        // Ein Rohr mit dünner Wand: Quer durch die Mitte hielte sie nur an zwei kurzen Stücken
        let inner: Vec<Spot> = square(4.0, 56.0).into_iter().rev().collect();
        let p = Part::new("Rohr".into(), prism(&[square(0.0, 60.0), inner], 0.0, 40.0));
        assert!(p.tail(2, 20.0).is_none());
    }
}
