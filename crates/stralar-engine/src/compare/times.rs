//! Vergleicht Druckzeit und Material fertiger Dateien, beide mit derselben Zeitrechnung.
//!
//! `STRALAR_GCODE=<ordner>` legt beide Dateien dort ab.

use super::{job, models, old_with_code};
use crate::run::finish;
use crate::{Cancel, slice_own};
use serde_json::json;
use stralar_data::{FilamentLibrary, Place::Support};
use stralar_mesh::Triangle;

#[test]
fn both_files_pass_and_take_their_time() {
    for part in models() {
        for supports in [false, true] {
            let mut job = job(part.clone(), "arachne");
            job.slots[0].filament = FilamentLibrary::get()
                .find("Bambu Lab", "PLA Basic")
                .unwrap();
            job.settings.set(Support, "enabled", json!(supports));
            job.settings.set(Support, "type", json!("tree"));
            let triangles: Vec<Triangle> = job.parts[0].placed().collect();
            let Some((_, _, code)) = old_with_code(&job, &triangles) else {
                return;
            };
            let old = finish(&job, &code, &[job.model_slot]);
            let new = slice_own(&job, &Cancel::default()).unwrap();
            println!(
                "{}{}: alt {:.1} min {:.1} g, neu {:.1} min {:.1} g",
                part.name,
                if supports { " mit Stützen" } else { "" },
                old.seconds / 60.0,
                old.usage[0].grams.unwrap(),
                new.seconds / 60.0,
                new.usage[0].grams.unwrap(),
            );
            assert_eq!(new.problems, []);
            if let Some(folder) = std::env::var_os("STRALAR_GCODE") {
                let folder = std::path::PathBuf::from(folder);
                for (which, code) in [("alt", old.gcode), ("neu", new.gcode)] {
                    let name = format!("{}-{supports}-{which}.gcode", part.name);
                    std::fs::write(folder.join(name), code).unwrap();
                }
            }
        }
    }
}
