//! Stifte, die zwei Hälften nach einem Schnitt genau aufeinander halten.
//!
//! Beide Hälften bekommen Löcher an denselben Stellen. Die Stifte sind ein eigenes Teil und
//! stehen aufrecht: So werden sie ringsum rund und passen genau.

use crate::{Part, Point, Triangle};

type Spot = [f32; 2];

/// Mögliche Dicken eines Stifts in mm, die dickste zuerst.
const SIZES: [f32; 5] = [8.0, 6.0, 5.0, 4.0, 3.0];
/// Tiefe eines Lochs als Vielfaches der Dicke, die tiefere zuerst.
const DEPTHS: [f32; 2] = [1.5, 1.0];
/// Ein Stift ist höchstens so dick wie dieser Anteil der Schnittfläche breit ist.
const SHARE: f32 = 0.25;
/// So viel ist ein Loch ringsum weiter als die Dicke des Stifts, in mm.
const PLAY: f32 = 0.15;
/// So viel dicker als seine Dicke ist ein Stift ringsum gezeichnet, in mm. Enge Rundungen ziehen
/// sich beim Drucken nach innen. Am X1 Carbon probiert, im Loch von 6,3 mm: 6,0 mm wackelt,
/// 6,28 geht gerade so hinein, 6,38 nur mit Druck. Zum Kleben soll es leicht gehen.
const THICKER: f32 = 0.1;
/// So viel weitet sich ein Loch zur Schnittfläche hin, in mm. Die unterste Schicht drückt sich
/// breit und machte es sonst eng, und überschüssiger Kleber hat Platz.
const MOUTH: f32 = 0.4;
/// So viel kürzer ist ein Stift je Loch, in mm. Sonst drückte der Kleber die Hälften auseinander.
const SHORT: f32 = 0.5;
/// So viel Teil bleibt um ein Loch herum stehen, in mm.
const WALL: f32 = 1.5;
/// Abstand der Ebenen, in denen der Platz geprüft wird, in mm.
const STEP: f32 = 1.0;
/// Weg von runden Zahlen, sonst träfen die Ebenen genau auf Flächen und Ecken.
const ASIDE: f32 = 0.0137;
/// Ab diesem Abstand lohnt ein weiteres Paar, in mm.
const FAR: f32 = 60.0;
/// Mehr Stifte bekommt keine Fläche.
const MOST: usize = 4;
/// So viel der Schnittfläche muss gegenüber eben sein, damit eine Hälfte auch dort sicher steht.
const STANDS: f32 = 0.6;
/// Ecken eines runden Lochs.
const CORNERS: usize = 64;
/// Fase an den Enden eines Stifts, in mm.
const BEVEL: f32 = 0.5;
/// Ein Stift quer durch eine Schnittebene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    /// Mitte in der Schnittebene, in der Reihenfolge der beiden anderen Achsen.
    pub(crate) at: Spot,
    /// Dicke des Stifts in mm. Das Loch ist etwas weiter.
    pub size: f32,
    /// So tief reicht jedes der beiden Löcher, ohne die Spitze.
    pub deep: f32,
}

impl Pin {
    /// Ein Ring um die Mitte im Uhrzeigersinn, so viel weiter als der Stift.
    fn ring(&self, wider: f32) -> Vec<Spot> {
        let r = self.size / 2.0 + wider;
        (0..CORNERS)
            .map(|i| {
                let a = -(i as f32) / CORNERS as f32 * std::f32::consts::TAU;
                [self.at[0] + r * a.cos(), self.at[1] + r * a.sin()]
            })
            .collect()
    }

    /// Rand des Lochs in der Schnittfläche.
    pub(crate) fn hole(&self) -> Vec<Spot> {
        self.ring(PLAY + MOUTH)
    }

    /// Wand und Spitze des Lochs in der Hälfte unter oder über der Ebene. Die Spitze trägt
    /// sich beim Drucken selbst, ein flaches Ende bräuchte Stützen.
    pub(crate) fn pocket(&self, over: bool) -> Vec<Triangle> {
        let sign = if over { 1.0 } else { -1.0 };
        let end = sign * (self.deep + self.size / 2.0 + PLAY);
        let tip = [self.at[0], self.at[1], end];
        let place = |ring: Vec<Spot>, z: f32| -> Vec<Point> {
            ring.iter().map(|p| [p[0], p[1], sign * z]).collect()
        };
        let rings = [
            place(self.hole(), 0.0),
            place(self.ring(PLAY), MOUTH),
            place(self.ring(PLAY), self.deep),
        ];
        let mut out = Vec::with_capacity(5 * CORNERS);
        for i in 0..CORNERS {
            let k = (i + 1) % CORNERS;
            for w in rings.windows(2) {
                out.extend([[w[0][i], w[0][k], w[1][k]], [w[0][i], w[1][k], w[1][i]]]);
            }
            out.push([rings[2][i], rings[2][k], tip]);
        }
        if !over {
            out.iter_mut().for_each(|t| t.swap(1, 2));
        }
        out
    }

    /// Der Rand des Lochs zum Zeichnen, an seinem Platz auf der Platte.
    pub fn outline(&self, axis: usize, at: f32) -> Vec<[Point; 2]> {
        let ring = self.hole();
        let place = |i: usize| {
            let p = ring[i % CORNERS];
            crate::split::back([p[0], p[1], 0.0], axis, at)
        };
        (0..CORNERS).map(|i| [place(i), place(i + 1)]).collect()
    }

    /// Der Stift, aufrecht mit seiner Mitte bei `x`.
    fn body(&self, x: f32) -> Vec<Triangle> {
        let high = 2.0 * (self.deep - SHORT);
        let round = |r: f32, z: f32| -> Vec<Point> {
            (0..CORNERS)
                .map(|i| {
                    let a = i as f32 / CORNERS as f32 * std::f32::consts::TAU;
                    [x + r * a.cos(), r * a.sin(), z]
                })
                .collect()
        };
        let full = self.size / 2.0 + THICKER;
        let thin = full - BEVEL;
        let rings = [
            round(thin, 0.0),
            round(full, BEVEL),
            round(full, high - BEVEL),
            round(thin, high),
        ];
        let mut out = Vec::new();
        for i in 0..CORNERS {
            let k = (i + 1) % CORNERS;
            for w in rings.windows(2) {
                out.extend([[w[0][i], w[0][k], w[1][k]], [w[0][i], w[1][k], w[1][i]]]);
            }
            out.push([[x, 0.0, 0.0], rings[0][k], rings[0][i]]);
            out.push([[x, 0.0, high], rings[3][i], rings[3][k]]);
        }
        out
    }
}

/// Alle Stifte als ein Teil, nebeneinander auf dem Bett.
pub fn pins_part(name: String, pins: &[Pin]) -> Part {
    let mut x = 0.0;
    let mut mesh = Vec::new();
    for p in pins {
        mesh.extend(p.body(x + p.size / 2.0));
        x += p.size + 4.0;
    }
    Part::new(name, mesh)
}

/// Weiter weg liegende Ränder zählen als so weit weg, in mm. Das hält die Suche schnell.
const SIGHT: f32 = 12.0;

/// Ein Schnitt durch das Teil als lose Strecken, das Material links.
type Slice = Vec<[Spot; 2]>;

/// Höhe der Prüfebene `k`, gezählt ab der Schnittebene nach unten und oben.
fn height(k: usize, over: bool) -> f32 {
    let z = k as f32 * STEP + ASIDE;
    if over { z } else { -z }
}

/// Schnitte unter und über der Ebene, in einem Durchgang durch das Netz.
fn slices(mesh: &[Triangle], count: usize) -> [Vec<Slice>; 2] {
    [false, true].map(|over| {
        let mut out = vec![Slice::new(); count];
        for t in mesh {
            // Der Abstand zur Schnittebene, in ihrer Richtung positiv
            let far = t.map(|p| if over { p[2] } else { -p[2] });
            let low = far.into_iter().fold(f32::MAX, f32::min);
            let high = far.into_iter().fold(f32::MIN, f32::max);
            if high <= ASIDE {
                continue;
            }
            let first = ((low - ASIDE) / STEP).ceil().max(0.0) as usize;
            for (k, slice) in out.iter_mut().enumerate().skip(first) {
                if k as f32 * STEP + ASIDE > high {
                    break;
                }
                slice.extend(segment(t, height(k, over)));
            }
        }
        out
    })
}

fn segment(t: &Triangle, z: f32) -> Option<[Spot; 2]> {
    let (mut from, mut to) = (None, None);
    for k in 0..3 {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let cross = || {
            let s = (z - a[2]) / (b[2] - a[2]);
            [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
        };
        match (a[2] > z, b[2] > z) {
            (true, false) => from = Some(cross()),
            (false, true) => to = Some(cross()),
            _ => {}
        }
    }
    Some([from?, to?])
}

/// Abstand von `p` zum Rand, negativ außerhalb des Materials.
fn room(slice: &[[Spot; 2]], p: Spot) -> f32 {
    let (mut near, mut turns) = (SIGHT, 0);
    for [a, b] in slice {
        let d = [b[0] - a[0], b[1] - a[1]];
        let to = [p[0] - a[0], p[1] - a[1]];
        let l = d[0] * d[0] + d[1] * d[1];
        let s = ((to[0] * d[0] + to[1] * d[1]) / l.max(1e-12)).clamp(0.0, 1.0);
        near = near.min((to[0] - s * d[0]).hypot(to[1] - s * d[1]));
        // Wie oft der Rand um den Punkt läuft, gezählt auf einem Strahl nach rechts
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let right = (d[0] * to[1] - d[1] * to[0]) * d[1].signum() > 0.0;
            if right {
                turns += if d[1] > 0.0 { 1 } else { -1 };
            }
        }
    }
    if turns > 0 { near } else { -near }
}

/// Eine mögliche Stelle: `free[k]` ist der Platz ringsum bis zur Prüfebene `k`.
struct Place {
    at: Spot,
    free: Vec<f32>,
}

impl Place {
    /// Ob ein Loch dieser Dicke und Tiefe hier samt Wand ins Teil passt.
    fn takes(&self, size: f32, deep: f32) -> bool {
        let need = size / 2.0 + PLAY + WALL;
        let tip = size / 2.0 + PLAY;
        let last = ((deep + tip + WALL) / STEP).ceil() as usize;
        self.free.get(last).is_some_and(|f| *f >= need)
    }
}

fn far(a: Spot, b: Spot) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Part {
    /// Dreht das Teil auf den Kopf, wenn es oben fast so eben ist wie unten. Dann zeigen die
    /// Löcher einer Schnittfläche nach oben. Alles andere steht auf dem Schnitt am besten.
    pub fn holes_up(&mut self) {
        let b = self.bounds();
        let flat = |z: f32| -> f32 {
            let there = |t: &Triangle| t.iter().all(|p| (p[2] - z).abs() < 0.02);
            let area = |t: Triangle| crate::part::cross(&t)[2].abs() / 2.0;
            self.placed().filter(there).map(area).sum()
        };
        if flat(b.max[2]) >= STANDS * flat(b.min[2]) {
            self.turn(0, 180.0);
        }
    }

    /// Stellen für Stifte, wenn quer zur Achse bei `at` geschnitten wird. Jede Fläche des
    /// Schnitts bekommt ihre eigenen, möglichst weit auseinander. Leer, wo kein Platz ist.
    pub fn pins(&self, axis: usize, at: f32) -> Vec<Pin> {
        let mesh = self.turned(axis, at);
        let deepest = SIZES[0] * DEPTHS[0] + SIZES[0] / 2.0 + PLAY + WALL;
        let count = (deepest / STEP).ceil() as usize + 1;
        let slices = slices(&mesh, count);
        let edge = slices.iter().flat_map(|s| &s[0]).flatten();
        let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in edge {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        if min[0] > max[0] {
            return Vec::new();
        }
        let wide = [max[0] - min[0], max[1] - min[1]];
        let step = (wide[0].max(wide[1]) / 56.0).clamp(0.5, 1.0);
        let n = wide.map(|w| (w / step).ceil() as usize + 1);
        // Mittig, damit auch ein schmales Teil seine Mitte trifft
        let from: Spot =
            std::array::from_fn(|i| (min[i] + max[i]) / 2.0 - (n[i] - 1) as f32 * step / 2.0);
        let least = SIZES[SIZES.len() - 1] / 2.0 + PLAY + WALL;
        let mut places: Vec<Option<Place>> = Vec::with_capacity(n[0] * n[1]);
        for row in 0..n[1] {
            let y = from[1] + row as f32 * step;
            // Je Ebene die Strecken in der Nähe dieser Reihe, unter und über dem Schnitt
            let near =
                |[a, b]: &&[Spot; 2]| a[1].min(b[1]) < y + SIGHT && a[1].max(b[1]) > y - SIGHT;
            let close = |s: &Slice| s.iter().filter(near).copied().collect::<Slice>();
            let levels: Vec<[Slice; 2]> = (0..count)
                .map(|k| [close(&slices[0][k]), close(&slices[1][k])])
                .collect();
            places.extend((0..n[0]).map(|i| {
                let at = [from[0] + i as f32 * step, y];
                let (mut free, mut now) = (Vec::new(), SIGHT);
                for level in &levels {
                    for s in level {
                        now = now.min(room(s, at));
                    }
                    if now < least && !free.is_empty() {
                        break;
                    }
                    free.push(now);
                }
                (free[0] > 0.0).then_some(Place { at, free })
            }));
        }
        let mut seen = vec![false; places.len()];
        let mut out = Vec::new();
        for first in 0..places.len() {
            let face = connected(&places, n, first, &mut seen);
            let area = face.len() as f32 * step * step;
            out.extend(choose(&face, area.sqrt() * SHARE));
        }
        out
    }
}

/// Alle Stellen, die mit `first` zusammen auf einer Fläche liegen.
fn connected<'a>(
    places: &'a [Option<Place>],
    n: [usize; 2],
    first: usize,
    seen: &mut [bool],
) -> Vec<&'a Place> {
    let mut out = Vec::new();
    let mut open = vec![first];
    while let Some(i) = open.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        let Some(p) = &places[i] else { continue };
        out.push(p);
        let (x, y) = (i % n[0], i / n[0]);
        let next = [
            (x > 0).then(|| i - 1),
            (x + 1 < n[0]).then_some(i + 1),
            (y > 0).then(|| i - n[0]),
            (y + 1 < n[1]).then_some(i + n[0]),
        ];
        open.extend(next.into_iter().flatten());
    }
    out
}

/// Der dickste Stift, von dem zwei Platz haben. Sonst der dickste einzelne.
fn choose(face: &[&Place], thickest: f32) -> Vec<Pin> {
    let mut single = None;
    let thickest = thickest.max(SIZES[SIZES.len() - 1]);
    for size in SIZES.into_iter().filter(|s| *s <= thickest) {
        for deep in DEPTHS.map(|d| d * size) {
            let good: Vec<&Place> = face
                .iter()
                .copied()
                .filter(|p| p.takes(size, deep))
                .collect();
            let pin = |p: &Place| Pin {
                at: p.at,
                size,
                deep,
            };
            let roomy = |p: &&&Place| p.free[0];
            let Some(best) = good
                .iter()
                .max_by(|a, b| roomy(a).total_cmp(&roomy(b)))
                .copied()
            else {
                continue;
            };
            single.get_or_insert(pin(best));
            // Vom entferntesten zum entferntesten: fast das weiteste Paar, ohne alle zu prüfen
            let away = |from: &[Spot]| {
                let near = |p: &Place| from.iter().map(|q| far(p.at, *q)).fold(f32::MAX, f32::min);
                good.iter()
                    .map(|p| (near(p), *p))
                    .max_by(|a, b| a.0.total_cmp(&b.0))
            };
            let Some((_, a)) = away(&[best.at]) else {
                continue;
            };
            let Some((_, b)) = away(&[a.at]).filter(|(d, _)| *d >= 2.5 * size) else {
                continue;
            };
            let mut out = vec![a.at, b.at];
            while out.len() < MOST {
                match away(&out) {
                    Some((d, p)) if d >= FAR => out.push(p.at),
                    _ => break,
                }
            }
            return out.into_iter().map(|at| Pin { at, size, deep }).collect();
        }
    }
    single.into_iter().collect()
}

#[cfg(test)]
#[path = "pins_tests.rs"]
mod tests;
