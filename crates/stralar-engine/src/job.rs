use serde_json::{Map, Value, json};
use stralar_data::{Filament, FilamentLibrary, Place, Plate, Printer, Process, Settings, Variant};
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

    /// Der Auftrag in der Form, die der alte Kern liest.
    pub(crate) fn to_json(&self, model: &str, out: &str) -> Result<Value, String> {
        let order = tool_order(self.model_slot, &self.settings, self.slots.len());
        let filaments = order
            .iter()
            .map(|i| self.filament_json(&self.slots[*i]))
            .collect::<Result<Vec<_>, _>>()?;
        let mut process = self.settings.all(Place::Process);
        for key in ["supportFilament", "supportInterfaceFilament"] {
            let slot = self.settings.number(Place::Process, key) as usize;
            let tool = slot
                .checked_sub(1)
                .and_then(|s| order.iter().position(|o| *o == s));
            // Der Kern zählt Werkzeuge ab 1, 0 heißt „wie das Teil"
            process.insert(
                key.into(),
                json!(tool.filter(|t| *t > 0).map_or(0, |t| t + 1)),
            );
        }
        // Der alte Kern zöge damit auch über Luft und Wänden nicht zurück und machte Fäden
        process.insert("reduceInfillRetraction".into(), json!(false));
        for key in ["id", "name"] {
            process.remove(key);
        }
        process.insert(
            "filamentDiameter".into(),
            filaments[0]["filamentDiameter"].clone(),
        );
        let p = self.printer;
        Ok(json!({
            "version": 1,
            "input": { "modelPath": model },
            "output": {
                "gcodePath": format!("{out}/druck.gcode"), "resultPath": format!("{out}/ergebnis.json"),
                "previewSvgPath": format!("{out}/vorschau.svg"), "previewJsonPath": format!("{out}/vorschau.json"),
            },
            "printer": {
                "id": p.id, "name": p.name, "vendor": p.vendor, "model": p.model,
                "bedSizeX": p.bed_size.x, "bedSizeY": p.bed_size.y, "bedSizeZ": p.bed_size.z,
                "nozzleDiameter": rounded(p.nozzle_diameter), "maxJerkXY": p.max_jerk_xy, "maxJerkZ": p.max_jerk_z,
                "pressureAdvance": p.pressure_advance, "enableJerk": p.enable_jerk,
                "enablePressureAdvance": p.enable_pressure_advance,
                "machineStartGcode": p.start_gcode(), "machineEndGcode": p.end_gcode(),
                "bedType": self.plate.id(),
            },
            "filament": filaments[0],
            "filaments": filaments,
            "processPreset": { "id": self.process.id, "name": self.process.name },
            "process": process,
            "support": self.settings.all(Place::Support),
            // Die Teile liegen schon da, wo sie gedruckt werden
            "placement": { "enabled": false, "autoCenterOnBed": false, "dropToBed": false },
        }))
    }

    fn filament_json(&self, slot: &Slot) -> Result<Value, String> {
        let f = slot.filament();
        let v: &Variant = f
            .for_printer(&self.printer.id)
            .ok_or("Filament passt nicht zum Drucker")?;
        let (first, rest) = v.bed(self.plate).ok_or("Filament passt nicht zur Platte")?;
        let mut o = Map::new();
        let mut put = |k: &str, value: Value| {
            if !value.is_null() {
                o.insert(k.into(), value);
            }
        };
        put("id", json!(v.name));
        put("name", json!(v.name));
        put("vendor", json!(f.vendor));
        put("material", json!(f.material));
        put(
            "color",
            json!(format!(
                "#{:02x}{:02x}{:02x}",
                slot.color[0], slot.color[1], slot.color[2]
            )),
        );
        put("filamentDiameter", json!(v.filament_diameter));
        put("flowRatio", json!(v.flow_ratio));
        put("nozzleTemperature", json!(v.nozzle_temperature));
        put(
            "nozzleTemperatureInitialLayer",
            json!(v.nozzle_temperature_initial_layer),
        );
        put("bedTemperature", json!(rest));
        put("bedTemperatureInitialLayer", json!(first));
        put("maxVolumetricSpeed", json!(v.max_volumetric_speed));
        put("fanMaxSpeed", json!(v.fan_max_speed));
        put("fanMinSpeed", json!(v.fan_min_speed));
        put("fanMaxLayerTime", json!(v.fan_max_layer_time));
        put("slowDownLayerTime", json!(v.slow_down_layer_time));
        put("slowDownMinSpeed", json!(v.slow_down_min_speed));
        put("overhangFanSpeed", json!(v.overhang_fan_speed));
        put("fanDisableFirstLayers", json!(v.fan_disable_first_layers));
        put("filamentStartGcode", json!(v.start_gcode()));
        put("filamentEndGcode", json!(v.end_gcode()));
        Ok(Value::Object(o))
    }
}

fn rounded(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}
