//! Die einfache Ansicht: Drucker, Material und fünf Fragen.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::{Page, State, Work};
use crate::theme::Color;
use crate::ui::{Rect, Ui, rect};
use crate::widgets::{Choice, choices, ui_id};
use serde_json::json;
use stralar_data::{Place, Printer, printers};

pub fn color(c: [u8; 3]) -> Color {
    [
        f32::from(c[0]) / 255.0,
        f32::from(c[1]) / 255.0,
        f32::from(c[2]) / 255.0,
        1.0,
    ]
}

/// Jedes Druckermodell einmal, in der Reihenfolge der Daten.
pub fn models() -> Vec<&'static str> {
    let mut out: Vec<&str> = Vec::new();
    for p in printers() {
        if !out.contains(&p.model.as_str()) {
            out.push(&p.model);
        }
    }
    out
}

pub fn with_nozzle(model: &str, nozzle: f32) -> Option<&'static Printer> {
    let of = || printers().iter().filter(|p| p.model == model);
    of().find(|p| (p.nozzle_diameter - nozzle).abs() < 0.01)
        .or_else(|| of().next())
}

pub fn printer_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let list = models();
    let now = list.iter().position(|m| *m == s.printer.model);
    let note = format!("Düse {} mm", s.printer.nozzle_diameter).replace('.', ",");
    if let Some(i) = ui.pick(
        ui_id("printer"),
        r,
        &s.printer.model,
        &note,
        None,
        &choices(list.iter().copied()),
        now,
    ) && let Some(p) = with_nozzle(list[i], s.printer.nozzle_diameter)
    {
        s.set_printer(p);
    }
}

pub fn slot_name(s: &State, i: usize) -> String {
    let f = s.slots[i].filament();
    if f.vendor == "Generic" {
        f.name.clone()
    } else {
        format!("{} {}", f.vendor, f.name)
    }
}

pub fn material_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let mut names: Vec<String> = (0..s.slots.len())
        .map(|i| format!("{}  {}", i + 1, slot_name(s, i)))
        .collect();
    names.push("Anderes Filament …".into());
    let list: Vec<Choice> = names
        .iter()
        .enumerate()
        .map(|(i, n)| Choice {
            name: n,
            dot: s.slots.get(i).map(|q| color(q.color)),
        })
        .collect();
    let dot = color(s.slots[s.model_slot].color);
    let note = format!("Platz {}", s.model_slot + 1);
    if let Some(i) = ui.pick(
        ui_id("material"),
        r,
        &slot_name(s, s.model_slot),
        &note,
        Some(dot),
        &list,
        Some(s.model_slot),
    ) {
        if i < s.slots.len() {
            s.model_slot = i;
            s.changed();
        } else {
            s.candidate = Some(s.slots[s.model_slot].filament);
            s.page = Page::Filament(s.model_slot);
        }
    }
}

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    ui.fill(r, 0.0, t.surface);
    ui.fill(rect(r.x, r.y, 1.0, r.h), 0.0, t.border);
    let foot = 84.0;
    let body = rect(r.x, r.y, r.w, r.h - foot);
    let up = ui.scroll(ui_id("simple"), body, 640.0);
    ui.push_clip(body);
    let (x, w) = (r.x + 20.0, r.w - 40.0);
    let mut y = r.y + 20.0 - up;
    let label = |ui: &mut Ui, y: &mut f32, text: &str| {
        ui.text(x, *y + 9.0, 13.0, Medium, t.dim, text);
        *y += 24.0;
    };
    label(ui, &mut y, "Drucker");
    printer_pick(ui, s, rect(x, y, w, 56.0));
    y += 72.0;
    label(ui, &mut y, "Material");
    material_pick(ui, s, rect(x, y, w, 56.0));
    y += 72.0;
    label(ui, &mut y, "Qualität");
    if let Some(i) = ui.segments(
        rect(x, y, w, 48.0),
        &["Schnell", "Normal", "Fein"],
        s.quality(),
    ) {
        s.set_process(s.qualities()[i]);
    }
    y += 64.0;
    label(ui, &mut y, "Stabilität");
    if let Some(i) = ui.segments(
        rect(x, y, w, 48.0),
        &["Leicht", "Normal", "Stark"],
        s.strength(),
    ) {
        s.set_strength(i);
    }
    y += 62.0;
    let on = s.settings.is_on(Place::Support, "enabled");
    ui.text(x, y + 20.0, 14.0, Bold, t.text, "Stützen");
    if ui.switch(rect(x, y, w, 40.0), on) {
        s.set(Place::Support, "enabled", json!(!on));
        if !on {
            s.set(Place::Support, "type", json!("tree"));
        }
    }
    y += 44.0;
    if on {
        interface_pick(ui, s, rect(x, y, w, 56.0));
        y += 62.0;
    }
    let brim = s.settings.number(Place::Process, "brimWidth") > 0.0;
    ui.text(x, y + 20.0, 14.0, Bold, t.text, "Rand gegen Ablösen");
    if ui.switch(rect(x, y, w, 40.0), brim) {
        s.set(
            Place::Process,
            "brimWidth",
            json!(if brim { 0.0 } else { 5.0 }),
        );
    }
    y += 48.0;
    let more = rect(x, y, w, 40.0);
    let link = ui.width("Alle Einstellungen", 14.0, Bold);
    ui.text(x, y + 20.0, 14.0, Bold, t.accent, "Alle Einstellungen");
    ui.icon(Icon::Right, x + link + 4.0, y + 11.0, 18.0, t.accent);
    if ui.pressed(more) {
        s.expert = true;
    }
    ui.pop_clip();
    calculate(ui, s, rect(r.x, r.bottom() - foot, r.w, foot), wake);
    ui.block(r);
}

fn interface_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let now = s
        .settings
        .number(Place::Process, "supportInterfaceFilament") as usize;
    let mut names = vec!["Trennschicht wie das Teil".to_owned()];
    names.extend((0..s.slots.len()).map(|i| format!("Trennschicht aus {}", slot_name(s, i))));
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
    let note = if now == 0 {
        String::new()
    } else {
        format!("Platz {now}")
    };
    let title = names.get(now).cloned().unwrap_or_default();
    if let Some(i) = ui.pick(ui_id("interface"), r, &title, &note, dot, &list, Some(now)) {
        s.set(Place::Process, "supportInterfaceFilament", json!(i));
    }
}

/// Der eine große Knopf, samt Fehlern und Abbrechen.
pub fn calculate(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    ui.fill(r, 0.0, t.surface);
    ui.fill(rect(r.x, r.y, r.w, 1.0), 0.0, t.border);
    let b = rect(r.x + 20.0, r.y + 18.0, r.w - 40.0, 48.0);
    if let Work::Failed(text) = &s.work {
        let text = text.clone();
        let lines = (ui.width(&text, 13.0, Regular) / (r.w - 72.0))
            .ceil()
            .max(1.0);
        let box_h = lines * 19.0 + 22.0;
        let e = rect(r.x + 12.0, r.y - box_h - 8.0, r.w - 24.0, box_h);
        ui.panel(e, 12.0, t.raised, t.error);
        ui.paragraph(
            e.x + 14.0,
            e.y + 11.0,
            e.w - 28.0,
            13.0,
            Regular,
            t.error,
            &text,
        );
    }
    if matches!(s.work, Work::Running { .. }) {
        if ui.button(
            b,
            Some(Icon::Close),
            "Wird berechnet, abbrechen",
            false,
            true,
        ) {
            s.changed();
        }
    } else if s.sliced.is_some() {
        if ui.button(b, None, "Zur Vorschau", true, true) {
            s.page = Page::Preview;
        }
    } else if ui.button(b, None, "Vorschau berechnen", true, !s.parts.is_empty()) {
        wake(s);
    }
}
