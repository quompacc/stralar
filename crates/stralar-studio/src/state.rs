//! Der Zustand des Programms, ohne alles, was mit Zeichnen zu tun hat.

use crate::camera::{Camera, Side};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use stralar_data::{
    FilamentLibrary, Place, Plate, Printer, Process, Settings, printers, processes,
};
use stralar_engine::{Cancel, Error, Job, Sliced, Slot, find_engine, slice};
use stralar_gcode::Kind;
use stralar_mesh::{Bounds, Part, load_stl};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Prepare,
    Preview,
    /// Filament für einen Platz wählen.
    Filament(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Move,
    Turn,
    Size,
}

pub enum Work {
    Idle,
    Running {
        cancel: Cancel,
        answer: Receiver<Result<Sliced, Error>>,
    },
    Failed(String),
}

/// Eine Aufgabe an das Fenster, die im Hintergrund läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Open,
    Save,
}

pub struct State {
    pub page: Page,
    pub expert: bool,
    pub printer: &'static Printer,
    pub plate: Plate,
    pub process: &'static Process,
    pub settings: Settings,
    /// Die Werte vor dem Zurücksetzen, falls es ein Versehen war.
    pub before_reset: Option<Settings>,
    pub slots: Vec<Slot>,
    pub model_slot: usize,
    pub parts: Vec<Part>,
    pub selected: Option<usize>,
    pub tool: Tool,
    pub camera: Camera,
    pub work: Work,
    pub sliced: Option<Arc<Sliced>>,
    /// Angezeigte Schicht und der Anteil darin.
    pub layer: usize,
    pub within: f32,
    pub hidden: Vec<Kind>,
    /// Reiter der Profi-Ansicht, 0 ist Drucker und Material.
    pub tab: usize,
    pub search: String,
    pub filament_search: String,
    pub material: Option<String>,
    pub candidate: Option<usize>,
    pub message: Option<String>,
    pub ask: Option<Ask>,
    /// Breite zu Höhe der 3D-Ansicht.
    pub aspect: f32,
    /// Wird bei jeder Änderung an den Teilen erhöht.
    pub parts_version: u64,
}

const COLORS: [[u8; 3]; 4] = [
    [110, 168, 255],
    [242, 242, 239],
    [38, 41, 48],
    [226, 92, 60],
];

impl State {
    pub fn new() -> Self {
        let printer = printers()
            .iter()
            .find(|p| p.id == "bbl-x1-carbon-0.4")
            .unwrap_or(&printers()[0]);
        let process = default_process(printer);
        let lib = FilamentLibrary::get();
        let slots = ["PLA", "PETG", "PLA", "PLA"]
            .iter()
            .zip(COLORS)
            .map(|(name, color)| Slot {
                filament: lib.find("Generic", name).unwrap_or(0),
                color,
            })
            .collect();
        let mut s = Self {
            page: Page::Prepare,
            expert: false,
            printer,
            plate: Plate::Textured,
            process,
            settings: Settings::new(process),
            before_reset: None,
            slots,
            model_slot: 0,
            parts: Vec::new(),
            selected: None,
            tool: Tool::Move,
            camera: Camera {
                yaw: 0.0,
                pitch: 0.0,
                distance: 1.0,
                target: [0.0; 3],
            },
            work: Work::Idle,
            sliced: None,
            layer: 0,
            within: 1.0,
            hidden: vec![Kind::Travel],
            tab: 0,
            search: String::new(),
            filament_search: String::new(),
            material: None,
            candidate: None,
            message: None,
            ask: None,
            aspect: 1.3,
            parts_version: 0,
        };
        s.look(Side::Free);
        s
    }

    /// Jede Änderung macht eine fertige Berechnung ungültig.
    pub fn changed(&mut self) {
        self.sliced = None;
        self.message = None;
        if let Work::Running { cancel, .. } = &self.work {
            cancel.cancel();
        }
        self.work = Work::Idle;
    }

    pub fn parts_changed(&mut self) {
        self.parts_version += 1;
        self.changed();
    }

    // ---- Drucker und Profil -------------------------------------------------

    pub fn set_printer(&mut self, printer: &'static Printer) {
        if printer.id == self.printer.id {
            return;
        }
        let old = [self.printer.bed_size.x / 2.0, self.printer.bed_size.y / 2.0];
        self.printer = printer;
        let near = compatible(printer)
            .into_iter()
            .find(|p| p.short_name() == self.process.short_name())
            .unwrap_or_else(|| default_process(printer));
        self.set_process(near);
        for p in &mut self.parts {
            p.at = [
                p.at[0] - old[0] + printer.bed_size.x / 2.0,
                p.at[1] - old[1] + printer.bed_size.y / 2.0,
            ];
        }
        self.look(Side::Free);
        self.parts_changed();
    }

    pub fn set_process(&mut self, process: &'static Process) {
        self.process = process;
        self.before_reset = None;
        self.settings.set_process(process);
        self.changed();
    }

    pub fn reset_or_bring_back(&mut self) {
        if self.settings.changes() > 0 {
            self.before_reset = Some(self.settings.clone());
            self.settings.reset_all();
        } else if let Some(old) = self.before_reset.take() {
            self.settings = old;
        }
        self.changed();
    }

    pub fn set(&mut self, place: Place, key: &str, value: Value) {
        self.settings.set(place, key, value);
        self.changed();
    }

    /// Schnell, Normal, Fein: Druckprofile um das übliche herum.
    pub fn qualities(&self) -> [&'static Process; 3] {
        let normal = default_process(self.printer);
        let all = compatible(self.printer);
        let near = |k: f64| {
            let want = normal.layer_height() * k;
            all.iter()
                .copied()
                .filter(|p| {
                    if k > 1.0 {
                        p.layer_height() > normal.layer_height()
                    } else {
                        p.layer_height() < normal.layer_height()
                    }
                })
                .min_by(|a, b| {
                    let rank = |p: &Process| {
                        (p.layer_height() - want).abs()
                            + if p.name.contains("Strength") || p.name.contains("High") {
                                0.001
                            } else {
                                0.0
                            }
                    };
                    rank(a).total_cmp(&rank(b))
                })
                .unwrap_or(normal)
        };
        [near(1.4), normal, near(0.6)]
    }

    pub fn quality(&self) -> Option<usize> {
        let q = self.qualities();
        [1, 0, 2].into_iter().find(|i| q[*i].id == self.process.id)
    }

    /// Leicht, Normal, Stark: Wände und Füllung.
    pub fn strength(&self) -> Option<usize> {
        let walls = self.settings.is_changed(Place::Process, "wallCount");
        let fill = self.settings.is_changed(Place::Process, "infillDensity");
        if !walls && !fill {
            return Some(1);
        }
        let now = (
            self.settings.number(Place::Process, "wallCount"),
            self.settings.number(Place::Process, "infillDensity"),
        );
        [0, 2].into_iter().find(|i| {
            let (w, f) = self.strength_values(*i);
            now.0 == w as f64 && (now.1 - f).abs() < 1e-6
        })
    }

    fn strength_values(&self, level: usize) -> (i64, f64) {
        let walls = self
            .process
            .values
            .get("wallCount")
            .and_then(Value::as_i64)
            .unwrap_or(2);
        if level == 0 {
            (walls.min(2), 0.08)
        } else {
            (walls + 2, 0.3)
        }
    }

    pub fn set_strength(&mut self, level: usize) {
        if level == 1 {
            self.settings.reset(Place::Process, "wallCount");
            self.settings.reset(Place::Process, "infillDensity");
        } else {
            let (walls, fill) = self.strength_values(level);
            self.settings.set(Place::Process, "wallCount", json!(walls));
            self.settings
                .set(Place::Process, "infillDensity", json!(fill));
        }
        self.changed();
    }

    // ---- Teile ----------------------------------------------------------------

    pub fn load(&mut self, path: PathBuf) {
        let name = path
            .file_stem()
            .map_or_else(|| "Teil".into(), |s| s.to_string_lossy().into_owned());
        let result = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| load_stl(&b).map_err(|e| e.to_string()));
        match result {
            Ok(mesh) => self.add(Part::new(name, mesh)),
            Err(e) => self.message = Some(format!("{name}: {e}")),
        }
    }

    pub fn add(&mut self, mut part: Part) {
        part.at = self.free_place(part.size());
        self.parts.push(part);
        self.selected = Some(self.parts.len() - 1);
        self.page = Page::Prepare;
        if self.parts.len() == 1 {
            self.look_at_parts();
        }
        self.parts_changed();
    }

    /// Ein freier Platz, möglichst nah an der Mitte.
    fn free_place(&self, size: [f32; 3]) -> [f32; 2] {
        let bed = &self.printer.bed_size;
        let mid = [bed.x / 2.0, bed.y / 2.0];
        let half = [size[0] / 2.0 + 4.0, size[1] / 2.0 + 4.0];
        let free = |at: [f32; 2]| {
            self.parts.iter().all(|p| {
                let b = p.bounds();
                at[0] + half[0] < b.min[0]
                    || at[0] - half[0] > b.max[0]
                    || at[1] + half[1] < b.min[1]
                    || at[1] - half[1] > b.max[1]
            })
        };
        let mut best: Option<([f32; 2], f32)> = None;
        let mut y = half[1];
        while y <= bed.y - half[1] {
            let mut x = half[0];
            while x <= bed.x - half[0] {
                let d = (x - mid[0]).hypot(y - mid[1]);
                if best.is_none_or(|b| d < b.1) && free([x, y]) {
                    best = Some(([x, y], d));
                }
                x += 5.0;
            }
            y += 5.0;
        }
        if free(mid) {
            mid
        } else {
            best.map_or(mid, |b| b.0)
        }
    }

    pub fn remove(&mut self, i: usize) {
        self.parts.remove(i);
        self.selected = None;
        self.parts_changed();
    }

    pub fn copy(&mut self, i: usize) {
        let part = self.parts[i].clone();
        self.add(part);
    }

    pub fn edit(&mut self, i: usize, f: impl FnOnce(&mut Part)) {
        f(&mut self.parts[i]);
        self.parts_changed();
    }

    pub fn on_plate(&self, p: &Part) -> bool {
        let (b, bed) = (p.bounds(), &self.printer.bed_size);
        b.min[0] >= 0.0
            && b.min[1] >= 0.0
            && b.max[0] <= bed.x
            && b.max[1] <= bed.y
            && b.max[2] <= bed.z
    }

    // ---- Blick ------------------------------------------------------------------

    pub fn look(&mut self, side: Side) {
        let bed = &self.printer.bed_size;
        let top = self
            .parts
            .iter()
            .map(|p| p.bounds().max[2])
            .fold(20.0, f32::max);
        self.camera = Camera::fit(side, [0.0; 3], [bed.x, bed.y, top], self.aspect);
    }

    /// Rückt die Teile ins Bild, nicht die ganze Platte.
    pub fn look_at_parts(&mut self) {
        if self.parts.is_empty() {
            return self.look(Side::Free);
        }
        let b = Bounds::of(
            self.parts
                .iter()
                .flat_map(|p| [p.bounds().min, p.bounds().max]),
        );
        let pad = 0.35 * (b.max[0] - b.min[0]).max(b.max[1] - b.min[1]).max(20.0);
        self.camera = Camera::fit(
            Side::Free,
            [b.min[0] - pad, b.min[1] - pad, 0.0],
            [b.max[0] + pad, b.max[1] + pad, b.max[2]],
            self.aspect,
        );
    }

    // ---- Berechnen ----------------------------------------------------------------

    pub fn job(&self) -> Job {
        Job {
            printer: self.printer,
            plate: self.plate,
            process: self.process,
            settings: self.settings.clone(),
            slots: self.slots.clone(),
            model_slot: self.model_slot,
            parts: self.parts.clone(),
        }
    }

    pub fn start(&mut self, wake: impl Fn() + Send + 'static) {
        let job = self.job();
        if let Some(reason) = job.obstacle() {
            self.work = Work::Failed(reason);
            return;
        }
        let cancel = Cancel::default();
        let (send, answer) = channel();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let _ = send.send(slice(find_engine().as_deref(), &job, &stop));
            wake();
        });
        self.work = Work::Running { cancel, answer };
    }

    /// Holt ein fertiges Ergebnis ab. `true`, wenn sich etwas tat.
    pub fn collect(&mut self) -> bool {
        let Work::Running { answer, .. } = &self.work else {
            return false;
        };
        let Ok(result) = answer.try_recv() else {
            return false;
        };
        self.work = Work::Idle;
        match result {
            Ok(s) => {
                self.layer = s.program.layers.len().saturating_sub(1);
                self.within = 1.0;
                self.sliced = Some(Arc::new(s));
                self.page = Page::Preview;
            }
            Err(Error::Cancelled) => {}
            Err(e) => self.work = Work::Failed(e.to_string()),
        }
        true
    }

    // ---- Sichern ----------------------------------------------------------------------

    pub fn export(&self) -> Value {
        let lib = FilamentLibrary::get();
        json!({
            "drucker": self.printer.id, "platte": self.plate.id(), "profil": self.process.id,
            "profi": self.expert, "platz": self.model_slot, "werte": self.settings.export(),
            "plaetze": self.slots.iter().map(|s| {
                let f = &lib.filaments[s.filament];
                json!({ "hersteller": f.vendor, "name": f.name, "farbe": s.color })
            }).collect::<Vec<_>>(),
        })
    }

    pub fn import(&mut self, v: &Value) {
        if let Some(p) = printers().iter().find(|p| v["drucker"] == p.id.as_str()) {
            self.printer = p;
            self.process = default_process(p);
        }
        if let Some(p) = compatible(self.printer)
            .into_iter()
            .find(|p| v["profil"] == p.id.as_str())
        {
            self.process = p;
        }
        self.settings = Settings::new(self.process);
        self.settings.import(&v["werte"]);
        if let Some(p) = Plate::ALL.into_iter().find(|p| v["platte"] == p.id()) {
            self.plate = p;
        }
        self.expert = v["profi"].as_bool().unwrap_or(false);
        let lib = FilamentLibrary::get();
        for (slot, s) in self
            .slots
            .iter_mut()
            .zip(v["plaetze"].as_array().into_iter().flatten())
        {
            if let Some(f) = lib.find(
                s["hersteller"].as_str().unwrap_or(""),
                s["name"].as_str().unwrap_or(""),
            ) {
                slot.filament = f;
            }
            for (c, n) in slot
                .color
                .iter_mut()
                .zip(s["farbe"].as_array().into_iter().flatten())
            {
                *c = n.as_u64().unwrap_or(128).min(255) as u8;
            }
        }
        self.model_slot = v["platz"]
            .as_u64()
            .map_or(0, |n| (n as usize).min(self.slots.len() - 1));
        self.look(Side::Free);
    }
}

pub fn compatible(printer: &Printer) -> Vec<&'static Process> {
    let mut all: Vec<_> = processes()
        .iter()
        .filter(|p| p.printers.contains(&printer.id))
        .collect();
    all.sort_by(|a, b| {
        a.layer_height()
            .total_cmp(&b.layer_height())
            .then_with(|| a.name.cmp(&b.name))
    });
    all
}

fn default_process(printer: &Printer) -> &'static Process {
    let all = compatible(printer);
    all.iter()
        .find(|p| Some(&p.id) == printer.default_process_id.as_ref())
        .or_else(|| all.iter().find(|p| p.name.contains("Standard")))
        .or(all.first())
        .expect("every printer has a profile (tested)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_and_strength_do_what_they_say() {
        let mut s = State::new();
        assert_eq!((s.quality(), s.strength()), (Some(1), Some(1)));
        let [fast, normal, fine] = s.qualities();
        assert!(
            fast.layer_height() > normal.layer_height()
                && fine.layer_height() < normal.layer_height()
        );
        s.set_process(fine);
        assert_eq!(s.quality(), Some(2));
        for level in [0, 2, 1] {
            s.set_strength(level);
            assert_eq!(s.strength(), Some(level));
        }
        s.set(Place::Process, "infillDensity", json!(0.42));
        assert_eq!(s.strength(), None);
        s.reset_or_bring_back();
        assert_eq!(s.settings.changes(), 0);
        s.reset_or_bring_back();
        assert_eq!(s.settings.number(Place::Process, "infillDensity"), 0.42);
    }

    #[test]
    fn switching_the_printer_switches_everything_that_belongs_to_it() {
        let mut s = State::new();
        for p in printers() {
            s.set_printer(p);
            assert!(s.process.printers.contains(&p.id), "{}", p.id);
            assert_eq!(s.job().printer.start_gcode(), p.start_gcode());
        }
    }

    #[test]
    fn the_state_survives_saving() {
        let mut s = State::new();
        s.set_printer(printers().iter().find(|p| p.id == "bbl-p1s-0.4").unwrap());
        s.set(Place::Support, "enabled", json!(true));
        s.expert = true;
        s.model_slot = 1;
        let mut t = State::new();
        t.import(&s.export());
        assert_eq!(t.export(), s.export());
        t.import(&json!({"drucker": 5, "plaetze": "x"}));
    }
}
