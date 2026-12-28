//! Ergebnis einer Berechnung: Zeit, Verbrauch und Prüfung.

use crate::change::{flush_length, flushes_itself};
use crate::job::Job;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use stralar_gcode::{Limits, Machine, Problem, Program, check, read, rewrite_progress, time};

#[derive(Debug)]
pub enum Error {
    Cancelled,
    /// Der Druck ist so nicht möglich.
    Obstacle(String),
    /// Ein Ablauf des Druckers ließ sich nicht ausfüllen.
    Engine(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Abgebrochen"),
            Error::Obstacle(t) => f.write_str(t),
            Error::Engine(t) => write!(f, "Berechnung gescheitert: {t}"),
        }
    }
}

impl std::error::Error for Error {}

/// Verbindet eine laufende Berechnung mit dem, der auf sie wartet.
#[derive(Clone)]
pub struct Progress(Arc<Shared>);

struct Shared {
    cancelled: AtomicBool,
    percent: AtomicU32,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Progress {
    /// `changed` wird bei jedem weiteren Prozent gerufen, aus irgendeinem Thread.
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            cancelled: AtomicBool::new(false),
            percent: AtomicU32::new(0),
            changed: Box::new(changed),
        }))
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// Geschafft in Prozent. Geht nie zurück.
    pub fn percent(&self) -> u32 {
        self.0.percent.load(Ordering::Relaxed)
    }

    pub(crate) fn tell(&self, share: f64) {
        let now = (share.clamp(0.0, 1.0) * 100.0) as u32;
        if self.0.percent.fetch_max(now, Ordering::Relaxed) < now {
            (self.0.changed)();
        }
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::new(|| ())
    }
}

/// Verbrauch eines Materialplatzes.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub slot: usize,
    pub millimetres: f64,
    pub grams: Option<f64>,
    pub price: Option<f64>,
}

/// Ein fertig gerechneter Druck.
#[derive(Debug)]
pub struct Sliced {
    pub gcode: String,
    pub program: Program,
    /// Druckzeit ohne Aufheizen und die übrigen Abläufe davor und danach.
    pub seconds: f64,
    pub usage: Vec<Usage>,
    /// So oft fängt der Druck unten an. Mehr als 1 heißt: Teil für Teil.
    pub turns: usize,
    /// Leer heißt: darf gedruckt werden.
    pub problems: Vec<Problem>,
}

/// Rechnet die Zeit aus, trägt den Fortschritt ein und prüft das Ergebnis. `tools` sagt,
/// welcher Platz zu welchem Werkzeug in der Datei gehört, `tell` bekommt den Fortschritt.
pub(crate) fn finish(job: &Job, raw: &str, tools: &[usize], tell: &dyn Fn(f64)) -> Sliced {
    let machine = machine(job);
    let mut program = read(raw);
    tell(0.2);
    let seconds = time(&mut program, &machine);
    tell(0.35);
    let gcode = rewrite_progress(raw, &program, seconds);
    tell(0.5);
    // Die neuen Zeilen verschieben alle dahinter
    let mut program = read(&gcode);
    tell(0.7);
    time(&mut program, &machine);
    tell(0.85);
    let problems = check(&gcode, &program, &limits(job));
    let usage = usage(job, &program, tools);
    Sliced {
        gcode,
        program,
        seconds,
        usage,
        turns: 1,
        problems,
    }
}

pub(crate) fn machine(job: &Job) -> Machine {
    let m = &job.printer.motion;
    Machine {
        speed: [m.speed_xy, m.speed_z, m.speed_e],
        accel: [m.accel_xy, m.accel_z, m.accel_e],
        jerk: [m.jerk_xy, m.jerk_z, m.jerk_e],
        change: job.printer.exchange.seconds,
    }
}

fn limits(job: &Job) -> Limits {
    let bed = &job.printer.bed_size;
    Limits {
        printer: job.printer.name.clone(),
        bed: [bed.x, bed.y, bed.z],
        excluded: job.printer.bed_exclude_area.clone(),
        head: [job.printer.clearance.radius, job.printer.clearance.rods],
        needs_home: true,
    }
}

fn usage(job: &Job, program: &Program, tools: &[usize]) -> Vec<Usage> {
    let mut used = vec![0.0f64; tools.len()];
    for m in &program.moves[program.body.clone()] {
        if let Some(u) = used.get_mut(usize::from(m.tool)) {
            *u += f64::from(m.extruded);
        }
    }
    if flushes_itself(job.printer) {
        let body = &program.moves[program.body.clone()];
        for w in body.windows(2).filter(|w| w[0].tool != w[1].tool) {
            let [from, to] = [0, 1].map(|i| usize::from(w[i].tool));
            if let (Some(a), Some(b)) = (tools.get(from), tools.get(to)) {
                used[to] += flush_length(job, *a, *b);
            }
        }
    }
    tools
        .iter()
        .zip(used)
        .filter(|(_, mm)| *mm > 0.0)
        .map(|(slot, mm)| {
            let v = job.slots[*slot].filament().for_printer(&job.printer.id);
            let area = v.map_or(2.405, |v| {
                v.filament_diameter.powi(2) * std::f64::consts::FRAC_PI_4
            });
            let grams = v
                .and_then(|v| v.density)
                .filter(|d| *d > 0.0)
                .map(|d| mm.max(0.0) * area * d / 1000.0);
            let price = grams
                .zip(v.and_then(|v| v.price).filter(|p| *p > 0.0))
                .map(|(g, p)| g * p / 1000.0);
            Usage {
                slot: *slot,
                millimetres: mm.max(0.0),
                grams,
                price,
            }
        })
        .collect()
}
