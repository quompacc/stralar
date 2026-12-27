use crate::change::{flush_length, flushes_itself};
use crate::job::{Job, tool_order};
use crate::own::slice_own;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use stralar_data::Place::Process;
use stralar_gcode::{Limits, Machine, Problem, Program, check, read, rewrite_progress, time};
use stralar_mesh::{Triangle, write_stl};

#[derive(Debug)]
pub enum Error {
    NoEngine,
    Cancelled,
    /// Der Druck ist so nicht möglich.
    Obstacle(String),
    /// Der Kern ist gescheitert.
    Engine(String),
    Files(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoEngine => f.write_str("Der Rechenkern fehlt"),
            Error::Cancelled => f.write_str("Abgebrochen"),
            Error::Obstacle(t) => f.write_str(t),
            Error::Engine(t) => write!(f, "Berechnung gescheitert: {t}"),
            Error::Files(e) => write!(f, "Datei nicht lesbar: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Files(e)
    }
}

/// Bricht eine laufende Berechnung ab.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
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
    /// Leer heißt: darf gedruckt werden.
    pub problems: Vec<Problem>,
}

/// Der alte Kern: neben dem Programm oder im Ordner `kern-alt` darüber.
pub fn find_engine() -> Option<PathBuf> {
    let name = format!("stralar-engine{}", std::env::consts::EXE_SUFFIX);
    if let Some(p) = std::env::var_os("STRALAR_ENGINE").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    let exe = std::env::current_exe().ok()?;
    let mut dirs = exe.ancestors().skip(1);
    let beside = dirs.next()?.join(&name);
    if beside.is_file() {
        return Some(beside);
    }
    // Beim Entwickeln liegt das Programm tief im Ordner `target`
    dirs.take(7)
        .map(|d| d.join("kern-alt").join(&name))
        .find(|p| p.is_file())
}

/// Ein eigener Ordner, der wieder verschwindet.
struct Workdir(PathBuf);

impl Workdir {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let base =
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        // Große Drucke passen nicht in den Arbeitsspeicher-Ordner
        let base = if cfg!(target_os = "linux") {
            cache().unwrap_or(base)
        } else {
            std::env::temp_dir()
        };
        let dir = base.join(format!("stralar-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

fn cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    Some(base.join("stralar-studio"))
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Rechnet einen Druck. Läuft im Hintergrund, darf also dauern.
pub fn slice(engine: Option<&Path>, job: &Job, cancel: &Cancel) -> Result<Sliced, Error> {
    if let Some(reason) = job.obstacle() {
        return Err(Error::Obstacle(reason));
    }
    // Der alte Kern schreibt für einen Wechsel nur `T1`, ohne Schneiden und Spülen
    if tool_order(job.model_slot, &job.settings, job.slots.len()).len() > 1 {
        return match missing(job) {
            Some(what) => Err(Error::Obstacle(format!(
                "Mit mehreren Materialien geht „{what}“ noch nicht"
            ))),
            None => slice_own(job, cancel),
        };
    }
    let engine = engine.ok_or(Error::NoEngine)?;
    let dir = Workdir::new()?;
    let triangles: Vec<Triangle> = job.parts.iter().flat_map(|p| p.placed()).collect();
    let model = dir.0.join("teile.stl");
    std::fs::write(&model, write_stl(&triangles))?;
    drop(triangles);
    let order = job
        .to_json(&model.to_string_lossy(), &dir.0.to_string_lossy())
        .map_err(Error::Obstacle)?;
    let file = dir.0.join("auftrag.json");
    std::fs::write(&file, order.to_string())?;
    let log = std::fs::File::create(dir.0.join("meldungen.txt"))?;
    let mut child = Command::new(engine)
        .arg("--job")
        .arg(&file)
        .current_dir(&dir.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        let text = std::fs::read_to_string(dir.0.join("meldungen.txt")).unwrap_or_default();
        let last = text
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("ohne Meldung");
        return Err(Error::Engine(last.chars().take(200).collect()));
    }
    let raw = std::fs::read_to_string(dir.0.join("druck.gcode"))?;
    let order = tool_order(job.model_slot, &job.settings, job.slots.len());
    Ok(finish(job, &raw, &order))
}

/// Eine eingeschaltete Einstellung, die der neue Kern noch nicht beherrscht.
fn missing(job: &Job) -> Option<&'static str> {
    let s = &job.settings;
    let text = |key: &str| s.get(Process, key).as_str().unwrap_or("");
    let pattern = text("sparseInfillPattern");
    [
        (
            s.is_on(Process, "adaptiveLayerHeight"),
            "Adaptive Schichthöhe",
        ),
        (text("ironingType") != "no_ironing", "Glätten"),
        (text("fuzzySkin") != "none", "Raue Oberfläche"),
        (
            s.is_on(Process, "enableCircleCompensation"),
            "Runde Löcher ausgleichen",
        ),
        (s.is_on(Process, "onlyOneWallTop"), "Oben nur eine Wand"),
        (
            s.is_on(Process, "infillCombination"),
            "Schichten zusammenfassen",
        ),
        (pattern == "locked-zag", "Locked-zag"),
        (pattern == "crosshatch", "Crosshatch"),
        (s.is_on(Process, "spiralMode"), "Vase"),
    ]
    .into_iter()
    .find_map(|(on, name)| on.then_some(name))
}

/// Rechnet die Zeit aus, trägt den Fortschritt ein und prüft das Ergebnis. `tools` sagt,
/// welcher Platz zu welchem Werkzeug in der Datei gehört.
pub(crate) fn finish(job: &Job, raw: &str, tools: &[usize]) -> Sliced {
    let machine = machine(job);
    let mut program = read(raw);
    let seconds = time(&mut program, &machine);
    let gcode = rewrite_progress(raw, &program, seconds);
    // Die neuen Zeilen verschieben alle dahinter
    let mut program = read(&gcode);
    time(&mut program, &machine);
    let problems = check(&gcode, &program, &limits(job));
    let usage = usage(job, &program, tools);
    Sliced {
        gcode,
        program,
        seconds,
        usage,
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
