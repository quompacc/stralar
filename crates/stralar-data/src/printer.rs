use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Bed {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Was der Druckkopf kann und wie er das Filament zurückzieht. Längen in Millimetern,
/// Tempo in mm/s, Beschleunigung in mm/s².
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    pub retraction: f64,
    pub retraction_speed: f64,
    /// Kürzere Leerfahrten kommen ohne Rückzug aus.
    pub min_travel: f64,
    /// Weg, auf dem die Düse beim Zurückziehen abstreift.
    pub wipe: f64,
    /// So weit hebt die Düse bei Fahrten über Gedrucktes ab.
    pub hop: f64,
    /// Darüber hebt sie nicht mehr ab.
    pub hop_below: f64,
    pub speed_xy: f64,
    pub speed_z: f64,
    pub speed_e: f64,
    pub accel_xy: f64,
    pub accel_z: f64,
    pub accel_e: f64,
    /// Tempo, das ohne Bremsen die Richtung wechseln darf.
    pub jerk_xy: f64,
    pub jerk_z: f64,
    pub jerk_e: f64,
}

/// Wie viel Platz der Druckkopf braucht, wenn neben ihm schon etwas Fertiges steht.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Clearance {
    /// So weit reicht er um die Düse, von oben gesehen.
    #[serde(rename = "umkreis")]
    pub radius: f32,
    /// So hoch über der Düse liegen die Stangen, an denen er fährt. Sie gehen über das ganze Bett.
    #[serde(rename = "stangen")]
    pub rods: f32,
}

/// Wie der Drucker das Material wechselt.
#[derive(Debug, Clone, Deserialize)]
pub struct Exchange {
    #[serde(rename = "ablauf")]
    pub gcode: String,
    /// Was in der Düse steht und immer hinaus muss, in mm³.
    #[serde(rename = "duese")]
    pub nozzle_volume: f64,
    #[serde(rename = "sekunden")]
    pub seconds: f64,
    /// So weit ist das Filament danach zurückgezogen.
    #[serde(rename = "rueckzug")]
    pub retraction: f64,
    /// Das Filament darf vor dem Schneiden weit zurück.
    #[serde(rename = "weitZurueck")]
    pub long_retraction: bool,
}

/// Ein Drucker mit genau einer Düse. Start- und End-Ablauf gehören fest zu
/// ihm: Ein fremder Ablauf hat schon einmal einen Druckkopf zerstört.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Printer {
    pub id: String,
    pub vendor: String,
    pub model: String,
    pub name: String,
    pub bed_size: Bed,
    pub nozzle_diameter: f32,
    #[serde(rename = "maxJerkXY")]
    pub max_jerk_xy: f64,
    pub max_jerk_z: f64,
    pub pressure_advance: f64,
    pub enable_jerk: bool,
    pub enable_pressure_advance: bool,
    #[serde(default)]
    pub bed_exclude_area: Vec<[f32; 2]>,
    /// Hat einen Lüfter an der Seite des Druckraums.
    #[serde(rename = "seitenluefter")]
    pub side_fan: bool,
    /// Kann die Abluft filtern.
    #[serde(rename = "filtert")]
    pub filters: bool,
    #[serde(rename = "kopf")]
    pub clearance: Clearance,
    #[serde(rename = "bewegung")]
    pub motion: Motion,
    /// Düsen nebeneinander.
    #[serde(rename = "duesen")]
    pub nozzles: usize,
    #[serde(rename = "wechsel")]
    pub exchange: Exchange,
    pub default_process_id: Option<String>,
    /// Läuft mit Klipper statt mit der Firmware von Bambu Lab.
    #[serde(default)]
    pub klipper: bool,
    /// Höchste Temperatur von Düse und Bett, falls niedriger als überall.
    #[serde(default, rename = "hoechstens")]
    pub hottest: Option<[f32; 2]>,
    machine_start_gcode: String,
    machine_end_gcode: String,
}

impl Printer {
    pub fn start_gcode(&self) -> &str {
        &self.machine_start_gcode
    }

    pub fn end_gcode(&self) -> &str {
        &self.machine_end_gcode
    }

    /// Ob er während des Drucks das Material wechseln kann.
    pub fn swaps(&self) -> bool {
        !self.exchange.gcode.is_empty()
    }

    /// Ob diese Einstellung bei ihm etwas bewirken kann.
    pub fn offers(&self, key: &str) -> bool {
        let swapping = key.contains("PrimeTower")
            || key.starts_with("primeTower")
            || [
                "supportFilament",
                "supportInterfaceFilament",
                "supportInterfaceContactOnly",
                "toolBatching",
            ]
            .contains(&key);
        // Klipper versteht Bögen nur, wenn es eigens dafür eingerichtet ist
        let bends = ["enableArcFitting", "arcFittingTolerance"].contains(&key);
        (self.swaps() || !swapping) && !(self.klipper && bends)
    }
}

/// Ein Druckprofil wie „0.20mm Standard".
#[derive(Debug, Clone, Deserialize)]
pub struct Process {
    pub id: String,
    pub name: String,
    #[serde(rename = "compatiblePrinterIds")]
    pub printers: Vec<String>,
    #[serde(flatten)]
    pub values: Map<String, Value>,
}

impl Process {
    /// Der Name ohne den Anhang, der nur den Drucker nennt.
    pub fn short_name(&self) -> &str {
        self.name.split(" @").next().unwrap_or(&self.name)
    }

    /// Der Name für Menschen: „0,20 mm Fein".
    pub fn title(&self) -> String {
        let short = self.short_name();
        let (height, rest) = short.split_once("mm ").unwrap_or(("", short));
        let rest = match rest {
            "Fine" => "Fein",
            "Extra Fine" => "Sehr fein",
            "High Quality" => "Hohe Qualität",
            "Draft" => "Entwurf",
            "Extra Draft" => "Grober Entwurf",
            "Balanced Quality" => "Ausgewogen",
            "Balanced Strength" => "Ausgewogen, stabiler",
            "Strength" => "Stabil",
            "Steady" => "Ruhig",
            other => other,
        };
        if height.is_empty() {
            return rest.to_owned();
        }
        format!("{} mm {rest}", height.replace('.', ","))
    }

    pub fn layer_height(&self) -> f64 {
        self.values
            .get("layerHeight")
            .and_then(Value::as_f64)
            .unwrap_or(0.2)
    }
}

pub fn printers() -> &'static [Printer] {
    #[derive(Deserialize)]
    struct File {
        drucker: Vec<Printer>,
    }
    static ALL: LazyLock<Vec<Printer>> = LazyLock::new(|| {
        let file: File = serde_json::from_str(include_str!("../../../data/drucker.json"))
            .expect("drucker.json is checked by tests");
        file.drucker
    });
    &ALL
}

pub fn processes() -> &'static [Process] {
    #[derive(Deserialize)]
    struct File {
        profile: Vec<Process>,
    }
    static ALL: LazyLock<Vec<Process>> = LazyLock::new(|| {
        let file: File = serde_json::from_str(include_str!("../../../data/profile.json"))
            .expect("profile.json is checked by tests");
        file.profile
    });
    &ALL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_printer_has_its_own_start_and_end_and_a_profile() {
        assert_eq!(printers().len(), 58);
        for p in printers() {
            assert!(p.start_gcode().len() > 50, "{}", p.id);
            assert!(p.klipper || p.end_gcode().len() > 20, "{}", p.id);
            assert_eq!(p.klipper, p.start_gcode().contains("PRINT_START"));
            assert_eq!(p.klipper, !p.swaps());
            let m = &p.motion;
            assert!((0.1..=3.0).contains(&m.retraction) && m.hop < 1.0);
            assert!(m.speed_xy >= 200.0 && m.accel_xy >= 1000.0 && m.speed_e >= 10.0);
            assert!(m.hop_below > 100.0);
            assert!(p.bed_size.x > 100.0 && p.bed_size.z > 100.0, "{}", p.id);
            assert!(
                processes().iter().any(|q| q.printers.contains(&p.id)),
                "{}",
                p.id
            );
        }
    }

    #[test]
    fn the_x1_carbon_does_not_start_like_an_a1_mini() {
        let start = |id: &str| {
            printers()
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.start_gcode().to_owned())
                .unwrap()
        };
        assert_ne!(start("bbl-x1-carbon-0.4"), start("bbl-a1-mini-0.4"));
    }
}
