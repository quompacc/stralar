//! Greift in einen laufenden Druck ein (anhalten, weiterdrucken, abbrechen) und schaltet das Licht.

use crate::link::{Link, Phase};
use crate::status::{Activity, LAMP};
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Stop,
}

impl Control {
    /// Ob es bei diesem Zustand etwas zu tun gibt.
    pub fn suits(self, now: Activity) -> bool {
        match self {
            Self::Pause => now == Activity::Printing,
            Self::Resume => now == Activity::Paused,
            Self::Stop => matches!(
                now,
                Activity::Preparing | Activity::Printing | Activity::Paused
            ),
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Stop => "stop",
        }
    }
}

/// Der Befehl fürs Licht.
pub(crate) const LIGHT: &str = "ledctrl";

/// Ob der Drucker mit so einer Meldung einen Auftrag bestätigt.
pub(crate) fn is_order(command: &str) -> bool {
    let all = [Control::Pause, Control::Resume, Control::Stop];
    command == "project_file" || all.iter().any(|c| c.word() == command)
}

impl Link {
    /// Schickt den Befehl, wenn er zum Zustand passt, und gibt seine Nummer zurück. Unter ihr
    /// steht später die Antwort in [`View::answer`](crate::View::answer).
    pub fn control(&self, what: Control) -> Option<String> {
        let view = self.0.view();
        let status = view.status.filter(|_| view.phase == Phase::Online)?;
        let mut outbox = self.0.outbox();
        if status.locked || !what.suits(status.activity) || outbox.is_some() {
            return None;
        }
        let number = crate::link::number();
        let order = if self.0.klipper.is_some() {
            crate::klipper::path(what).to_owned()
        } else {
            let order = json!({ "print": {
                "sequence_id": number, "command": what.word(), "param": "",
            } });
            order.to_string()
        };
        *outbox = Some((number.clone(), order));
        Some(number)
    }

    /// Schaltet das Licht im Druckraum. Geht auch während des Drucks und bewegt nichts.
    pub fn light(&self, on: bool) -> Option<String> {
        let view = self.0.view();
        let status = view.status.filter(|_| view.phase == Phase::Online)?;
        let mut outbox = self.0.outbox();
        if status.locked || status.light.is_none() || outbox.is_some() {
            return None;
        }
        let number = crate::link::number();
        // Die Zeiten gelten nur fürs Blinken, müssen aber immer dabei sein
        let order = json!({ "system": {
            "sequence_id": number, "command": LIGHT, "led_node": LAMP,
            "led_mode": if on { "on" } else { "off" },
            "led_on_time": 500, "led_off_time": 500, "loop_times": 1, "interval_time": 1000,
        } });
        *outbox = Some((number.clone(), order.to_string()));
        Some(number)
    }
}
