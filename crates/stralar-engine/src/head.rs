//! Der Druckkopf: macht aus den Wegen des Kerns Bewegungen mit Tempo und Filament.

use crate::Job;
use crate::change::LIFT;
use crate::pace::{Pace, Where};
use crate::values::variant;
use stralar_core::{Bead, Kind, Path, Spot, Step};
use stralar_data::{Place::Process, Variant};
use stralar_gcode::{self as gcode, Act};

/// Steigung beim Abheben: Die Düse fährt dabei schon los.
const RISE: f64 = 0.0524;
/// Beim Abstreifen fährt sie höchstens mit diesem Anteil des Leerfahrttempos.
const WIPING: f64 = 0.8;

/// So viele Millimeter streift sie ab, bevor es zum Wechsel oder vom Turm weg geht. Dort ist
/// das Material frisch oder die Fahrt lang, und sonst bleibt ein Faden hängen.
const LONG_WIPE: f64 = 5.0;

/// Kürzere Stücke einer Bahn bremsen nur. Sie gehen im nächsten auf.
const TINY: f64 = 0.01;

/// Der langsame Anfang nach einem Wechsel: So weit und mit diesem Anteil des Tempos.
const START: (f64, f64) = (70.0, 0.4);

/// Was ein Material in einer Schicht druckt, noch ohne Kühlung.
pub struct Section {
    /// Platz des Materials.
    pub tool: usize,
    /// Davor wird gewechselt.
    pub change: bool,
    /// Ort der Düse vor der ersten Bewegung.
    pub from: [f64; 3],
    pub acts: Vec<Act>,
}

/// Was vom Material abhängt.
struct Material {
    pace: Pace,
    retraction: f64,
    retraction_speed: f64,
    wipe: f64,
    hop: f64,
    hop_below: f64,
    /// Millimeter Filament je mm³ Bahn.
    feed: f64,
    /// Lüfter an Überhängen, und ab welcher Stufe.
    over_fan: (f64, u8),
}

pub struct Head<'a> {
    job: &'a Job,
    /// Je Platz, wenn er gebraucht wird.
    materials: Vec<Option<Material>>,
    tool: usize,
    now: Material,
    min_travel: f64,
    /// Auch innerhalb der Füllung zurückziehen.
    always: bool,
    bridge: f64,
    /// Querschnitt einer dicken Bahn über Füllung: so rund, wie sie aus der Düse kommt.
    thread: f64,
    /// Höhe über der Schicht auf dem Weg zum und am Turm.
    tower_hop: Option<f64>,
    /// So weit druckt frisches Material noch langsam.
    fresh: f64,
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
        Kind::Solid | Kind::Top | Kind::Ironing => gcode::Kind::Solid,
        Kind::Bridge | Kind::InnerBridge => gcode::Kind::Bridge,
        Kind::Support => gcode::Kind::Support,
        Kind::Interface => gcode::Kind::Interface,
        Kind::Tower | Kind::LooseTower => gcode::Kind::Tower,
    }
}

impl Material {
    fn new(job: &Job, f: &Variant) -> Self {
        let m = &job.printer.motion;
        let area = f.filament_diameter.powi(2) * std::f64::consts::FRAC_PI_4;
        let hop = f.hop.unwrap_or(m.hop);
        // Stufen wie in `Bead::over`
        let steps = [0.1, 0.25, 0.5, 0.75, 1.0];
        let from = steps.iter().filter(|s| **s <= f.overhang_from).count();
        Self {
            pace: Pace::new(job, f),
            retraction: f.retraction.unwrap_or(m.retraction),
            retraction_speed: f.retraction_speed.unwrap_or(m.retraction_speed),
            wipe: f.wipe.unwrap_or(m.wipe),
            hop,
            hop_below: m.hop_below.min(f64::from(job.printer.bed_size.z) - hop),
            feed: f.flow_ratio / area,
            over_fan: (f.overhang_fan_speed.unwrap_or(0.0), from.max(1) as u8),
        }
    }
}

impl<'a> Head<'a> {
    pub fn new(job: &'a Job, tool: usize) -> Self {
        let s = &job.settings;
        let lift = s.number(Process, "primeTowerLiftHeight");
        Self {
            job,
            now: Material::new(job, variant(job, tool)),
            materials: job.slots.iter().map(|_| None).collect(),
            tool,
            min_travel: job.printer.motion.min_travel,
            always: !s.is_on(Process, "reduceInfillRetraction"),
            bridge: s.number(Process, "bridgeFlow"),
            thread: f64::from(job.printer.nozzle_diameter).powi(2) * std::f64::consts::FRAC_PI_4,
            tower_hop: (lift >= 0.0).then_some(lift),
            fresh: 0.0,
            at: [0.0; 3],
            trail: Vec::new(),
            acts: Vec::new(),
        }
    }

    /// Länge und Tempo, mit denen das Filament vor der ersten Fahrt zurückgezogen wird.
    pub fn retraction(&self) -> (f64, f64) {
        (self.now.retraction, self.now.retraction_speed)
    }

    /// Nimmt das andere Material. Der Ablauf dazu steht in [`crate::change`].
    fn swap(&mut self, tool: usize) {
        let next = self.materials[tool].take();
        let next = next.unwrap_or_else(|| Material::new(self.job, variant(self.job, tool)));
        let old = std::mem::replace(&mut self.now, next);
        self.materials[self.tool] = Some(old);
        self.tool = tool;
        self.trail.clear();
        self.fresh = START.0;
    }

    /// Die Bewegungen einer Schicht, je Material ein Abschnitt.
    ///
    /// Die erste Schicht beginnt über ihrem ersten Punkt, mit zurückgezogenem Filament.
    /// Ebenso geht es nach jedem Wechsel weiter. Wo der fremde Ablauf davor aufhört, weiß
    /// hier niemand. Die Fahrt dorthin schreibt [`crate::own`].
    pub fn layer(&mut self, index: usize, z: f64, height: f64, steps: &[Step]) -> Vec<Section> {
        let first = index == 0;
        let mut out = vec![Section {
            tool: self.tool,
            change: false,
            from: self.at,
            acts: Vec::new(),
        }];
        let covered = steps
            .iter()
            .any(|s| matches!(s.path.kind, Kind::Solid | Kind::Top));
        let mut before = None;
        for (n, step) in steps.iter().enumerate() {
            let Some(start) = step.path.beads.first() else {
                continue;
            };
            let change = step.tool != self.tool;
            let arrived = change || first && n == 0;
            // So weit ist das Filament bei der Ankunft zurückgezogen
            let mut pulled = self.now.retraction;
            if arrived {
                let mut above = z + self.now.hop;
                if change {
                    // Der Ablauf des Druckers rechnet mit genau diesem Rückzug
                    pulled = self.job.printer.exchange.retraction;
                    self.pull(pulled, LONG_WIPE, first);
                    self.swap(step.tool);
                    above = z + LIFT;
                }
                self.at = [start.at[0], start.at[1], above];
                let last = out.last_mut().expect("starts with one");
                last.acts = std::mem::take(&mut self.acts);
                if change {
                    out.push(Section {
                        tool: self.tool,
                        change,
                        from: self.at,
                        acts: Vec::new(),
                    });
                } else {
                    last.from = self.at;
                }
            }
            let mut way = vec![[self.at[0], self.at[1]]];
            if !arrived {
                way.extend(&step.way);
            }
            let length: f64 = way.windows(2).map(|w| far(w[0], w[1])).sum();
            // Beim Schichtwechsel ist unter der Fahrt nichts, was etwas verdeckt
            let open = step.open || self.always || n == 0;
            let back = pulled > 0.0 && (arrived || open && length >= self.min_travel);
            if back && !arrived {
                let leaves = before.is_some_and(Kind::is_tower) && !step.path.kind.is_tower();
                let least = if leaves { LONG_WIPE } else { 0.0 };
                self.pull(pulled, least, first);
                way[0] = [self.at[0], self.at[1]];
            }
            let down = z - height * (1.0 - start.rise);
            let lift = back && z < self.now.hop_below;
            let tower = before.is_some_and(Kind::is_tower) || step.path.kind.is_tower();
            let hop = self.tower_hop.filter(|_| tower).unwrap_or(self.now.hop);
            // Eine steigende Wand geht ohne Umweg nach oben weiter
            let top = if lift { z + hop } else { down.max(self.at[2]) };
            self.go(&way, top, down, first);
            if back {
                self.push(self.at, pulled, self.now.retraction_speed, first);
            }
            self.print(&step.path, z, height, first, covered);
            before = Some(step.path.kind);
        }
        out.last_mut().expect("starts with one").acts = std::mem::take(&mut self.acts);
        out
    }

    fn push(&mut self, to: [f64; 3], e: f64, speed: f64, first: bool) {
        self.acts.push(Act {
            to,
            e,
            speed,
            accel: self.now.pace.travel_accel(first),
            kind: gcode::Kind::Travel,
            fan: 0.0,
        });
        self.at = to;
    }

    /// Zieht das Filament um `length` zurück und streift die Düse dabei auf der letzten Bahn
    /// ab, mindestens `least` weit, wenn das Material überhaupt abstreift.
    fn pull(&mut self, length: f64, least: f64, first: bool) {
        let trail = std::mem::take(&mut self.trail);
        let wipe = self.now.wipe;
        let mut left = if wipe > 0.0 { wipe.max(least) } else { 0.0 };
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
        let per_mm = self.now.retraction / self.now.wipe.max(1e-9);
        let speed = (self.now.pace.travel * WIPING).min(self.now.retraction_speed / per_mm);
        let mut rest = length;
        for (to, go) in parts {
            let back = (go * per_mm).min(rest);
            rest -= back;
            // Ist alles zurück, geht es trocken weiter
            let dry = go - back / per_mm;
            if dry > TINY && back > 1e-6 {
                let from = [self.at[0], self.at[1]];
                let mid = along(from, to, 1.0 - dry / go);
                self.push([mid[0], mid[1], self.at[2]], -back, speed, first);
                self.push([to[0], to[1], self.at[2]], 0.0, speed, first);
            } else {
                self.push([to[0], to[1], self.at[2]], -back, speed, first);
            }
        }
        if rest > 1e-6 {
            self.push(self.at, -rest, self.now.retraction_speed, first);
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
                self.now.pace.travel_z,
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
                self.push([p[0], p[1], top], 0.0, self.now.pace.travel, first);
            }
            gone += d;
            let z = if climbs { height(gone) } else { top };
            self.push([w[1][0], w[1][1], z], 0.0, self.now.pace.travel, first);
        }
        if (self.at[2] - down).abs() > 1e-6 {
            self.push(
                [self.at[0], self.at[1], down],
                0.0,
                self.now.pace.travel_z,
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
        let accel = self.now.pace.accel(path.kind, first);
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
            let hot = bridge || a.over >= self.now.over_fan.1;
            let to = [b.at[0], b.at[1], z - height * (1.0 - b.rise)];
            let eager = if self.fresh > 0.0 { START.1 } else { 1.0 };
            self.fresh -= d;
            self.acts.push(Act {
                to,
                e: area * d * self.now.feed,
                speed: self.now.pace.speed(path.kind, &at, area) * eager,
                accel,
                kind: label(path.kind),
                fan: if hot { self.now.over_fan.0 } else { 0.0 },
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
