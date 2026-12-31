//! Die Verbindung zum eigenen Drucker: Zugang, Zustand und ob ein Druck zu ihm passt.

use crate::order::Outgoing;
use crate::state::State;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use stralar_printer::{
    Answer, Camera, Control, Host, Link, Login, Order, Phase, Picture, Pin, Sending, Shape, Sight,
    View, host,
};

/// Antwortet der Drucker so lange nicht, darf man es noch einmal versuchen.
const PATIENCE: Duration = Duration::from_secs(15);

/// Ein Befehl, auf dessen Wirkung gewartet wird.
struct Asked {
    what: Control,
    number: String,
    since: Instant,
}

/// Das Licht, das gerade geschaltet wird.
struct Lamp {
    on: bool,
    number: String,
    since: Instant,
}

#[derive(Default)]
pub struct Device {
    pub address: String,
    pub code: String,
    /// Der Drucker vom ersten Verbinden.
    known: Option<Pin>,
    /// Bauart, wenn der Drucker mit Klipper läuft. Er hat weder Zugangscode noch Ausweis.
    pub klipper: Option<Shape>,
    /// Mit einem solchen stand schon eine Verbindung.
    met: bool,
    link: Option<Link>,
    camera: Option<Camera>,
    pub view: View,
    /// Was die Kamera zeigt, `None` ohne Kamera.
    pub sight: Option<Sight>,
    pub picture: Option<Arc<Picture>>,
    /// Ein Druck auf dem Weg dorthin.
    pub out: Outgoing,
    /// Ob gerade gefragt wird, ob der Druck wirklich abgebrochen werden soll.
    pub sure: bool,
    asked: Option<Asked>,
    lamp: Option<Lamp>,
    /// Eine Meldung für den Nutzer, die noch niemand gezeigt hat.
    pub note: Option<String>,
    /// Von Hand getrennt: Dann verbindet sich das Programm nicht von selbst wieder.
    rests: bool,
}

impl Device {
    pub fn is_ready(&self) -> bool {
        !self.address.trim().is_empty() && (self.klipper.is_some() || !self.code.is_empty())
    }

    /// Die Adresse von Mainsail.
    pub fn website(&self) -> Option<String> {
        self.klipper.and_then(|_| Host::new(&self.address).url())
    }

    pub fn is_linked(&self) -> bool {
        self.link.is_some()
    }

    /// Ein schon bekannter Drucker, der noch nicht verbunden ist.
    pub fn wants_link(&self) -> bool {
        (self.known.is_some() || self.met) && !self.is_linked() && !self.rests && self.is_ready()
    }

    pub fn connect(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.link = Some(if let Some(shape) = self.klipper {
            Link::klipper(&self.address, shape, wake)
        } else {
            let login = Login {
                address: self.address.trim().to_owned(),
                code: self.code.clone(),
                known: self.known,
            };
            Link::open(login, wake)
        });
        self.follow();
    }

    pub fn disconnect(&mut self) {
        self.link = None;
        self.asked = None;
        self.lamp = None;
        self.sure = false;
        self.out.stop();
        self.close_camera();
        self.view = View::default();
        self.rests = true;
    }

    /// Ruft das Kamerabild ab, solange die Seite zu sehen ist.
    pub fn watch(&mut self, wake: impl Fn() + Send + 'static) {
        let Some(known) = self.known.filter(|_| self.has_camera()) else {
            return self.close_camera();
        };
        // War das Fenster verdeckt, hat der Abruf aufgehört
        if self.camera.is_none() || self.sight == Some(Sight::Asleep) {
            let host = host(&self.address);
            self.camera = Some(Camera::open(host, &self.code, known, wake));
        }
        if let Some(c) = &self.camera {
            let (sight, picture) = c.look();
            self.sight = Some(sight);
            self.picture = picture;
        }
    }

    /// A1 und P1 schicken ihr Bild auf einem anderen Weg, den das Programm noch nicht kennt.
    fn has_camera(&self) -> bool {
        let model = self.view.identity.as_ref().and_then(|i| i.model);
        self.view.phase == Phase::Online
            && model.is_some_and(|m| !["A1", "A1 mini", "P1P", "P1S"].contains(&m))
    }

    pub fn close_camera(&mut self) {
        self.camera = None;
        self.sight = None;
        self.picture = None;
    }

    /// Hinter einer neuen Adresse darf ein neuer Drucker stehen.
    pub fn set_address(&mut self, text: String) {
        self.disconnect();
        self.address = text;
        self.known = None;
        self.met = false;
    }

    pub fn set_code(&mut self, text: String) {
        self.disconnect();
        self.code = text;
    }

    /// Vergisst den Drucker ganz.
    pub fn forget(&mut self) {
        *self = Self {
            klipper: self.klipper,
            ..Self::default()
        };
    }

    /// Schickt einen Druck los und startet ihn.
    pub fn send(&mut self, order: Order, wake: impl Fn() + Send + Sync + 'static) {
        self.out.wanted = false;
        if let (Some(link), Some(_)) = (&self.link, self.klipper) {
            if let Some(sending) = Sending::klipper(link, order.parcel, wake) {
                self.out.begin(sending);
            }
        } else if let (Some(link), Some(known)) = (&self.link, self.known) {
            let to = host(&self.address);
            let sending = Sending::open(link, to, &self.code, known, order, wake);
            self.out.begin(sending);
        }
    }

    /// Greift in den laufenden Druck ein.
    pub fn control(&mut self, what: Control) {
        self.asked = self.link.as_ref().and_then(|l| {
            Some(Asked {
                what,
                number: l.control(what)?,
                since: Instant::now(),
            })
        });
    }

    /// Schaltet das Licht im Druckraum.
    pub fn switch_light(&mut self, on: bool) {
        self.lamp = self.link.as_ref().and_then(|l| {
            Some(Lamp {
                on,
                number: l.light(on)?,
                since: Instant::now(),
            })
        });
    }

    /// Ob das Licht an ist, `None` ohne schaltbares. Was gerade gewünscht ist, zählt schon.
    pub fn light(&self) -> Option<bool> {
        let status = self.view.status.as_ref().filter(|s| !s.locked)?;
        let now = status.light?;
        let lamp = self.lamp.as_ref();
        Some(lamp.map_or(now, |l| l.on))
    }

    /// Ein abgelehnter oder verlorener Wunsch gilt nicht länger.
    fn settle_light(&mut self) {
        let Some(lamp) = &self.lamp else { return };
        let answer = self.view.answer.as_ref();
        let refused = answer.is_some_and(|(n, a)| *n == lamp.number && *a != Answer::Taken);
        if refused {
            self.note = Some("Das Licht ließ sich nicht schalten".into());
        }
        let now = self.view.status.as_ref().and_then(|s| s.light);
        if refused || now == Some(lamp.on) || lamp.since.elapsed() > PATIENCE {
            self.lamp = None;
        }
    }

    /// Ob der Drucker auf einen Befehl noch nicht reagiert hat.
    pub fn is_asked(&self) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|a| a.since.elapsed() < PATIENCE)
    }

    /// Ob ein Abbruch unterwegs ist. Beim Heizen und Messen beendet der Drucker erst den
    /// laufenden Schritt, das kann Minuten dauern.
    pub fn is_stopping(&self) -> bool {
        self.asked.as_ref().is_some_and(|a| a.what == Control::Stop)
    }

    /// Als wäre „Abbrechen“ gerade hinausgegangen.
    #[cfg(test)]
    pub fn pretend_stop(&mut self) {
        self.asked = Some(Asked {
            what: Control::Stop,
            number: String::new(),
            since: Instant::now(),
        });
    }

    /// Sieht nach, was aus dem letzten Befehl wurde.
    fn settle(&mut self) {
        let status = self.view.status.as_ref();
        let suits = |c: Control| status.is_some_and(|s| c.suits(s.activity));
        self.sure &= suits(Control::Stop);
        let Some(asked) = &self.asked else { return };
        let answer = self.view.answer.as_ref();
        let answer = answer.filter(|(n, _)| *n == asked.number).map(|a| &a.1);
        self.note = match answer {
            Some(Answer::Denied(_)) => Some("Der Drucker hat das abgelehnt".into()),
            Some(Answer::Unsent) => Some("Verbindung abgerissen, nichts geschehen".into()),
            _ if suits(asked.what) => return,
            _ => None,
        };
        self.asked = None;
    }

    /// Holt den neuesten Stand.
    pub fn follow(&mut self) {
        let Some(link) = &self.link else { return };
        self.view = link.view();
        self.settle();
        self.settle_light();
        if let (Phase::Online, Some(id)) = (&self.view.phase, &self.view.identity) {
            if self.klipper.is_some() {
                self.met = true;
            } else {
                self.known = Some(id.pin);
            }
        }
        // Weitere Versuche gibt es dann nicht, der Knopf soll wieder „Verbinden“ heißen
        if matches!(self.view.phase, Phase::Refused(_)) {
            self.link = None;
            self.rests = true;
        }
    }

    pub fn export(&self) -> Value {
        json!({
            "adresse": self.address.trim(), "code": self.code,
            "kennung": self.known.map(Pin::to_hex),
            "vermessen": self.out.level, "fluss": self.out.flow, "bekannt": self.met,
        })
    }

    pub fn import(&mut self, v: &Value) {
        let text = |key: &str| v[key].as_str().unwrap_or("").to_owned();
        self.address = text("adresse");
        self.code = text("code");
        self.known = Pin::from_hex(&text("kennung"));
        self.met = v["bekannt"].as_bool().unwrap_or(false);
        self.out.level = v["vermessen"].as_bool().unwrap_or(true);
        self.out.flow = v["fluss"].as_bool().unwrap_or(true);
    }
}

impl State {
    /// Nimmt die Verbindung, die zum gewählten Drucker gehört. Die andere bleibt bestehen.
    pub fn follow_device(&mut self) {
        let shape = self.printer.klipper.then(|| {
            let b = &self.printer.bed_size;
            Shape {
                model: &self.printer.model,
                most: [b.x, b.y, b.z],
            }
        });
        if self.device.klipper.is_some() != shape.is_some() {
            self.device.close_camera();
            std::mem::swap(&mut self.device, &mut self.parked);
        }
        self.device.klipper = shape;
    }

    pub fn export_devices(&mut self) -> Value {
        self.follow_device();
        let (own, other) = (self.device.export(), self.parked.export());
        let (mut bambu, klipper) = if self.device.klipper.is_some() {
            (other, own)
        } else {
            (own, other)
        };
        bambu["klipper"] = klipper;
        bambu
    }

    pub fn import_devices(&mut self, v: &Value) {
        self.follow_device();
        let (bambu, klipper) = if self.device.klipper.is_some() {
            (&mut self.parked, &mut self.device)
        } else {
            (&mut self.device, &mut self.parked)
        };
        bambu.import(v);
        klipper.import(&v["klipper"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_printer_is_kept_until_the_address_changes() {
        let mut d = Device::default();
        let saved = json!({ "adresse": "10.0.0.7", "code": "x", "kennung": "ab".repeat(32),
            "vermessen": false, "fluss": true, "bekannt": false });
        d.import(&saved);
        assert_eq!(d.export(), saved);
        assert!(d.wants_link());
        d.disconnect();
        assert!(!d.wants_link());
        d.set_code("y".into());
        assert_eq!(d.export()["kennung"], saved["kennung"]);
        d.set_address("10.0.0.8".into());
        assert!(d.export()["kennung"].is_null() && d.is_ready());
        d.forget();
        assert!(!d.is_ready());
        d.import(&json!({ "adresse": 5, "kennung": "ä" }));
        assert!(!d.is_ready());
    }
}
