//! Die Profi-Ansicht: alle Einstellungen des alten Stralar, nach Reitern.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::{Page, State, compatible};
use crate::ui::{Rect, Ui, id, rect};
use crate::view_simple::{calculate, color, printer_pick, slot_name, with_nozzle};
use crate::widgets::{Choice, choices, ui_id};
use serde_json::json;
use stralar_data::{Field, Group, Kind, Place, Plate, printers, tabs};

pub const WIDTH: f32 = 500.0;
const SIDE: f32 = 136.0;
const LINE: f32 = 46.0;

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    ui.fill(r, 0.0, t.surface);
    ui.fill(rect(r.right() - 1.0, r.y, 1.0, r.h), 0.0, t.border);
    head(ui, s, rect(r.x + 16.0, r.y + 14.0, r.w - 32.0, 0.0));
    let top = r.y + 136.0;
    ui.fill(rect(r.x, top - 1.0, r.w, 1.0), 0.0, t.border);
    let foot = 84.0;
    side(ui, s, rect(r.x, top, SIDE, r.bottom() - top - foot));
    let body = rect(r.x + SIDE, top, r.w - SIDE - 1.0, r.bottom() - top - foot);
    if s.search.trim().is_empty() && s.tab == 0 {
        machine(ui, s, body);
    } else {
        fields(ui, s, body);
    }
    calculate(ui, s, rect(r.x, r.bottom() - foot, r.w - 1.0, foot), wake);
    ui.block(r);
}

fn head(ui: &mut Ui, s: &mut State, r: Rect) {
    let list = compatible(s.printer);
    let names: Vec<String> = list.iter().map(|p| p.title()).collect();
    let now = list.iter().position(|p| p.id == s.process.id);
    let n = s.settings.changes();
    let note = match n {
        0 => "Unverändert".to_owned(),
        1 => "1 Wert geändert".to_owned(),
        n => format!("{n} Werte geändert"),
    };
    if let Some(i) = ui.pick(
        ui_id("process"),
        rect(r.x, r.y, r.w - 174.0, 56.0),
        &s.process.title(),
        &note,
        None,
        &choices(names.iter().map(String::as_str)),
        now,
    ) {
        s.set_process(list[i]);
    }
    let undo = n == 0 && s.before_reset.is_some();
    let (icon, text) = if undo {
        (Icon::Back, "Zurückholen")
    } else {
        (Icon::Reset, "Zurücksetzen")
    };
    let place = rect(r.right() - 164.0, r.y + 6.0, 164.0, 44.0);
    if ui.button(place, Some(icon), text, false, n > 0 || undo) {
        s.reset_or_bring_back();
        ui.edit = None;
    }
    let search = s.search.clone();
    if let Some(text) = ui.field(
        ui_id("search"),
        rect(r.x, r.y + 66.0, r.w, 42.0),
        &search,
        "",
        false,
        Some("Einstellung suchen"),
    ) {
        s.search = text;
        ui.scrolls.insert(ui_id("fields"), 0.0);
    }
    if !s.search.is_empty()
        && ui.icon_button(
            rect(r.right() - 38.0, r.y + 71.0, 32.0, 32.0),
            Icon::Close,
            ui.theme.dim,
        )
    {
        s.search.clear();
        ui.edit = None;
    }
}

fn side(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    ui.fill(rect(r.right() - 1.0, r.y, 1.0, r.h), 0.0, t.border);
    let searching = !s.search.trim().is_empty();
    let names = std::iter::once("Drucker").chain(tabs().iter().map(|t| t.name.as_str()));
    for (i, name) in names.enumerate() {
        let c = rect(r.x + 8.0, r.y + 14.0 + i as f32 * 42.0, r.w - 17.0, 40.0);
        let on = !searching && s.tab == i;
        if on || ui.hovers(c) {
            ui.fill(c, 9.0, if on { t.selected } else { t.raised });
        }
        ui.text(
            c.x + 12.0,
            c.y + 20.0,
            14.0,
            if on { Bold } else { Regular },
            if on { t.text } else { t.dim },
            name,
        );
        let changed = i > 0
            && tabs()[i - 1]
                .groups
                .iter()
                .flat_map(|g| &g.fields)
                .any(|f| s.settings.is_changed(f.place, &f.key));
        if changed {
            ui.fill(rect(c.right() - 16.0, c.y + 17.0, 7.0, 7.0), 3.5, t.warning);
        }
        if ui.pressed(c) {
            s.tab = i;
            s.search.clear();
            ui.edit = None;
            ui.scrolls.insert(ui_id("fields"), 0.0);
        }
    }
}

/// Drucker, Düse, Platte und Materialplätze.
fn machine(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    let up = ui.scroll(ui_id("machine"), r, 420.0 + s.slots.len() as f32 * 58.0);
    ui.push_clip(r);
    let (x, w) = (r.x + 16.0, r.w - 32.0);
    let mut y = r.y + 16.0 - up;
    let label = |ui: &mut Ui, y: &mut f32, text: &str| {
        ui.text(x, *y + 9.0, 13.0, Medium, t.dim, text);
        *y += 24.0;
    };
    label(ui, &mut y, "Drucker");
    printer_pick(ui, s, rect(x, y, w, 56.0));
    y += 70.0;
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
    label(ui, &mut y, "Druckplatte");
    let plates = Plate::ALL.map(Plate::name);
    let now = Plate::ALL.iter().position(|p| *p == s.plate);
    if let Some(i) = ui.pick(
        ui_id("plate"),
        rect(x, y, w, 46.0),
        s.plate.name(),
        "",
        None,
        &choices(plates),
        now,
    ) {
        s.plate = Plate::ALL[i];
        s.changed();
    }
    y += 62.0;
    label(ui, &mut y, "Materialplätze");
    for i in 0..s.slots.len() {
        let c = rect(x, y, w, 52.0);
        let on = s.model_slot == i;
        ui.panel(
            c,
            12.0,
            if on { t.selected } else { t.raised },
            if on { t.accent } else { t.border },
        );
        let dot = rect(c.x + 12.0, c.y + 14.0, 24.0, 24.0);
        ui.panel(dot, 12.0, color(s.slots[i].color), t.border);
        if ui.pressed(dot) {
            s.slots[i].color = next_color(s.slots[i].color);
            s.changed();
        }
        let change = rect(c.right() - 96.0, c.y + 8.0, 88.0, 36.0);
        if ui.button(change, None, "Ändern", false, true) {
            s.candidate = Some(s.slots[i].filament);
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
        let note = if on {
            format!("Platz {}, für die Teile", i + 1)
        } else {
            format!("Platz {}", i + 1)
        };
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

fn fields(ui: &mut Ui, s: &mut State, r: Rect) {
    let t = ui.theme;
    let search = s.search.trim().to_lowercase();
    let groups: Vec<(String, Vec<&'static Field>)> = if search.is_empty() {
        tabs()[s.tab - 1]
            .groups
            .iter()
            .map(|g| (g.name.clone(), g.fields.iter().collect()))
            .collect()
    } else {
        tabs()
            .iter()
            .flat_map(|tab| tab.groups.iter().map(move |g| (tab, g)))
            .map(|(tab, g)| (format!("{}, {}", tab.name, g.name), found(g, &search)))
            .filter(|(_, f)| !f.is_empty())
            .collect()
    };
    let height = groups
        .iter()
        .map(|(_, f)| 46.0 + f.len() as f32 * LINE)
        .sum::<f32>()
        + 20.0;
    let up = ui.scroll(ui_id("fields"), r, height);
    ui.push_clip(r);
    let mut y = r.y + 10.0 - up;
    if groups.is_empty() {
        ui.text(
            r.x + 16.0,
            y + 24.0,
            14.0,
            Regular,
            t.dim,
            "Nichts gefunden",
        );
    }
    for (name, list) in groups {
        ui.text_in(r.x + 16.0, y + 24.0, r.w - 32.0, 15.0, Bold, t.text, &name);
        y += 44.0;
        for f in list {
            if y > r.y - LINE && y < r.bottom() {
                field(ui, s, f, rect(r.x + 16.0, y, r.w - 34.0, LINE));
            }
            y += LINE;
        }
        y += 2.0;
    }
    ui.pop_clip();
}

fn field(ui: &mut Ui, s: &mut State, f: &'static Field, r: Rect) {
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
    ui.text_in(
        x,
        r.y + LINE / 2.0,
        control.x - x - 8.0,
        14.0,
        Regular,
        t.text,
        &f.name,
    );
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

/// Karte mit den Teilen, rechts über der Ansicht.
pub fn parts(ui: &mut Ui, s: &mut State, area: Rect) {
    if s.parts.is_empty() {
        return;
    }
    let t = ui.theme;
    let shown = s.parts.len().min(8);
    let r = rect(
        area.right() - 276.0,
        area.y + 16.0,
        260.0,
        48.0 + shown as f32 * 54.0,
    );
    ui.panel(r, 14.0, t.surface, t.border);
    ui.text(r.x + 14.0, r.y + 23.0, 14.0, Bold, t.text, "Auf der Platte");
    let list = rect(r.x, r.y + 42.0, r.w, shown as f32 * 54.0);
    let up = ui.scroll(ui_id("parts"), list, s.parts.len() as f32 * 54.0);
    ui.push_clip(list);
    let mut gone = None;
    for i in 0..s.parts.len() {
        let c = rect(r.x + 8.0, list.y + i as f32 * 54.0 - up, r.w - 16.0, 50.0);
        let on = s.selected == Some(i);
        if on || ui.hovers(c) {
            ui.fill(c, 10.0, if on { t.selected } else { t.raised });
        }
        let good = s.on_plate(&s.parts[i]);
        let size = s.parts[i].size();
        let note = if good {
            format!("{:.0} × {:.0} × {:.0} mm", size[0], size[1], size[2])
        } else {
            "Ragt über die Platte".into()
        };
        let name = s.parts[i].name.clone();
        ui.text_in(
            c.x + 10.0,
            c.y + 17.0,
            c.w - 56.0,
            14.0,
            Medium,
            t.text,
            &name,
        );
        ui.text_in(
            c.x + 10.0,
            c.y + 35.0,
            c.w - 56.0,
            12.5,
            Regular,
            if good { t.dim } else { t.error },
            &note,
        );
        if ui.icon_button(
            rect(c.right() - 40.0, c.y + 9.0, 32.0, 32.0),
            Icon::Trash,
            t.dim,
        ) {
            gone = Some(i);
        } else if ui.pressed(c) {
            s.selected = Some(i);
        }
    }
    ui.pop_clip();
    if let Some(i) = gone {
        s.remove(i);
    }
    ui.block(r);
}
