//! Die Verbindung zum eigenen Drucker: Zugang, Zustand und ob ein Druck zu ihm passt.

use serde_json::{Value, json};
use stralar_printer::{Link, Login, Phase, Pin, View};

#[derive(Default)]
pub struct Device {
    pub address: String,
    pub code: String,
    /// Der Drucker vom ersten Verbinden.
    known: Option<Pin>,
    link: Option<Link>,
    pub view: View,
    /// Von Hand getrennt: Dann verbindet sich das Programm nicht von selbst wieder.
    rests: bool,
}

impl Device {
    pub fn is_ready(&self) -> bool {
        !self.address.trim().is_empty() && !self.code.is_empty()
    }

    pub fn is_linked(&self) -> bool {
        self.link.is_some()
    }

    /// Ein schon bekannter Drucker, der noch nicht verbunden ist.
    pub fn wants_link(&self) -> bool {
        self.known.is_some() && !self.is_linked() && !self.rests && self.is_ready()
    }

    pub fn connect(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        let login = Login {
            address: self.address.trim().to_owned(),
            code: self.code.clone(),
            known: self.known,
        };
        self.link = Some(Link::open(login, wake));
        self.follow();
    }

    pub fn disconnect(&mut self) {
        self.link = None;
        self.view = View::default();
        self.rests = true;
    }

    /// Hinter einer neuen Adresse darf ein neuer Drucker stehen.
    pub fn set_address(&mut self, text: String) {
        self.disconnect();
        self.address = text;
        self.known = None;
    }

    pub fn set_code(&mut self, text: String) {
        self.disconnect();
        self.code = text;
    }

    /// Vergisst den Drucker ganz.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Holt den neuesten Stand.
    pub fn follow(&mut self) {
        let Some(link) = &self.link else { return };
        self.view = link.view();
        if let (Phase::Online, Some(id)) = (&self.view.phase, &self.view.identity) {
            self.known = Some(id.pin);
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
        })
    }

    pub fn import(&mut self, v: &Value) {
        let text = |key: &str| v[key].as_str().unwrap_or("").to_owned();
        self.address = text("adresse");
        self.code = text("code");
        self.known = Pin::from_hex(&text("kennung"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_printer_is_kept_until_the_address_changes() {
        let mut d = Device::default();
        let saved = json!({ "adresse": "10.0.0.7", "code": "x", "kennung": "ab".repeat(32) });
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
