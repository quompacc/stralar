//! Die Profi-Ansicht: alle Einstellungen, nach Reitern.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::{Page, State};
use crate::ui::{Rect, Ui, id, rect};
use crate::view_profile;
use crate::view_side::{self, PAD, calculate, color, slot_name, with_nozzle};
use crate::widgets::{Choice, choices, ui_id};
use serde_json::json;
use stralar_data::{Field, Group, Kind, Place, printers, tabs};

const LINE: f32 = 44.0;
const TAB: f32 = 34.0;

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    let body = view_side::frame(ui, r);
    let body = view_side::setup(ui, s, body);
    let w = r.w - 2.0 * PAD;
    let mut y = body.y + 10.0;
    view_side::label(ui, r.x + PAD, y, "Qualität");
    y += 24.0;
    view_profile::row(ui, s, rect(r.x + PAD, y, w, 48.0));
    y += 58.0;
    find(ui, s, rect(r.x + PAD, y, w, 40.0));
    y += 50.0;
    tab_bar(ui, s, rect(r.x + PAD, y, w, 2.0 * TAB));
    y += 2.0 * TAB + 8.0;
    ui.fill(rect(r.x, y - 1.0, r.w, 1.0), 0.0, t.border);
    let rest = rect(r.x, y, r.w, body.bottom() - y);
    if s.search.trim().is_empty() && s.tab == 0 {
        machine(ui, s, rest);
    } else {
        fields(ui, s, rest);
    }
    calculate(ui, s, r, wake);
    ui.block(r);
}

/// Suche und Zurücksetzen.
fn find(ui: &mut Ui, s: &mut State, r: Rect) {
    let n = s.changes();
    let undo = n == 0 && s.before_reset.is_some();
    let (icon, text) = if undo {
        (Icon::Back, "Zurückholen")
    } else {
        (Icon::Reset, "Zurücksetzen")
    };
    let place = rect(r.right() - 150.0, r.y, 150.0, r.h);
    if ui.button(place, Some(icon), text, false, n > 0 || undo) {
        s.reset_or_bring_back();
        ui.edit = None;
    }
    let field = rect(r.x, r.y, r.w - 160.0, r.h);
    let search = s.search.clone();
    if let Some(text) = ui.field(
        ui_id("search"),
        field,
        &search,
        "",
        false,
        Some((Some(Icon::Search), "Einstellung suchen")),
    ) {
        s.search = text;
        ui.scrolls.insert(ui_id("fields"), 0.0);
    }
    if !s.search.is_empty()
        && ui.icon_button(
            rect(field.right() - 36.0, r.y + 4.0, 32.0, 32.0),
            Icon::Close,
            ui.theme.dim,
        )
    {
        s.search.clear();
        ui.edit = None;
    }
}

fn tab_bar(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    let searching = !s.search.trim().is_empty();
    let names = std::iter::once("Drucker").chain(tabs().iter().map(|t| t.name.as_str()));
    let w = r.w / 4.0;
    for (i, name) in names.enumerate() {
        let c = rect(
            r.x + (i % 4) as f32 * w + 1.0,
            r.y + (i / 4) as f32 * TAB + 1.0,
            w - 2.0,
            TAB - 2.0,
        );
        let on = !searching && s.tab == i;
        if on || ui.hovers(c) {
            ui.fill(c, c.h / 2.0, if on { t.selected } else { t.raised });
        }
        let (weight, ink) = if on { (Bold, t.text) } else { (Medium, t.dim) };
        ui.centered(c, 14.0, weight, ink, name);
        let changed = i > 0
            && tabs()[i - 1]
                .groups
                .iter()
                .flat_map(|g| &g.fields)
                .any(|f| s.settings.is_changed(f.place, &f.key));
        if changed {
            ui.fill(rect(c.right() - 9.0, c.y + 4.0, 6.0, 6.0), 3.0, t.warning);
        }
        if ui.pressed(c) {
            s.tab = i;
            s.search.clear();
            ui.edit = None;
            ui.scrolls.insert(ui_id("fields"), 0.0);
        }
    }
}

/// Düse und Materialplätze.
fn machine(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    let up = ui.scroll(ui_id("machine"), r, 104.0 + s.slots.len() as f32 * 58.0);
    ui.push_clip(r);
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let mut y = r.y + 16.0 - up;
    let label = |ui: &mut Ui, y: &mut f32, text: &str| {
        view_side::label(ui, x, *y, text);
        *y += 24.0;
    };
    label(ui, &mut y, "Düse");
    let sizes: Vec<f32> = printers()
        .iter()
        .filter(|p| p.model == s.printer.model)
        .map(|p| p.nozzle_diameter)
        .collect();
    let names: Vec<String> = sizes
        .iter()
        .map(|d| format!("{d} mm").replace('.', ","))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let now = sizes
        .iter()
        .position(|d| (d - s.printer.nozzle_diameter).abs() < 0.01);
    if let Some(p) = ui
        .segments(rect(x, y, w, 44.0), &names, now)
        .and_then(|i| with_nozzle(&s.printer.model, sizes[i]))
    {
        s.set_printer(p);
    }
    y += 60.0;
    label(ui, &mut y, "Materialplätze");
    for i in 0..s.slots.len() {
        let c = rect(x, y, w, 52.0);
        let on = s.model_slot == i;
        ui.panel(
            c,
            12.0,
            if on { t.selected } else { t.raised },
            if on { t.accent } else { crate::theme::NONE },
        );
        let dot = rect(c.x + 12.0, c.y + 14.0, 24.0, 24.0);
        ui.panel(dot, 12.0, color(s.slots[i].color), t.rim);
        if ui.pressed(dot) {
            s.slots[i].color = next_color(s.slots[i].color);
            s.changed();
        }
        let change = rect(c.right() - 96.0, c.y + 8.0, 88.0, 36.0);
        if ui.button(change, None, "Ändern", false, true) {
            s.candidate = Some(s.pick_of(i));
            s.page = Page::Filament(i);
        }
        let name = slot_name(s, i);
        ui.text_in(
            c.x + 48.0,
            c.y + 18.0,
            change.x - c.x - 56.0,
            14.0,
            Bold,
            t.text,
            &name,
        );
        let mut note = s.place_text(i);
        if s.is_empty(i) {
            note += ", leer";
        } else if on {
            note += ", für die Teile";
        }
        ui.text_in(
            c.x + 48.0,
            c.y + 36.0,
            change.x - c.x - 56.0,
            12.5,
            Regular,
            t.dim,
            &note,
        );
        if ui.pressed(c) {
            s.model_slot = i;
            s.changed();
        }
        y += 58.0;
    }
    ui.pop_clip();
}

const PALETTE: [[u8; 3]; 12] = [
    [242, 242, 239],
    [38, 41, 48],
    [138, 147, 165],
    [226, 92, 60],
    [240, 160, 60],
    [240, 208, 90],
    [95, 190, 120],
    [70, 190, 190],
    [110, 168, 255],
    [50, 90, 190],
    [160, 110, 210],
    [235, 140, 180],
];

fn next_color(c: [u8; 3]) -> [u8; 3] {
    let at = PALETTE
        .iter()
        .position(|p| *p == c)
        .map_or(0, |i| (i + 1) % PALETTE.len());
    PALETTE[at]
}

fn found<'a>(group: &'a Group, search: &str) -> Vec<&'a Field> {
    let hit = |t: &str| t.to_lowercase().contains(search);
    let all = hit(&group.name);
    group
        .fields
        .iter()
        .filter(|f| all || hit(&f.name))
        .collect()
}

/// Warum diese Einstellung gerade nichts bewirkt.
fn waits(s: &State, f: &Field, painted: bool) -> Option<String> {
    if !s.printer.offers(&f.key) {
        return Some(format!("Ohne Wirkung am {}", s.printer.model));
    }
    let missing = s.settings.waits_for(f, painted)?;
    Some(format!("Wirkt erst mit „{missing}“"))
}

/// Die Gruppen des Reiters oder der Suche. Im Reiter fehlt, was gerade nichts bewirkt. Selbst
/// Geändertes bleibt, damit es nicht vergessen geht.
fn groups(s: &State, painted: bool) -> Vec<(String, Vec<&'static Field>)> {
    let search = s.search.trim().to_lowercase();
    let useful = |f: &&'static Field| {
        s.settings.is_changed(f.place, &f.key) || waits(s, f, painted).is_none()
    };
    let all: Vec<(String, Vec<_>)> = if search.is_empty() {
        let own = tabs()[s.tab - 1].groups.iter();
        own.map(|g| (g.name.clone(), g.fields.iter().filter(useful).collect()))
            .collect()
    } else {
        tabs()
            .iter()
            .flat_map(|tab| tab.groups.iter().map(move |g| (tab, g)))
            .map(|(tab, g)| (format!("{}, {}", tab.name, g.name), found(g, &search)))
            .collect()
    };
    all.into_iter().filter(|(_, f)| !f.is_empty()).collect()
}

fn fields(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    let painted = stralar_engine::paints_support(&s.parts);
    let groups = groups(s, painted);
    let height = groups
        .iter()
        .map(|(_, f)| 46.0 + f.len() as f32 * LINE)
        .sum::<f32>()
        + 20.0;
    let up = ui.scroll(ui_id("fields"), r, height);
    ui.push_clip(r);
    let mut y = r.y + 10.0 - up;
    if groups.is_empty() {
        let text = if s.search.trim().is_empty() {
            format!("Am {} gibt es hier nichts einzustellen", s.printer.model)
        } else {
            "Nichts gefunden".into()
        };
        ui.text(r.x + PAD, y + 24.0, 14.0, Regular, t.dim, &text);
    }
    for (name, list) in groups {
        ui.text_in(
            r.x + PAD,
            y + 24.0,
            r.w - 2.0 * PAD,
            15.0,
            Bold,
            t.text,
            &name,
        );
        y += 44.0;
        for f in list {
            if y > r.y - LINE && y < r.bottom() {
                let waits = waits(s, f, painted);
                field(ui, s, f, waits, rect(r.x + PAD, y, r.w - 2.0 * PAD, LINE));
            }
            y += LINE;
        }
        y += 2.0;
    }
    ui.pop_clip();
}

/// `waits` sagt, warum diese gerade nichts bewirkt.
fn field(ui: &mut Ui, s: &mut State, f: &'static Field, waits: Option<String>, r: Rect) {
    let t = ui.theme;
    let mine = id(&f.key, usize::from(f.place == Place::Support));
    let changed = s.settings.is_changed(f.place, &f.key);
    let wide = if f.kind == Kind::Number || f.kind == Kind::Switch {
        124.0
    } else {
        178.0
    };
    let control = rect(r.right() - wide, r.y + 4.0, wide, 38.0);
    let mut x = r.x;
    if changed {
        let undo = rect(r.x - 6.0, r.y + 9.0, 28.0, 28.0);
        if ui.icon_button(undo, Icon::Reset, t.warning) {
            s.settings.reset(f.place, &f.key);
            s.changed();
            ui.edit = None;
            return;
        }
        x += 26.0;
    }
    let (y, room) = (r.y + LINE / 2.0, control.x - x - 8.0);
    if let Some(note) = waits {
        ui.text_in(x, y - 8.0, room, 14.0, Regular, t.dim, &f.name);
        ui.text_in(x, y + 10.0, room, 12.0, Regular, t.dim, &note);
    } else {
        ui.text_in(x, y, room, 14.0, Regular, t.text, &f.name);
    }
    match f.kind {
        Kind::Number => {
            let shown = f.show(s.settings.number(f.place, &f.key));
            if let Some(v) = ui
                .field(mine, control, &shown, &f.unit, changed, None)
                .and_then(|text| f.read(&text))
            {
                s.set(f.place, &f.key, v);
            }
            let step = ui.input.keys.iter().find_map(|k| match k {
                crate::ui::Key::Up => Some(1.0),
                crate::ui::Key::Down => Some(-1.0),
                _ => None,
            });
            if let (Some(step), true) = (step, ui.edit.as_ref().is_some_and(|e| e.id == mine)) {
                let v = f.number(s.settings.number(f.place, &f.key) + step * f.step.unwrap_or(1.0));
                let text = f.show(v.as_f64().unwrap_or(0.0));
                s.set(f.place, &f.key, v);
                ui.edit = Some(crate::ui::Edit {
                    id: mine,
                    text,
                    all: true,
                });
            }
        }
        Kind::Switch => {
            let on = s.settings.is_on(f.place, &f.key);
            if ui.switch(rect(x, r.y, r.right() - x, LINE), on) {
                s.set(f.place, &f.key, json!(!on));
            }
        }
        Kind::Choice => {
            let now = s
                .settings
                .get(f.place, &f.key)
                .as_str()
                .unwrap_or("")
                .to_owned();
            let at = f.options.iter().position(|(id, _)| *id == now);
            let title = at.map_or(now.as_str(), |i| f.options[i].1.as_str());
            if let Some(i) = ui.pick(
                mine,
                control,
                title,
                "",
                None,
                &choices(f.options.iter().map(|o| o.1.as_str())),
                at,
            ) {
                s.set(f.place, &f.key, json!(f.options[i].0));
            }
        }
        Kind::Filament => {
            let now = s.settings.number(f.place, &f.key) as usize;
            let names: Vec<String> = std::iter::once("Wie das Teil".to_owned())
                .chain((0..s.slots.len()).map(|i| slot_name(s, i)))
                .collect();
            let list: Vec<Choice> = names
                .iter()
                .enumerate()
                .map(|(i, n)| Choice {
                    name: n,
                    dot: i.checked_sub(1).map(|i| color(s.slots[i].color)),
                })
                .collect();
            let dot = now
                .checked_sub(1)
                .and_then(|i| s.slots.get(i))
                .map(|q| color(q.color));
            if let Some(i) = ui.pick(
                mine,
                control,
                names.get(now).map_or("", String::as_str),
                "",
                dot,
                &list,
                Some(now),
            ) {
                s.set(f.place, &f.key, json!(i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_nothing_is_hidden_but_can_be_found() {
        let mut s = State::new();
        s.tab = 1 + tabs().iter().position(|t| t.name == "Stützen").unwrap();
        let keys = |s: &State| -> Vec<&str> {
            let all = groups(s, false).into_iter().flat_map(|g| g.1);
            all.map(|f| f.key.as_str()).collect()
        };
        s.set(Place::Support, "enabled", json!(false));
        assert_eq!(keys(&s), ["enabled", "raftLayers"]);
        // Selbst geändert bleibt es da
        s.set(Place::Support, "expansion", json!(1.5));
        assert_eq!(keys(&s), ["enabled", "expansion", "raftLayers"]);
        s.search = "Astdicke".into();
        assert_eq!(keys(&s), ["treeSupportBranchDiameter"]);
        s.search.clear();
        s.set(Place::Support, "enabled", json!(true));
        s.set(Place::Support, "type", json!("tree"));
        assert!(keys(&s).contains(&"treeSupportBranchDiameter"));
    }
}
