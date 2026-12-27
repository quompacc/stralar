//! Filament für einen Platz wählen, aus der Datenbank von OrcaSlicer.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::{Page, State};
use crate::ui::{Rect, Ui, rect};
use crate::view_side::{self, PAD};
use crate::view_top::TOP;
use crate::widgets::ui_id;
use stralar_data::{Filament, FilamentLibrary};

const GROUPS: [(&str, &[&str]); 8] = [
    ("Alle", &[]),
    ("PLA", &["PLA"]),
    ("PETG", &["PETG", "PET", "PCTG"]),
    ("ABS und ASA", &["ABS", "ASA"]),
    ("TPU", &["TPU", "TPE", "EVA"]),
    (
        "Nylon und PC",
        &["PA", "PC", "PPA", "PPS", "PEEK", "PEI", "PEKK"],
    ),
    ("Mit Fasern", &["-CF", "-GF"]),
    ("Stützmaterial", &["PVA", "BVOH", "HIPS"]),
];

fn belongs(f: &Filament, group: &str) -> bool {
    let Some((name, kinds)) = GROUPS.iter().find(|g| g.0 == group) else {
        return true;
    };
    let m = f.material.as_str();
    match *name {
        "Alle" => true,
        "Mit Fasern" => kinds.iter().any(|k| m.contains(k)),
        "Stützmaterial" => kinds.contains(&m) || f.name.to_lowercase().contains("support"),
        _ => {
            let base = m.split(['-', ' ', '+']).next().unwrap_or(m);
            kinds.iter().any(|k| {
                base == *k
                    || (base.starts_with(k) && base[k.len()..].chars().all(|c| c.is_ascii_digit()))
            })
        }
    }
}

/// Alles, was zum Drucker passt und die Suche trifft.
pub fn matching(s: &State) -> Vec<usize> {
    let words: Vec<String> = s
        .filament_search
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let group = s.material.as_deref().unwrap_or("Alle");
    let lib = &FilamentLibrary::get().filaments;
    let mut out: Vec<usize> = lib
        .iter()
        .enumerate()
        .filter(|(_, f)| f.for_printer(&s.printer.id).is_some() && belongs(f, group))
        .filter(|(_, f)| {
            let text = format!("{} {} {}", f.vendor, f.name, f.material).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .map(|(i, _)| i)
        .collect();
    // Allgemeine zuerst, dann Bambu, der Rest bleibt nach Hersteller
    out.sort_by_key(|i| match lib[*i].vendor.as_str() {
        "Generic" => 0,
        v if v.starts_with("Bambu") => 1,
        _ => 2,
    });
    out
}

pub fn page(ui: &mut Ui, s: &mut State, slot: usize) {
    let t = ui.theme;
    let body = rect(0.0, TOP, ui.size[0], ui.size[1] - TOP);
    ui.fill(body, 0.0, t.background);
    let (area, side) = view_side::split(body);
    let mid = rect(area.x + 16.0, area.y + 16.0, area.w - 32.0, area.h - 16.0);
    if ui.button(
        rect(mid.x, mid.y, 116.0, 44.0),
        Some(Icon::Back),
        "Zurück",
        false,
        true,
    ) {
        s.page = Page::Prepare;
    }
    let down = groups(ui, s, rect(mid.x, mid.y + 56.0, mid.w, 0.0));
    list(ui, s, mid, down + 12.0);
    detail(ui, s, side, slot);
}

/// Materialgruppen, bei wenig Platz in mehreren Zeilen. Gibt das untere Ende zurück.
fn groups(ui: &mut Ui, s: &mut State, r: Rect) -> f32 {
    let t = ui.theme;
    let now = s.material.clone().unwrap_or_else(|| "Alle".into());
    let (mut x, mut y) = (r.x, r.y);
    for (name, _) in &GROUPS {
        let w = ui.width(name, 14.0, Bold) + 28.0;
        if x + w > r.right() {
            x = r.x;
            y += 42.0;
        }
        let c = rect(x, y, w, 36.0);
        let on = now == *name;
        if on || ui.hovers(c) {
            ui.fill(c, 9.0, if on { t.selected } else { t.raised });
        }
        let (weight, ink) = if on { (Bold, t.text) } else { (Medium, t.dim) };
        ui.centered(c, 14.0, weight, ink, name);
        if ui.pressed(c) {
            s.material = Some((*name).to_owned());
            ui.scrolls.insert(ui_id("filaments"), 0.0);
        }
        x += w + 6.0;
    }
    y + 36.0
}

/// Suche oben neben „Zurück“, die Liste ab `top`.
fn list(ui: &mut Ui, s: &mut State, r: Rect, top: f32) {
    let t = ui.theme;
    const LINE: f32 = 58.0;
    let search = s.filament_search.clone();
    if let Some(text) = ui.field(
        ui_id("filament search"),
        rect(r.x + 126.0, r.y, r.w - 126.0, 44.0),
        &search,
        "",
        false,
        Some((Some(Icon::Search), "Hersteller, Name oder Material")),
    ) {
        s.filament_search = text;
        ui.scrolls.insert(ui_id("filaments"), 0.0);
    }
    let all = matching(s);
    let body = rect(r.x, top, r.w, r.bottom() - top);
    let up = ui.scroll(ui_id("filaments"), body, all.len() as f32 * LINE);
    ui.push_clip(body);
    if all.is_empty() {
        ui.text(
            body.x,
            body.y + 20.0,
            14.0,
            Regular,
            t.dim,
            "Nichts gefunden",
        );
    }
    let first = (up / LINE) as usize;
    for (n, i) in all
        .iter()
        .enumerate()
        .skip(first)
        .take((body.h / LINE) as usize + 2)
    {
        let f = &FilamentLibrary::get().filaments[*i];
        let c = rect(
            body.x,
            body.y + n as f32 * LINE - up,
            body.w - 12.0,
            LINE - 4.0,
        );
        let on = s.candidate == Some(*i);
        if on {
            ui.panel(c, 12.0, t.selected, t.accent);
        } else if ui.hovers(c) {
            ui.fill(c, 12.0, t.raised);
        }
        let mw = ui.width(&f.material, 13.0, Regular);
        ui.text_in(
            c.x + 14.0,
            c.y + 18.0,
            c.w - 44.0 - mw,
            15.0,
            Medium,
            t.text,
            &f.name,
        );
        ui.text_in(
            c.x + 14.0,
            c.y + 38.0,
            c.w - 44.0 - mw,
            13.0,
            Regular,
            t.dim,
            if f.vendor == "Generic" {
                "Allgemein"
            } else {
                &f.vendor
            },
        );
        ui.text(
            c.right() - 14.0 - mw,
            c.y + 27.0,
            13.0,
            Regular,
            t.dim,
            &f.material,
        );
        if ui.pressed(c) {
            s.candidate = Some(*i);
        }
    }
    ui.pop_clip();
}

fn detail(ui: &mut Ui, s: &mut State, r: Rect, slot: usize) {
    let t = ui.theme;
    view_side::frame(ui, r);
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let Some(i) = s.candidate else { return };
    let f = &FilamentLibrary::get().filaments[i];
    let v = f.for_printer(&s.printer.id);
    ui.text_in(x, r.y + 32.0, w, 18.0, Bold, t.text, &f.name);
    ui.text_in(
        x,
        r.y + 56.0,
        w,
        14.0,
        Regular,
        t.dim,
        if f.vendor == "Generic" {
            "Allgemein"
        } else {
            &f.vendor
        },
    );
    let mut y = r.y + 80.0;
    let bed = v.and_then(|v| v.bed(s.plate));
    if let Some(v) = v {
        let pct = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => format!("{:.0} bis {:.0} %", a * 100.0, b * 100.0),
            _ => "–".into(),
        };
        let rows = [
            ("Material", f.material.clone()),
            ("Düse", format!("{:.0} °C", v.nozzle_temperature)),
            (
                "Bett",
                bed.map_or_else(|| "–".into(), |b| format!("{:.0} °C", b.1)),
            ),
            (
                "Größter Fluss",
                format!("{} mm³/s", v.max_volumetric_speed).replace('.', ","),
            ),
            ("Fluss", format!("{:.0} %", v.flow_ratio * 100.0)),
            ("Kühlung", pct(v.fan_min_speed, v.fan_max_speed)),
        ];
        for (name, value) in rows {
            ui.fill(rect(x, y, w, 1.0), 0.0, t.border);
            ui.text(x, y + 21.0, 14.0, Regular, t.dim, name);
            let vw = ui.width(&value, 14.0, Bold);
            ui.text(x + w - vw, y + 21.0, 14.0, Bold, t.text, &value);
            y += 41.0;
        }
        if bed.is_none() {
            ui.icon(Icon::Warning, x, y + 6.0, 18.0, t.warning);
            ui.paragraph(
                x + 28.0,
                y + 4.0,
                w - 28.0,
                13.5,
                Regular,
                t.text,
                &format!("Nicht für: {}", s.plate.name()),
            );
        }
    }
    if ui.button(
        view_side::main_button(r),
        None,
        &format!("Für {} nehmen", s.place_text(slot)),
        true,
        v.is_some(),
    ) {
        s.slots[slot].filament = i;
        s.page = Page::Prepare;
        s.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_sort_correctly() {
        let mut s = State::new();
        let all = matching(&s).len();
        assert!(all > 200, "{all}");
        s.material = Some("PETG".into());
        let lib = FilamentLibrary::get();
        let list = matching(&s);
        assert!(
            !list.is_empty()
                && list
                    .iter()
                    .all(|i| lib.filaments[*i].material.starts_with("PET")
                        || lib.filaments[*i].material.starts_with("PCTG"))
        );
        s.material = Some("PLA".into());
        assert!(
            matching(&s)
                .iter()
                .all(|i| lib.filaments[*i].material.starts_with("PLA"))
        );
        s.material = None;
        s.filament_search = "polymaker petg".into();
        assert!(!matching(&s).is_empty());
    }
}
