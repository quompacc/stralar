//! Filament für einen Platz wählen, aus der Datenbank von OrcaSlicer.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::shelf::Pick;
use crate::state::{Page, State};
use crate::ui::{Rect, Ui, rect};
use crate::view_side::{self, PAD};
use crate::view_top::TOP;
use crate::widgets::ui_id;
use stralar_data::{Filament, FilamentLibrary, KNOBS};

const OWN: &str = "Eigene";

const GROUPS: [(&str, &[&str]); 9] = [
    ("Alle", &[]),
    (OWN, &[]),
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

/// Alles, was zum Drucker passt und die Suche trifft, die eigenen zuerst.
pub fn matching(s: &State) -> Vec<Pick> {
    let words: Vec<String> = s
        .filament_search
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let group = s.material.as_deref().unwrap_or("Alle");
    let lib = &FilamentLibrary::get().filaments;
    let fits = |f: &Filament| {
        let text = format!("{} {} {}", f.vendor, f.name, f.material).to_lowercase();
        f.for_printer(&s.printer.id).is_some() && words.iter().all(|w| text.contains(w))
    };
    let own = s.shelf.filaments.iter().enumerate();
    let mut out: Vec<Pick> = own
        .filter(|(_, o)| fits(o.filament()) && (group == OWN || belongs(o.filament(), group)))
        .map(|(i, _)| Pick::Own(i))
        .collect();
    if group == OWN {
        return out;
    }
    let mut stock: Vec<usize> = (0..lib.len())
        .filter(|i| fits(&lib[*i]) && belongs(&lib[*i], group))
        .collect();
    // Allgemeine zuerst, dann Bambu, der Rest bleibt nach Hersteller
    stock.sort_by_key(|i| match lib[*i].vendor.as_str() {
        "Generic" => 0,
        v if v.starts_with("Bambu") => 1,
        _ => 2,
    });
    out.extend(stock.into_iter().map(Pick::Stock));
    out
}

/// Unter dem Namen: der Hersteller, bei eigenen die Vorlage.
fn origin(s: &State, p: Pick) -> String {
    match p {
        Pick::Stock(_) if s.filament(p).vendor == "Generic" => "Allgemein".into(),
        Pick::Stock(_) => s.filament(p).vendor.clone(),
        Pick::Own(i) => {
            let f = s.shelf.filaments[i].template();
            let vendor = if f.vendor == "Generic" { "" } else { &f.vendor };
            format!("Eigenes, nach {}", format!("{vendor} {}", f.name).trim())
        }
    }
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
            if s.material.as_deref() == Some(OWN) && s.shelf.filaments.is_empty() {
                "Noch keine. Ein Filament wählen und „Eigene Kopie“ drücken"
            } else {
                "Nichts gefunden"
            },
        );
    }
    let first = (up / LINE) as usize;
    for (n, i) in all
        .iter()
        .enumerate()
        .skip(first)
        .take((body.h / LINE) as usize + 2)
    {
        let f = s.filament(*i);
        let from = origin(s, *i);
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
            &from,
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

/// Höhe einer Zeile mit einem Wert.
const ROW: f32 = 38.0;

fn detail(ui: &mut Ui, s: &mut State, r: Rect, slot: usize) {
    let t = ui.theme;
    view_side::frame(ui, r);
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let Some(pick) = s.candidate else { return };
    let mut from = origin(s, pick);
    if let Pick::Stock(_) = pick {
        from = format!("{from}, {}", s.filament(pick).material);
    }
    let name = s.filament(pick).name.clone();
    match pick {
        Pick::Stock(_) => {
            ui.text_in(x, r.y + 32.0, w, 18.0, Bold, t.text, &name);
        }
        Pick::Own(i) => {
            let field = rect(x, r.y + 12.0, w - 44.0, 38.0);
            let hint = Some((None, "Name"));
            if let Some(text) = ui.field(ui_id("own name"), field, &name, "", false, hint) {
                s.rename_filament(i, &text);
            }
            let bin = rect(field.right() + 6.0, field.y, 38.0, 38.0);
            if ui.icon_button(bin, Icon::Trash, t.dim) {
                s.remove_filament(i);
                ui.edit = None;
                return;
            }
        }
    }
    ui.text_in(x, r.y + 64.0, w, 14.0, Regular, t.dim, &from);
    let fits = s.filament(pick).for_printer(&s.printer.id);
    let (known, lies) = (
        fits.is_some(),
        fits.is_some_and(|v| v.bed(s.plate).is_some()),
    );
    let mut y = values(ui, s, pick, rect(x, r.y + 82.0, w, 0.0));
    if known && !lies {
        ui.icon(Icon::Warning, x, y + 6.0, 18.0, t.warning);
        let text = format!("Nicht für: {}", s.plate.name());
        ui.text_in(x + 28.0, y + 15.0, w - 28.0, 13.5, Regular, t.text, &text);
        y += ROW;
    }
    let main = view_side::main_button(r);
    if let Pick::Stock(i) = pick {
        let b = rect(x, y + 10.0, w, 40.0);
        match s.shelf.removed.as_ref().filter(|o| o.base == i) {
            Some(old) => {
                let text = format!("„{}“ zurückholen", old.name());
                if ui.button(b, Some(Icon::Back), &text, false, true) {
                    s.bring_filament_back();
                    return;
                }
            }
            None if ui.button(b, Some(Icon::Copy), "Eigene Kopie anpassen", false, known) => {
                s.copy_filament(i);
                return;
            }
            None => {}
        }
    }
    let text = format!("Für {} nehmen", s.place_text(slot));
    if ui.button(main, None, &text, true, known) {
        s.put_filament(slot, pick);
        s.page = Page::Prepare;
        ui.edit = None;
    }
}

/// Die Werte auf diesem Drucker, bei eigenen zum Ändern. Gibt das untere Ende zurück.
fn values(ui: &mut Ui, s: &mut State, pick: Pick, r: Rect) -> f32 {
    let t = ui.theme;
    let mut y = r.y;
    for knob in &KNOBS {
        let Some(v) = knob.of(s.filament(pick), s.printer, s.plate) else {
            continue;
        };
        ui.fill(rect(r.x, y, r.w, 1.0), 0.0, t.border);
        let mid = y + ROW / 2.0;
        let shown = knob.show(v);
        match pick {
            Pick::Stock(_) => {
                ui.text(r.x, mid, 14.0, Regular, t.dim, knob.name);
                let text = match (knob.key, v) {
                    ("preis", 0.0) => "–".to_owned(),
                    _ => format!("{shown} {}", knob.unit),
                };
                let w = ui.width(&text, 14.0, Bold);
                ui.text(r.right() - w, mid, 14.0, Bold, t.text, &text);
            }
            Pick::Own(i) => {
                let tuned = s.shelf.filaments[i].is_tuned(knob, s.printer, s.plate);
                let mut x = r.x;
                if tuned {
                    let undo = rect(x - 6.0, mid - 14.0, 28.0, 28.0);
                    if ui.icon_button(undo, Icon::Reset, t.warning) {
                        s.tune(i, knob, None);
                        ui.edit = None;
                    }
                    x += 26.0;
                }
                ui.text(x, mid, 14.0, Regular, t.text, knob.name);
                let field = rect(r.right() - 124.0, y + 2.0, 124.0, ROW - 3.0);
                let text = ui.field(ui_id(knob.key), field, &shown, knob.unit, tuned, None);
                if let Some(v) = text.and_then(|text| knob.read(&text)) {
                    s.tune(i, knob, Some(v));
                }
            }
        }
        y += ROW;
    }
    y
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
        let kind = |i: &Pick| s.filament(*i).material.as_str();
        let list = matching(&s);
        assert!(
            !list.is_empty()
                && list
                    .iter()
                    .all(|i| kind(i).starts_with("PET") || kind(i).starts_with("PCTG"))
        );
        s.material = Some("PLA".into());
        assert!(
            matching(&s)
                .iter()
                .all(|i| s.filament(*i).material.starts_with("PLA"))
        );
        s.material = None;
        s.filament_search = "polymaker petg".into();
        assert!(!matching(&s).is_empty());
    }
}
