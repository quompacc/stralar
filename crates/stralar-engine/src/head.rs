//! Der Druckkopf: macht aus den Wegen des Kerns Bewegungen mit Tempo und Filament.

use crate::Job;
use crate::pace::{Pace, Where};
use stralar_core::{Bead, Kind, Path, Spot, Step};
use stralar_data::{Place::Process, Variant};
use stralar_gcode::{self as gcode, Act};

/// Steigung beim Abheben: Die Düse fährt dabei schon los.
const RISE: f64 = 0.0524;
/// Beim Abstreifen fährt sie höchstens mit diesem Anteil des Leerfahrttempos.
const WIPING: f64 = 0.8;

/// Kürzere Stücke einer Bahn bremsen nur. Sie gehen im nächsten auf.
const TINY: f64 = 0.01;

/// Eine fertige Schicht, noch ohne Kühlung.
pub struct Layer {
    /// Ort der Düse vor der Schicht.
    pub from: [f64; 3],
    pub acts: Vec<Act>,
}

pub struct Head {
    pace: Pace,
    retraction: f64,
    retraction_speed: f64,
    min_travel: f64,
    wipe: f64,
    hop: f64,
    hop_below: f64,
    /// Auch innerhalb der Füllung zurückziehen.
    always: bool,
    /// Millimeter Filament je mm³ Bahn.
    feed: f64,
    bridge: f64,
    /// Querschnitt einer dicken Bahn über Füllung: so rund, wie sie aus der Düse kommt.
    thread: f64,
    /// Lüfter an Überhängen, und ab welcher Stufe.
    over_fan: (f64, u8),
    at: [f64; 3],
    /// Weg, auf dem die Düse abstreifen kann.
    trail: Vec<Spot>,
    acts: Vec<Act>,
}

fn far(a: Spot, b: Spot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Der Punkt auf dem Weg von `a` nach `b`.
fn along(a: Spot, b: Spot, share: f64) -> Spot {
    [0, 1].map(|i| a[i] + (b[i] - a[i]) * share)
}

fn label(kind: Kind) -> gcode::Kind {
    match kind {
        Kind::Skirt | Kind::Brim => gcode::Kind::Skirt,
        Kind::OuterWall => gcode::Kind::OuterWall,
        Kind::InnerWall | Kind::Gap => gcode::Kind::InnerWall,
        Kind::Sparse => gcode::Kind::Infill,
        Kind::Solid | Kind::Top => gcode::Kind::Solid,
        Kind::Bridge | Kind::InnerBridge => gcode::Kind::Bridge,
        Kind::Support => gcode::Kind::Support,
        Kind::Interface => gcode::Kind::Interface,
    }
}

impl Head {
    pub fn new(job: &Job, f: &Variant) -> Self {
        let m = &job.printer.motion;
        let s = &job.settings;
        let area = f.filament_diameter.powi(2) * std::f64::consts::FRAC_PI_4;
        let hop = f.hop.unwrap_or(m.hop);
        // Stufen wie in `Bead::over`
        let steps = [0.1, 0.25, 0.5, 0.75, 1.0];
        let from = steps.iter().filter(|s| **s <= f.overhang_from).count();
        Self {
            pace: Pace::new(job, f),
            retraction: f.retraction.unwrap_or(m.retraction),
            retraction_speed: f.retraction_speed.unwrap_or(m.retraction_speed),
            min_travel: m.min_travel,
            wipe: f.wipe.unwrap_or(m.wipe),
            hop,
            hop_below: m.hop_below.min(f64::from(job.printer.bed_size.z) - hop),
            always: !s.is_on(Process, "reduceInfillRetraction"),
            feed: f.flow_ratio / area,
            bridge: s.number(Process, "bridgeFlow"),
            thread: f64::from(job.printer.nozzle_diameter).powi(2) * std::f64::consts::FRAC_PI_4,
            over_fan: (f.overhang_fan_speed.unwrap_or(0.0), from.max(1) as u8),
            at: [0.0; 3],
            trail: Vec::new(),
            acts: Vec::new(),
        }
    }

    /// Länge und Tempo, mit denen das Filament vor der ersten Fahrt zurückgezogen wird.
    pub fn retraction(&self) -> (f64, f64) {
        (self.retraction, self.retraction_speed)
    }

    /// Die erste Schicht beginnt über ihrem ersten Punkt, mit zurückgezogenem Filament.
    /// Wo der Startablauf aufhört, weiß hier niemand. Die Fahrt dorthin schreibt [`crate::own`].
    pub fn layer(&mut self, index: usize, z: f64, height: f64, steps: &[Step]) -> Layer {
        let first = steps.iter().find_map(|s| s.path.beads.first());
        if let Some(b) = first.filter(|_| index == 0) {
            self.at = [b.at[0], b.at[1], z + self.hop];
        }
        let from = self.at;
        let covered = steps
            .iter()
            .any(|s| matches!(s.path.kind, Kind::Solid | Kind::Top));
        for (n, step) in steps.iter().enumerate() {
            let Some(start) = step.path.beads.first() else {
                continue;
            };
            let arrived = index == 0 && n == 0;
            let mut way = vec![[self.at[0], self.at[1]]];
            if !arrived {
                way.extend(&step.way);
            }
            let length: f64 = way.windows(2).map(|w| far(w[0], w[1])).sum();
            // Beim Schichtwechsel ist unter der Fahrt nichts, was etwas verdeckt
            let open = step.open || self.always || n == 0;
            let back = self.retraction > 0.0 && (arrived || open && length >= self.min_travel);
            if back && !arrived {
                self.pull(index == 0);
                way[0] = [self.at[0], self.at[1]];
            }
            let down = z - height * (1.0 - start.rise);
            let lift = back && z < self.hop_below;
            self.go(
                &way,
                z + if lift { self.hop } else { 0.0 },
                down,
                index == 0,
            );
            if back {
                self.push(self.at, self.retraction, self.retraction_speed, index == 0);
            }
            self.print(&step.path, z, height, index == 0, covered);
        }
        Layer {
            from,
            acts: std::mem::take(&mut self.acts),
        }
    }

    fn push(&mut self, to: [f64; 3], e: f64, speed: f64, first: bool) {
        self.acts.push(Act {
            to,
            e,
            speed,
            accel: self.pace.travel_accel(first),
            kind: gcode::Kind::Travel,
            fan: 0.0,
        });
        self.at = to;
    }

    /// Zieht das Filament zurück und streift die Düse dabei auf der letzten Bahn ab.
    fn pull(&mut self, first: bool) {
        let trail = std::mem::take(&mut self.trail);
        let mut left = self.wipe;
        let mut parts: Vec<(Spot, f64)> = Vec::new();
        for w in trail.windows(2) {
            let d = far(w[0], w[1]);
            if left <= 1e-3 {
                break;
            }
            if d > 1e-6 {
                let go = d.min(left);
                parts.push((along(w[0], w[1], go / d), go));
                left -= go;
            }
        }
        // Tempo so, dass das Filament mitkommt
        let per_mm = self.retraction / self.wipe.max(1e-9);
        let speed = (self.pace.travel * WIPING).min(self.retraction_speed / per_mm);
        let mut rest = self.retraction;
        for (to, go) in parts {
            rest -= go * per_mm;
            self.push([to[0], to[1], self.at[2]], -go * per_mm, speed, first);
        }
        if rest > 1e-6 {
            self.push(self.at, -rest, self.retraction_speed, first);
        }
    }

    /// Fährt leer, in der Höhe `top`, und endet auf der Höhe `down`.
    fn go(&mut self, way: &[Spot], top: f64, down: f64, first: bool) {
        let length: f64 = way.windows(2).map(|w| far(w[0], w[1])).sum();
        let (start, up) = (self.at[2], top - self.at[2]);
        // Auf einer kurzen Fahrt steigt die Düse bis zum Schluss, also steiler
        let ramp = (up / RISE).min(length);
        if up.abs() > 1e-6 && (up < 0.0 || length < up) {
            self.push(
                [self.at[0], self.at[1], top],
                0.0,
                self.pace.travel_z,
                first,
            );
        }
        let height = |gone: f64| start + up * (gone / ramp).clamp(0.0, 1.0);
        let climbs = (self.at[2] - top).abs() > 1e-6;
        let mut gone = 0.0;
        for w in way.windows(2) {
            let d = far(w[0], w[1]);
            if d < 1e-6 {
                continue;
            }
            if climbs && gone < ramp && gone + d > ramp {
                let p = along(w[0], w[1], (ramp - gone) / d);
                self.push([p[0], p[1], top], 0.0, self.pace.travel, first);
            }
            gone += d;
            let z = if climbs { height(gone) } else { top };
            self.push([w[1][0], w[1][1], z], 0.0, self.pace.travel, first);
        }
        if (self.at[2] - down).abs() > 1e-6 {
            self.push(
                [self.at[0], self.at[1], down],
                0.0,
                self.pace.travel_z,
                first,
            );
        }
    }

    fn print(&mut self, path: &Path, z: f64, height: f64, first: bool, covered: bool) {
        let b = &path.beads;
        let wall = matches!(path.kind, Kind::OuterWall | Kind::InnerWall);
        let closed = wall && far(b[0].at, b[b.len() - 1].at) < b[0].width;
        let length: f64 = b.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
        let mut at = Where {
            first,
            z,
            covered,
            around: if closed { length } else { 0.0 },
            over: 0,
        };
        let bridge = path.kind == Kind::Bridge;
        let accel = self.pace.accel(path.kind, first);
        let mut a: &Bead = &b[0];
        for b in &b[1..] {
            let d = far(a.at, b.at);
            if d < TINY {
                continue;
            }
            at.over = a.over;
            // Die Breite ist der Abstand zur Nachbarbahn, der Platz wird ganz gefüllt
            let flow = (a.flow + b.flow) / 2.0;
            let area = match path.kind {
                Kind::InnerBridge => self.thread * self.bridge * flow,
                Kind::Bridge => a.width * height * self.bridge * flow,
                _ => (a.width + b.width) / 2.0 * height * flow,
            };
            let hot = bridge || a.over >= self.over_fan.1;
            let to = [b.at[0], b.at[1], z - height * (1.0 - b.rise)];
            self.acts.push(Act {
                to,
                e: area * d * self.feed,
                speed: self.pace.speed(path.kind, &at, area),
                accel,
                kind: label(path.kind),
                fan: if hot { self.over_fan.0 } else { 0.0 },
            });
            self.at = to;
            a = b;
        }
        // Ein Ring wird über seinen Anfang abgestreift, das glättet die Naht
        let spots = b.iter().map(|b| b.at);
        self.trail = if closed {
            spots.collect()
        } else {
            spots.rev().collect()
        };
        self.trail.insert(0, [self.at[0], self.at[1]]);
    }
}
