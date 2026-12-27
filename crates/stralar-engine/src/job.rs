use stralar_data::{Filament, FilamentLibrary, Place, Plate, Printer, Process, Settings};
use stralar_mesh::Part;

/// Ein Materialplatz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// Stelle in der Filamentdatenbank.
    pub filament: usize,
    pub color: [u8; 3],
}

impl Slot {
    pub fn filament(&self) -> &'static Filament {
        &FilamentLibrary::get().filaments[self.filament]
    }
}

/// Alles, was ein Druck braucht.
#[derive(Debug, Clone)]
pub struct Job {
    pub printer: &'static Printer,
    pub plate: Plate,
    pub process: &'static Process,
    pub settings: Settings,
    pub slots: Vec<Slot>,
    /// Platz, aus dem die Teile gedruckt werden.
    pub model_slot: usize,
    pub parts: Vec<Part>,
}

/// Welche Plätze gebraucht werden, in der Reihenfolge der Werkzeuge. Das
/// erste Werkzeug druckt immer die Teile.
pub fn tool_order(model: usize, settings: &Settings, slots: usize) -> Vec<usize> {
    let mut order = vec![model];
    if settings.is_on(Place::Support, "enabled") {
        for key in ["supportFilament", "supportInterfaceFilament"] {
            let slot = settings.number(Place::Process, key) as usize;
            if slot > 0 && slot <= slots && !order.contains(&(slot - 1)) {
                order.push(slot - 1);
            }
        }
    }
    order
}

impl Job {
    /// Gründe, aus denen dieser Druck gar nicht erst gerechnet wird.
    pub fn obstacle(&self) -> Option<String> {
        if self.parts.is_empty() {
            return Some("Es liegt kein Teil auf der Platte".into());
        }
        let bed = &self.printer.bed_size;
        for p in &self.parts {
            let b = p.bounds();
            if b.min[0] < 0.0 || b.min[1] < 0.0 || b.max[0] > bed.x || b.max[1] > bed.y {
                return Some(format!("{} ragt über die Platte", p.name));
            }
            if b.max[2] > bed.z {
                return Some(format!("{} ist zu hoch für den Drucker", p.name));
            }
        }
        for slot in tool_order(self.model_slot, &self.settings, self.slots.len()) {
            let f = self.slots[slot].filament();
            let Some(v) = f.for_printer(&self.printer.id) else {
                return Some(format!(
                    "{} ist für diesen Drucker nicht vorgesehen",
                    f.name
                ));
            };
            if v.bed(self.plate).is_none() {
                return Some(format!("{} hält nicht auf dieser Platte", f.name));
            }
        }
        None
    }
}
