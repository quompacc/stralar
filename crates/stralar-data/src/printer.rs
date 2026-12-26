use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Bed {
    pub x: f32,
    pub y: f32,
    pub z: f32,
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
    pub default_process_id: Option<String>,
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
        assert_eq!(printers().len(), 56);
        for p in printers() {
            assert!(p.start_gcode().len() > 50, "{}", p.id);
            assert!(p.end_gcode().len() > 20, "{}", p.id);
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
