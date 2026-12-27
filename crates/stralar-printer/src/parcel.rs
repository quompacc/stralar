//! Das Paket, das der Drucker bekommt: G-Code, Vorschaubild und Angaben für sein Display.

use crate::camera::Picture;
use crate::md5::md5;
use crate::png::{png, smaller};
use crate::zip::zip;
use serde_json::json;

/// Verbrauch aus einem Materialplatz.
#[derive(Debug, Clone, PartialEq)]
pub struct Spool {
    /// Nummer in der Datei, ab 0.
    pub slot: usize,
    /// Kürzel, das der Drucker für das eingelegte Filament meldet.
    pub code: String,
    pub material: String,
    pub color: [u8; 3],
    pub metres: f64,
    pub grams: f64,
}

/// Ein fertig gerechneter Druck samt allem, was der Drucker dazu wissen will.
#[derive(Debug)]
pub struct Parcel {
    pub gcode: String,
    /// So heißt der Druck am Display.
    pub name: String,
    pub model: String,
    pub nozzle: f32,
    /// Name der Druckplatte, wie der Hersteller sie nennt.
    pub plate: String,
    pub seconds: f64,
    pub spools: Vec<Spool>,
    pub supports: bool,
    /// Belegte Fläche: links, vorn, rechts, hinten, in mm.
    pub area: [f32; 4],
    pub first_layer: f32,
    /// Quadratisch, 512 Punkte breit.
    pub picture: Picture,
}

/// So nennt der Hersteller seine Modelle in Dateien. Passt es nicht, lehnt der Drucker ab.
fn model_code(model: &str) -> Option<&'static str> {
    Some(match model {
        "X1 Carbon" => "BL-P001",
        "X1" => "BL-P002",
        "X1E" => "C13",
        _ => return None,
    })
}

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
 <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
 <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
 <Default Extension="png" ContentType="image/png"/>
 <Default Extension="gcode" ContentType="text/x.gcode"/>
</Types>"#;

const LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
 <Relationship Target="/Metadata/plate_1.png" Id="rel-2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>
 <Relationship Target="/Metadata/plate_1.png" Id="rel-4" Type="http://schemas.bambulab.com/package/2021/cover-thumbnail-middle"/>
 <Relationship Target="/Metadata/plate_1_small.png" Id="rel-5" Type="http://schemas.bambulab.com/package/2021/cover-thumbnail-small"/>
</Relationships>"#;

/// Gedruckt wird der G-Code, deshalb liegt hier kein Teil.
const NO_PARTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
 <resources>
 </resources>
 <build/>
</model>"#;

const FILES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <plate>
    <metadata key="plater_id" value="1"/>
    <metadata key="plater_name" value=""/>
    <metadata key="locked" value="false"/>
    <metadata key="gcode_file" value="Metadata/plate_1.gcode"/>
    <metadata key="thumbnail_file" value="Metadata/plate_1.png"/>
    <metadata key="pattern_bbox_file" value="Metadata/plate_1.json"/>
  </plate>
</config>"#;

fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            c => out.push(c),
        }
    }
    out
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

impl Parcel {
    /// Dauer, Gewicht und Material für das Display.
    fn about(&self) -> Option<String> {
        let grams: f64 = self.spools.iter().map(|s| s.grams).sum();
        let mut out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <header>
    <header_item key="X-BBL-Client-Type" value="slicer"/>
    <header_item key="X-BBL-Client-Version" value="01.10.00.00"/>
  </header>
  <plate>
    <metadata key="index" value="1"/>
    <metadata key="printer_model_id" value="{}"/>
    <metadata key="nozzle_diameters" value="{}"/>
    <metadata key="timelapse_type" value="0"/>
    <metadata key="prediction" value="{:.0}"/>
    <metadata key="weight" value="{grams:.2}"/>
    <metadata key="outside" value="false"/>
    <metadata key="support_used" value="{}"/>
    <metadata key="label_object_enabled" value="false"/>
    <object identify_id="1" name="{}" skipped="false"/>
"#,
            model_code(&self.model)?,
            self.nozzle,
            self.seconds,
            self.supports,
            escaped(&self.name),
        );
        for s in &self.spools {
            out += &format!(
                "    <filament id=\"{}\" tray_info_idx=\"{}\" type=\"{}\" color=\"{}\" used_m=\"{:.2}\" used_g=\"{:.2}\"/>\n",
                s.slot + 1,
                escaped(&s.code),
                escaped(&s.material),
                hex(s.color),
                s.metres,
                s.grams
            );
        }
        Some(out + "  </plate>\n</config>")
    }

    /// `None`, wenn das Modell unbekannt ist oder das Paket zu groß würde.
    pub(crate) fn pack(&self) -> Option<Vec<u8>> {
        let about = self.about()?;
        // Diese Listen haben für jeden Platz einen Eintrag, auch für unbenutzte
        let count = self.spools.iter().map(|s| s.slot + 1).max()?;
        let of = |i: usize| self.spools.iter().find(|s| s.slot == i);
        let first = &self.spools[0];
        let materials = (0..count).map(|i| of(i).unwrap_or(first).material.as_str());
        let colors = (0..count).map(|i| hex(of(i).unwrap_or(first).color));
        let settings = json!({
            "curr_bed_type": self.plate,
            "filament_colour": colors.collect::<Vec<_>>(),
            "filament_type": materials.collect::<Vec<_>>(),
            "nozzle_diameter": [self.nozzle.to_string()],
            "printer_model": format!("Bambu Lab {}", self.model),
            "version": "01.10.00.00",
        });
        let [left, front, right, back] = self.area;
        let plate = json!({
            "bbox_all": self.area,
            "bbox_objects": [{
                "area": (right - left) * (back - front), "bbox": self.area, "id": 1,
                "layer_height": self.first_layer, "name": self.name,
            }],
            "bed_type": self.plate.to_lowercase().replace(' ', "_"),
            "filament_colors": self.spools.iter().map(|s| hex(s.color)).collect::<Vec<_>>(),
            "filament_ids": self.spools.iter().map(|s| s.slot).collect::<Vec<_>>(),
            "first_extruder": first.slot,
            "is_seq_print": false,
            "nozzle_diameter": self.nozzle,
            "version": 2,
        });
        let text = |s: &str| s.as_bytes().to_vec();
        zip(&[
            ("[Content_Types].xml", text(TYPES)),
            ("_rels/.rels", text(LINKS)),
            ("3D/3dmodel.model", text(NO_PARTS)),
            ("Metadata/plate_1.gcode", text(&self.gcode)),
            ("Metadata/plate_1.gcode.md5", text(&md5(&self.gcode))),
            ("Metadata/plate_1.png", png(&self.picture)),
            (
                "Metadata/plate_1_small.png",
                png(&smaller(&self.picture, 4)),
            ),
            ("Metadata/plate_1.json", text(&plate.to_string())),
            ("Metadata/slice_info.config", text(&about)),
            ("Metadata/model_settings.config", text(FILES)),
            (
                "Metadata/project_settings.config",
                text(&settings.to_string()),
            ),
        ])
    }
}
