use serde::Deserialize;
use std::sync::LazyLock;

/// Die Druckplatte bestimmt, welche Betttemperatur eines Filaments gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plate {
    Textured,
    Hot,
    Engineering,
    Cool,
    Supertack,
}

impl Plate {
    pub const ALL: [Plate; 5] = [
        Plate::Textured,
        Plate::Hot,
        Plate::Engineering,
        Plate::Cool,
        Plate::Supertack,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Plate::Textured => "Strukturierte PEI-Platte",
            Plate::Hot => "Glatte PEI-Platte",
            Plate::Engineering => "Engineering-Platte",
            Plate::Cool => "Kaltplatte",
            Plate::Supertack => "Supertack-Platte",
        }
    }

    /// Die Kennung, die der Druckablauf und der Drucker verstehen.
    pub fn id(self) -> &'static str {
        match self {
            Plate::Textured => "textured_plate",
            Plate::Hot => "high_temperature_plate",
            Plate::Engineering => "engineering_plate",
            Plate::Cool => "cool_plate",
            Plate::Supertack => "supertack_plate",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub name: String,
    /// Leer heißt: für alle Drucker.
    #[serde(rename = "drucker")]
    pub printers: Vec<String>,
    pub filament_diameter: f64,
    pub flow_ratio: f64,
    pub nozzle_temperature: f64,
    pub nozzle_temperature_initial_layer: f64,
    pub max_volumetric_speed: f64,
    pub fan_max_speed: Option<f64>,
    pub fan_min_speed: Option<f64>,
    pub fan_max_layer_time: Option<f64>,
    pub slow_down_layer_time: Option<f64>,
    pub slow_down_min_speed: Option<f64>,
    pub overhang_fan_speed: Option<f64>,
    pub fan_disable_first_layers: i64,
    /// Der Bauteillüfter läuft auch in langen Schichten weiter.
    #[serde(rename = "luefterBleibt")]
    pub fan_stays: bool,
    /// Lüfter an der Seite, 0 bis 1.
    #[serde(rename = "seitenluefter")]
    pub side_fan: Option<f64>,
    #[serde(rename = "abluft")]
    pub exhaust: Option<f64>,
    /// Die Abluft soll durch den Filter.
    #[serde(rename = "filtern")]
    pub filter: bool,
    /// Ab diesem Anteil der Bahnbreite in der Luft gilt [`Self::overhang_fan_speed`].
    #[serde(rename = "ueberhangAb")]
    pub overhang_from: f64,
    /// Temperatur des Druckraums, 0 ohne Heizung.
    #[serde(rename = "kammer")]
    pub chamber: Option<f64>,
    // Eigene Werte statt der des Druckers
    #[serde(rename = "rueckzug")]
    pub retraction: Option<f64>,
    #[serde(rename = "rueckzugTempo")]
    pub retraction_speed: Option<f64>,
    #[serde(rename = "abstreifen")]
    pub wipe: Option<f64>,
    #[serde(rename = "anheben")]
    pub hop: Option<f64>,
    /// Ab dieser Betttemperatur wird das Material weich.
    #[serde(rename = "weichAb")]
    pub softens: Option<f64>,
    /// Höchste erlaubte Düsentemperatur.
    #[serde(rename = "heissest")]
    pub hottest: Option<f64>,
    /// So viel läuft nach einem Wechsel in den Reinigungsturm, in mm³.
    #[serde(rename = "anlauf")]
    pub prime: Option<f64>,
    /// Beim Spülen, wenn es anders als sonst sein soll: mm³/s und Grad.
    #[serde(rename = "spuelTempo")]
    pub flush_speed: Option<f64>,
    #[serde(rename = "spuelGrad")]
    pub flush_temperature: Option<f64>,
    /// So weit darf es vor dem Schneiden zurück, das spart Abfall.
    #[serde(rename = "weitZurueck")]
    pub long_retraction: Option<f64>,
    // Lüfter an der Seite: Schichten bis zum Einschalten und bis zur vollen Stufe,
    // davor diese Stufe in Prozent
    #[serde(rename = "seitenluefterAus")]
    pub side_fan_off: Option<f64>,
    #[serde(rename = "seitenluefterVoll")]
    pub side_fan_full: Option<f64>,
    #[serde(rename = "seitenluefterErste")]
    pub side_fan_first: Option<f64>,
    /// Eigens für Stützen gemacht, löst sich leicht.
    #[serde(rename = "stuetze")]
    pub for_support: bool,
    #[serde(rename = "dichte")]
    pub density: Option<f64>,
    #[serde(rename = "preis")]
    pub price: Option<f64>,
    cool: Option<f64>,
    cool_erste: Option<f64>,
    eng: Option<f64>,
    eng_erste: Option<f64>,
    hot: f64,
    hot_erste: f64,
    textured: Option<f64>,
    textured_erste: Option<f64>,
    supertack: Option<f64>,
    supertack_erste: Option<f64>,
    start: usize,
    ende: usize,
}

impl Variant {
    /// Betttemperatur für die erste und die weiteren Schichten. `None`, wenn
    /// der Hersteller das Filament auf dieser Platte nicht vorsieht.
    pub fn bed(&self, plate: Plate) -> Option<(f64, f64)> {
        let (first, rest) = match plate {
            Plate::Textured => (self.textured_erste, self.textured),
            Plate::Hot => (Some(self.hot_erste), Some(self.hot)),
            Plate::Engineering => (self.eng_erste, self.eng),
            Plate::Cool => (self.cool_erste, self.cool),
            Plate::Supertack => (self.supertack_erste, self.supertack),
        };
        let rest = rest.filter(|t| *t > 0.0)?;
        Some((first.filter(|t| *t > 0.0).unwrap_or(rest), rest))
    }

    /// Ändert die Betttemperatur der ersten oder der weiteren Schichten, ohne die andere.
    pub(crate) fn set_bed(&mut self, plate: Plate, first: Option<f64>, rest: Option<f64>) {
        let Some(old) = self.bed(plate) else { return };
        let (first, rest) = (first.unwrap_or(old.0), rest.unwrap_or(old.1));
        match plate {
            Plate::Textured => (self.textured_erste, self.textured) = (Some(first), Some(rest)),
            Plate::Hot => (self.hot_erste, self.hot) = (first, rest),
            Plate::Engineering => (self.eng_erste, self.eng) = (Some(first), Some(rest)),
            Plate::Cool => (self.cool_erste, self.cool) = (Some(first), Some(rest)),
            Plate::Supertack => {
                (self.supertack_erste, self.supertack) = (Some(first), Some(rest));
            }
        }
    }

    pub fn start_gcode(&self) -> &'static str {
        &FilamentLibrary::get().gcode[self.start]
    }

    pub fn end_gcode(&self) -> &'static str {
        &FilamentLibrary::get().gcode[self.ende]
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Filament {
    #[serde(rename = "hersteller")]
    pub vendor: String,
    pub name: String,
    pub material: String,
    /// So nennt ein Drucker von Bambu Lab dieses Filament.
    #[serde(rename = "kennung")]
    pub code: Option<String>,
    #[serde(rename = "varianten")]
    pub variants: Vec<Variant>,
}

impl Filament {
    /// Die Werte für diesen Drucker: zuerst die eigens dafür gemachten, sonst
    /// die allgemeinen. `None` heißt, der Drucker ist nicht vorgesehen.
    pub fn for_printer(&self, printer: &str) -> Option<&Variant> {
        self.variants
            .iter()
            .find(|v| v.printers.iter().any(|p| p == printer))
            .or_else(|| self.variants.iter().find(|v| v.printers.is_empty()))
    }
}

/// Die Filamentdatenbank aus OrcaSlicer.
#[derive(Debug, Deserialize)]
pub struct FilamentLibrary {
    gcode: Vec<String>,
    #[serde(rename = "filamente")]
    pub filaments: Vec<Filament>,
}

impl FilamentLibrary {
    pub fn get() -> &'static FilamentLibrary {
        static ALL: LazyLock<FilamentLibrary> = LazyLock::new(|| {
            serde_json::from_str(include_str!("../../../data/filamente.json"))
                .expect("filamente.json is checked by tests")
        });
        &ALL
    }

    pub fn find(&self, vendor: &str, name: &str) -> Option<usize> {
        self.filaments
            .iter()
            .position(|f| f.vendor == vendor && f.name == name)
    }

    /// Was ein Drucker als eingelegt meldet: genau dieses Filament oder, wenn er es nicht
    /// kennt, das allgemeine aus demselben Material.
    pub fn reported(&self, code: &str, material: &str) -> Option<usize> {
        let exact = |f: &Filament| f.code.as_deref() == Some(code);
        let all = &self.filaments;
        all.iter()
            .position(|f| !code.is_empty() && exact(f))
            .or_else(|| self.find("Generic", material))
            .or_else(|| {
                let same = |f: &Filament| f.vendor == "Generic" && f.material == material;
                all.iter().position(same)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filament_is_complete_and_plausible() {
        let lib = FilamentLibrary::get();
        assert!(lib.filaments.len() > 400);
        for f in &lib.filaments {
            assert!(!f.variants.is_empty());
            for v in &f.variants {
                assert!(
                    (150.0..=400.0).contains(&v.nozzle_temperature),
                    "{}",
                    v.name
                );
                // schäumendes PLA liegt bei 0,45
                assert!(v.flow_ratio > 0.4 && v.flow_ratio < 1.6, "{}", v.name);
                assert!(v.max_volumetric_speed > 0.0, "{}", v.name);
                assert!((0.0..=130.0).contains(&v.hot), "{}", v.name);
                let _ = (v.start_gcode(), v.end_gcode());
            }
        }
    }

    #[test]
    fn reported_filaments_are_recognised() {
        let lib = FilamentLibrary::get();
        let name = |code, material| {
            let f = &lib.filaments[lib.reported(code, material)?];
            Some(format!("{} {}", f.vendor, f.name))
        };
        assert_eq!(name("GFL03", "PLA").as_deref(), Some("eSUN PLA+"));
        assert_eq!(name("GFG99", "PETG").as_deref(), Some("Generic PETG"));
        assert_eq!(name("P1234567", "ASA").as_deref(), Some("Generic ASA"));
        assert_eq!(name("", "TPU-AMS").as_deref(), Some("Generic TPU for AMS"));
        assert_eq!(name("", ""), None);
        // Doppelte Kürzel wären nicht eindeutig
        let mut codes: Vec<_> = lib
            .filaments
            .iter()
            .filter_map(|f| f.code.as_ref())
            .collect();
        let count = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!((codes.len(), count > 80), (count, true));
    }

    #[test]
    fn a_printer_gets_its_own_values_before_the_general_ones() {
        let lib = FilamentLibrary::get();
        let own = lib
            .filaments
            .iter()
            .find(|f| f.vendor == "Bambu Lab" && f.name == "PLA Basic")
            .unwrap();
        let v = own.for_printer("bbl-x1-carbon-0.4").unwrap();
        assert!(v.printers.iter().any(|p| p == "bbl-x1-carbon-0.4"));
        let general = own.for_printer("gibt-es-nicht").unwrap();
        assert!(general.printers.is_empty());
    }
}
