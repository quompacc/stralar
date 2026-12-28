//! Der Zustand des Programms, ohne alles, was mit Zeichnen zu tun hat.

use crate::camera::{Camera, Side};
use crate::compose::Lettering;
use crate::cutting::{Bond, Keep};
use crate::device::Device;
use crate::parts::History;
use crate::shelf::{Pick, Shelf};
use crate::tower::Tower;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use stralar_data::{
    FilamentLibrary, Place, Plate, Printer, Process, Settings, printers, processes,
};
use stralar_engine::{Error, Job, Progress, Sliced, Slot, slice};
use stralar_gcode::Kind;
use stralar_mesh::{Bounds, Coat, Join, Mark, Part, Point};
use stralar_printer::Tray;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Prepare,
    Preview,
    /// Filament für einen Platz wählen.
    Filament(usize),
    /// Der verbundene Drucker.
    Device,
}

impl Page {
    /// Seiten ohne die 3D-Ansicht.
    pub fn is_flat(self) -> bool {
        matches!(self, Page::Filament(_) | Page::Device)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Move,
    Turn,
    Size,
    Mirror,
    Cut,
    Measure,
    Paint(Coat),
    Join,
    Text,
}

/// Wie viel ein Klick beim Malen erfasst. Ganze Teile gibt es nur bei Farben.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Brush,
    Face,
    Part,
}

pub enum Work {
    Idle,
    Running {
        progress: Progress,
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
    /// Was der Drucker zu jedem Platz gemeldet hat, leer ohne Drucker.
    pub stock: Vec<Tray>,
    pub model_slot: usize,
    pub parts: Vec<Part>,
    pub selected: Option<usize>,
    pub tool: Tool,
    pub history: History,
    /// Winkel, um den das Werkzeug „Drehen“ dreht.
    pub turn_by: f32,
    /// Achse und Stelle des Schnitts ab der unteren Kante des Teils, `None` ist die Mitte.
    pub cut_axis: usize,
    pub cut_at: Option<f32>,
    pub cut_keep: Keep,
    pub bond: Bond,
    pub tower: Tower,
    /// Was der Pinsel aufträgt, `None` wischt weg.
    pub brush: Option<Mark>,
    /// Durchmesser in mm.
    pub brush_size: f32,
    pub brush_way: Way,
    /// Materialplatz beim Malen mit Farben, `None` wischt weg.
    pub ink: Option<u8>,
    /// Womit und wie das ausgewählte Teil verrechnet wird.
    pub partner: Option<usize>,
    pub join_how: Join,
    pub lettering: Lettering,
    /// Angeklickte Punkte beim Messen, höchstens zwei.
    pub measured: Vec<Point>,
    pub camera: Camera,
    pub work: Work,
    pub sliced: Option<Arc<Sliced>>,
    /// Angezeigte Schicht und der Anteil darin.
    pub layer: usize,
    pub within: f32,
    pub hidden: Vec<Kind>,
    /// Die Vorschau zeigt Materialien statt der Art der Bahnen.
    pub by_material: bool,
    /// Reiter der Profi-Ansicht, 0 ist Drucker und Material.
    pub tab: usize,
    pub search: String,
    pub filament_search: String,
    pub material: Option<String>,
    pub candidate: Option<Pick>,
    pub shelf: Shelf,
    pub device: Device,
    /// Die Verbindung zur anderen Art von Drucker.
    pub parked: Device,
    pub message: Option<String>,
    pub ask: Option<Ask>,
    /// Breite zu Höhe der 3D-Ansicht.
    pub aspect: f32,
    /// Wird bei jeder Änderung an den Teilen erhöht.
    pub parts_version: u64,
    /// Ebenso bei jeder Änderung an der Bemalung.
    pub paint_version: u64,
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
                own: None,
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
            stock: Vec::new(),
            model_slot: 0,
            parts: Vec::new(),
            selected: None,
            tool: Tool::Move,
            history: History::default(),
            turn_by: 90.0,
            cut_axis: 2,
            cut_at: None,
            cut_keep: Keep::Both,
            bond: Bond::default(),
            tower: Tower::default(),
            brush: Some(Mark::Here),
            brush_size: 6.0,
            brush_way: Way::Brush,
            ink: Some(2),
            partner: None,
            join_how: Join::Both,
            lettering: Lettering::default(),
            measured: Vec::new(),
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
            by_material: false,
            tab: 0,
            search: String::new(),
            filament_search: String::new(),
            material: None,
            candidate: None,
            shelf: Shelf::default(),
            device: Device::default(),
            parked: Device::default(),
            message: None,
            ask: None,
            aspect: 1.3,
            parts_version: 0,
            paint_version: 0,
        };
        s.look(Side::Free);
        s
    }

    /// Materialplatz, aus dem ein Teil ohne Bemalung gedruckt wird.
    pub fn slot_of(&self, p: &Part) -> usize {
        let own = p.color.map(usize::from);
        own.filter(|k| *k < self.slots.len())
            .unwrap_or(self.model_slot)
    }

    /// Jede Änderung macht eine fertige Berechnung ungültig.
    pub fn changed(&mut self) {
        self.sliced = None;
        self.message = None;
        if let Work::Running { progress, .. } = &self.work {
            progress.cancel();
        }
        self.work = Work::Idle;
    }

    pub fn parts_changed(&mut self) {
        self.parts_version += 1;
        self.moved();
    }

    /// Ein Teil liegt woanders, seine Form ist dieselbe.
    pub fn moved(&mut self) {
        self.forget_tower();
        self.measured.clear();
        self.lettering.on = None;
        self.changed();
    }

    // ---- Drucker und Profil -------------------------------------------------

    pub fn set_printer(&mut self, printer: &'static Printer) {
        if printer.id == self.printer.id {
            return;
        }
        let old = [self.printer.bed_size.x / 2.0, self.printer.bed_size.y / 2.0];
        self.printer = printer;
        // Die alten Plätze gehören zu einer anderen Platte
        self.history = History::default();
        self.tower = Tower::default();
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
            tower_at: self.tower.at,
        }
    }

    pub fn start(&mut self, wake: impl Fn() + Clone + Send + Sync + 'static) {
        let job = self.job();
        if let Some(reason) = job.obstacle() {
            self.work = Work::Failed(reason);
            return;
        }
        let progress = Progress::new(wake.clone());
        let (send, answer) = channel();
        let told = progress.clone();
        std::thread::spawn(move || {
            let _ = send.send(slice(&job, &told));
            wake();
        });
        self.work = Work::Running { progress, answer };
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
                self.by_material = self.job().colors().len() > 1;
                // Ein Hinweis von vorher ist damit erledigt
                let dodged = self.keep_tower(s.tower);
                self.message = dodged.then(|| "Der Reinigungsturm ist ausgewichen".into());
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
            "eigen": self.export_profile(), "profi": self.expert, "platz": self.model_slot, "werte": self.settings.export(),
            "plaetze": self.slots.iter().map(|s| {
                let f = &lib.filaments[s.filament];
                json!({ "hersteller": f.vendor, "name": f.name, "farbe": s.color,
                    "eigen": s.own.as_ref().map(|o| o.name()) })
            }).collect::<Vec<_>>(),
            "eingelegt": self.export_stock(),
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
        self.import_profile(&v["eigen"]);
        if let Some(p) = Plate::ALL.into_iter().find(|p| v["platte"] == p.id()) {
            self.plate = p;
        }
        self.expert = v["profi"].as_bool().unwrap_or(false);
        self.import_stock(&v["eingelegt"]);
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
            let own = s["eigen"].as_str().and_then(|n| self.shelf.filament(n));
            if let Some(own) = own.map(|i| &self.shelf.filaments[i]) {
                (slot.filament, slot.own) = (own.base, Some(own.clone()));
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
