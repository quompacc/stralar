use crate::turns;
use std::sync::Arc;
use stralar_data::{Filament, FilamentLibrary, Own, Place, Plate, Printer, Process, Settings};
use stralar_mesh::{Coat, Mark, Part};

/// Ein Materialplatz.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// Stelle in der Filamentdatenbank.
    pub filament: usize,
    /// Ein eigenes Filament statt dessen aus der Datenbank.
    pub own: Option<Arc<Own>>,
    pub color: [u8; 3],
}

impl Slot {
    pub fn filament(&self) -> &Filament {
        match &self.own {
            Some(own) => own.filament(),
            None => &FilamentLibrary::get().filaments[self.filament],
        }
    }

    /// Ob beide aneinander halten. PLA und PETG tun es nicht, wasserlösliches nirgends.
    pub fn sticks_to(&self, other: &Slot) -> bool {
        // Zusätze wie in „PLA-CF“ zählen nicht
        fn family(s: &Slot) -> &str {
            let name = s.filament().material.as_str();
            name.split(['-', ' ']).next().unwrap_or(name)
        }
        let (a, b) = (family(self), family(other));
        let pla = [a, b].contains(&"PLA");
        let petg = ["PETG", "PCTG"].iter().any(|n| [a, b].contains(n));
        let washes = ["PVA", "BVOH"].iter().any(|n| (a == *n) != (b == *n));
        !(pla && petg || washes)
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
    /// Platz für alles, was kein eigenes Material hat.
    pub model_slot: usize,
    pub parts: Vec<Part>,
    /// Gewünschte Mitte des Reinigungsturms, `None` überlässt den Platz der Rechnung.
    pub tower_at: Option<[f32; 2]>,
}

/// Ob irgendwo Stützen aufgemalt sind. Sie gelten auch bei ausgeschalteten Stützen.
pub fn paints_support(parts: &[Part]) -> bool {
    let here = |p: &Part| p.painted(Coat::Support, Mark::Here).next().is_some();
    parts.iter().any(here)
}

impl Job {
    /// Platz für eine Farbe eines Teils.
    pub fn slot_of(&self, color: Option<u8>) -> usize {
        let own = color.map(usize::from).filter(|c| *c < self.slots.len());
        own.unwrap_or(self.model_slot)
    }

    /// Aus welchen Plätzen die Teile gedruckt werden. Der gewählte steht vorn, wenn er
    /// überhaupt vorkommt.
    pub fn colors(&self) -> Vec<usize> {
        let all = self.parts.iter().flat_map(|p| p.colors());
        let mut out: Vec<usize> = all.map(|c| self.slot_of(c)).collect();
        out.sort_unstable_by_key(|s| (*s != self.model_slot, *s));
        out.dedup();
        out
    }

    /// Der wichtigste Platz der Teile.
    pub fn main_slot(&self) -> usize {
        self.colors().first().copied().unwrap_or(self.model_slot)
    }

    /// Welche Plätze gebraucht werden, die der Teile zuerst.
    pub fn tool_order(&self) -> Vec<usize> {
        let s = &self.settings;
        let mut order = self.colors();
        let held = s.is_on(Place::Support, "enabled") || paints_support(&self.parts);
        // Ohne Wechsel kommen auch die Stützen aus dem Material des Teils
        if held && self.printer.swaps() {
            for key in ["supportFilament", "supportInterfaceFilament"] {
                let slot = s.number(Place::Process, key) as usize;
                if slot > 0 && slot <= self.slots.len() && !order.contains(&(slot - 1)) {
                    order.push(slot - 1);
                }
            }
        }
        order
    }

    /// Ob es einen Reinigungsturm gibt, sobald das Material wechselt.
    pub fn wants_tower(&self) -> bool {
        self.settings.is_on(Place::Process, "enablePrimeTower") && self.tool_order().len() > 1
    }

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
            // Unter einem schwebenden Teil läge die erste Schicht in der Luft
            if b.min[2] > 0.001 {
                return Some(format!("{} schwebt über der Platte", p.name));
            }
            if b.max[2] > bed.z {
                return Some(format!("{} ist zu hoch für den Drucker", p.name));
            }
        }
        if self.settings.is_on(Place::Process, "spiralMode") && self.colors().len() > 1 {
            return Some("Vase geht nur mit einem Material".into());
        }
        if let Some(why) = turns::obstacle(self) {
            return Some(why);
        }
        for slot in self.tool_order() {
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
