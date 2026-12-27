//! Was die Körper eines Projekts bedeuten: gedruckt, ausgeschnitten oder nur ein Helfer.
//!
//! Der Standard kennt das nicht. Bambu Studio, OrcaSlicer und PrusaSlicer legen dafür je
//! eine eigene Datei ins Archiv.

use super::xml::{Tag, tags};
use super::zip::Zip;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Wird gedruckt, auf Wunsch aus diesem Materialplatz.
    Solid(Option<u8>),
    /// Wird vom Teil abgezogen.
    Hole,
    /// Ändert nur Einstellungen oder Stützen.
    Helper,
}

/// Ein Körper eines Objekts.
#[derive(Debug, Default)]
struct Body {
    /// Bei Bambu Studio und OrcaSlicer die Nummer des Netzes.
    id: Option<u32>,
    /// Bei PrusaSlicer die Dreiecke im gemeinsamen Netz.
    range: Option<Range<usize>>,
    kind: String,
    slot: Option<u8>,
}

#[derive(Debug, Default)]
struct Entry {
    name: Option<String>,
    slot: Option<u8>,
    bodies: Vec<Body>,
}

#[derive(Debug, Default)]
pub struct Roles(HashMap<u32, Entry>);

const FILES: [&str; 2] = [
    "Metadata/model_settings.config",
    "Metadata/Slic3r_PE_model.config",
];

pub fn read_roles(zip: &Zip) -> Roles {
    let text = FILES.iter().find_map(|f| zip.read(f)).unwrap_or_default();
    read(&String::from_utf8_lossy(&text))
}

fn whole<T: std::str::FromStr>(tag: &Tag, name: &str) -> Option<T> {
    tag.get(name)?.trim().parse().ok()
}

fn read(text: &str) -> Roles {
    let mut out = Roles::default();
    let mut open: Option<(u32, Entry)> = None;
    let mut body: Option<Body> = None;
    for tag in tags(text) {
        if tag.closes {
            match tag.name {
                "part" | "volume" => {
                    if let (Some((_, e)), Some(b)) = (&mut open, body.take()) {
                        e.bodies.push(b);
                    }
                }
                "object" => out.0.extend(open.take()),
                _ => {}
            }
            continue;
        }
        match (tag.name, &mut open) {
            ("object", None) if !tag.empty => {
                open = whole(&tag, "id").map(|id| (id, Entry::default()));
            }
            ("part" | "volume", Some(_)) if !tag.empty => {
                let (from, to) = (whole(&tag, "firstid"), whole::<usize>(&tag, "lastid"));
                body = Some(Body {
                    id: whole(&tag, "id"),
                    range: from.zip(to).map(|(a, b)| a..b.saturating_add(1)),
                    kind: tag.get("subtype").unwrap_or_default().into_owned(),
                    slot: None,
                });
            }
            ("metadata", Some((_, e))) => {
                let (Some(key), Some(value)) = (tag.get("key"), tag.get("value")) else {
                    continue;
                };
                // 0 heißt: wie das ganze Objekt
                let slot = || value.trim().parse::<u8>().ok()?.checked_sub(1);
                match (&*key, &mut body) {
                    ("extruder", Some(b)) => b.slot = slot(),
                    ("extruder", None) => e.slot = slot(),
                    ("volume_type", Some(b)) => b.kind = value.into_owned(),
                    ("name", None) if !value.trim().is_empty() => {
                        e.name = Some(value.trim().to_owned());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

impl Roles {
    pub fn name(&self, object: u32) -> Option<&str> {
        self.0.get(&object)?.name.as_deref()
    }

    /// Teilt das Netz `id` im Objekt `top` nach seinen Aufgaben auf. `count` ist die Zahl
    /// seiner Dreiecke.
    pub fn of(&self, top: u32, id: u32, count: usize) -> Vec<(Role, Range<usize>)> {
        if count == 0 {
            return Vec::new();
        }
        let Some(e) = self.0.get(&top) else {
            return vec![(Role::Solid(None), 0..count)];
        };
        let role = |b: &Body| match b.kind.to_ascii_lowercase().replace('_', "").as_str() {
            "" | "normalpart" | "modelpart" => Role::Solid(b.slot.or(e.slot)),
            "negativepart" | "negativevolume" => Role::Hole,
            _ => Role::Helper,
        };
        let ranges: Vec<_> = e
            .bodies
            .iter()
            .filter_map(|b| Some((role(b), b.range.clone()?)))
            .filter(|(_, r)| r.start < r.end && r.end <= count)
            .collect();
        if !ranges.is_empty() {
            return ranges;
        }
        let own = e.bodies.iter().find(|b| b.id == Some(id));
        vec![(own.map_or(Role::Solid(e.slot), role), 0..count)]
    }
}
