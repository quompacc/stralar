//! Der Weg eines fertigen Drucks zum Drucker: was noch dagegen spricht, was mitgeht und wie
//! weit das Senden ist.

use crate::state::State;
use stralar_data::Place;
use stralar_printer::{Order, Parcel, Picture, Sending, Spool, Stage, Tray, can_send, misfits};

/// Einstellungen für den Start und der laufende Auftrag.
pub struct Outgoing {
    /// Druckplatte vor dem Druck vermessen.
    pub level: bool,
    /// Materialfluss vor dem Druck einmessen.
    pub flow: bool,
    /// Bestätigt, dass nichts mehr auf der Platte liegt. Gilt für einen Druck.
    pub cleared: bool,
    /// Wartet auf das Vorschaubild, das nur beim Zeichnen entsteht.
    pub wanted: bool,
    sending: Option<Sending>,
    pub stage: Option<Stage>,
}

impl Default for Outgoing {
    fn default() -> Self {
        Self {
            level: true,
            flow: true,
            cleared: false,
            wanted: false,
            sending: None,
            stage: None,
        }
    }
}

impl Outgoing {
    pub fn is_busy(&self) -> bool {
        self.wanted || self.sending.is_some()
    }

    pub fn begin(&mut self, sending: Sending) {
        self.stage = Some(sending.stage());
        self.sending = Some(sending);
        self.cleared = false;
    }

    /// Bricht ab. Was der Drucker schon angenommen hat, druckt weiter.
    pub fn stop(&mut self) {
        self.wanted = false;
        self.sending = None;
        self.stage = None;
    }

    /// Holt den neuesten Stand. `true`, wenn der Druck gerade begonnen hat.
    pub fn follow(&mut self) -> bool {
        let Some(s) = &self.sending else { return false };
        let stage = s.stage();
        let started = stage == Stage::Started;
        if started || matches!(stage, Stage::Failed(_)) {
            self.sending = None;
        }
        self.stage = (!started).then_some(stage);
        started
    }
}

impl State {
    /// Plätze, aus denen der fertige Druck Material nimmt.
    fn used_slots(&self) -> Vec<usize> {
        let sliced = self.sliced.iter();
        sliced
            .flat_map(|s| s.usage.iter().map(|u| u.slot))
            .collect()
    }

    /// Das Fach zu einem Platz, wie der Drucker es gerade meldet.
    pub fn tray(&self, slot: usize) -> Option<&Tray> {
        let place = &self.stock.get(slot)?.place;
        let status = self.device.view.status.as_ref()?;
        status.trays.iter().find(|t| t.place == *place)
    }

    /// Ob Stralar an den gewählten Drucker senden kann.
    pub fn sends(&self) -> bool {
        self.printer.klipper || can_send(&self.printer.model)
    }

    /// Alles, was außer dem falschen Modell noch gegen den Druck spricht.
    pub fn hurdles(&self) -> Vec<String> {
        let Some(status) = &self.device.view.status else {
            return vec!["Kein Drucker verbunden".into()];
        };
        let mut out = Vec::new();
        if !self.sends() {
            out.push(format!("Senden an {} geht noch nicht", self.printer.model));
        }
        if self.printer.klipper {
            // Was eingelegt ist, weiß er nicht
            if status.trouble {
                out.push("Der Drucker meldet einen Fehler".into());
            } else if !status.is_free() {
                out.push("Der Drucker ist beschäftigt".into());
            }
            return out;
        }
        if status.locked {
            out.push("Am Drucker den Entwicklermodus einschalten".into());
        }
        if status.card == Some(false) {
            out.push("Im Drucker steckt keine Speicherkarte".into());
        }
        if !status.is_free() {
            out.push("Der Drucker ist beschäftigt".into());
        }
        let used = self.used_slots();
        for i in &used {
            let place = self.place_text(*i);
            let want = &self.slots[*i].filament().material;
            match self.tray(*i) {
                None => out.push(format!("{place} gibt es am Drucker nicht")),
                Some(t) if t.empty => out.push(format!("{place} ist leer")),
                // Ohne Angabe am Drucker gilt, was hier gewählt ist
                Some(t) if !t.material.is_empty() && !t.material.eq_ignore_ascii_case(want) => {
                    out.push(format!("{place}: {} statt {want}", t.material));
                }
                _ => {}
            }
        }
        let outside = used.iter().filter(|i| self.place(**i) == "Außen").count();
        if outside > 0 && used.len() > outside {
            out.push("Außenspule und Materialfächer gehen nicht zusammen".into());
        }
        out
    }

    /// Ob auf „Jetzt drucken“ wirklich gedruckt werden darf.
    pub fn may_print(&self) -> bool {
        let good = self.sliced.as_ref().is_some_and(|s| s.problems.is_empty());
        let fits = misfits(
            &self.device.view,
            &self.printer.model,
            self.printer.nozzle_diameter,
        );
        good && fits.is_empty() && self.hurdles().is_empty()
    }

    /// Alles für den Drucker, `None`, wenn inzwischen etwas dagegen spricht.
    pub fn order(&self, picture: Picture) -> Option<Order> {
        let sliced = self.sliced.as_ref().filter(|_| self.may_print())?;
        let mut trays = vec![None; self.slots.len()];
        let mut spools = Vec::new();
        for u in &sliced.usage {
            let mut code = String::new();
            if !self.printer.klipper {
                let tray = self.tray(u.slot)?;
                trays[u.slot] = Some(tray.number);
                code.clone_from(&tray.code);
            }
            spools.push(Spool {
                slot: u.slot,
                code,
                material: self.slots[u.slot].filament().material.clone(),
                color: self.slots[u.slot].color,
                metres: u.millimetres / 1000.0,
                grams: u.grams.unwrap_or(0.0),
            });
        }
        let mut area = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for b in self.parts.iter().map(|p| p.bounds()) {
            area[0] = area[0].min(b.min[0]);
            area[1] = area[1].min(b.min[1]);
            area[2] = area[2].max(b.max[0]);
            area[3] = area[3].max(b.max[1]);
        }
        let parcel = Parcel {
            gcode: sliced.gcode.clone(),
            name: self.parts.first()?.name.clone(),
            model: self.printer.model.clone(),
            nozzle: self.printer.nozzle_diameter,
            plate: stralar_engine::plate_name(self.plate).into(),
            seconds: sliced.seconds,
            spools,
            supports: self.settings.is_on(Place::Support, "enabled"),
            area,
            first_layer: sliced.program.layers.first()?.z,
            picture,
        };
        Some(Order {
            parcel,
            trays,
            level: self.device.out.level,
            flow: self.device.out.flow,
        })
    }
}
