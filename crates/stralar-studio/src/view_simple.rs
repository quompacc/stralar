//! Die einfache Ansicht: die wichtigsten Fragen, in der Reihenfolge der Profi-Reiter.

use crate::font::Weight::{Bold, Regular};
use crate::state::State;
use crate::ui::{Rect, Ui, rect};
use crate::view_side::{self, PAD, calculate, color, slot_name};
use crate::widgets::{Choice, ui_id};
use serde_json::json;
use stralar_data::Place;

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    let body = view_side::frame(ui, r);
    let body = view_side::setup(ui, s, body);
    let up = ui.scroll(ui_id("simple"), body, 370.0);
    ui.push_clip(body);
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let mut y = body.y + 10.0 - up;
    let label = |ui: &mut Ui, y: &mut f32, text: &str| {
        view_side::label(ui, x, *y, text);
        *y += 24.0;
    };
    label(ui, &mut y, "Qualität");
    if let Some(i) = ui.segments(
        rect(x, y, w, 48.0),
        &["Schnell", "Normal", "Fein"],
        s.quality(),
    ) {
        s.set_process(s.qualities()[i]);
    }
    y += 64.0;
    label(ui, &mut y, "Stärke");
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
    let painted = !on && stralar_engine::paints_support(&s.parts);
    if painted {
        let tx = x + ui.width("Stützen", 14.0, Bold) + 10.0;
        ui.text(tx, y + 20.0, 13.0, Regular, t.dim, "nur wo aufgemalt");
    }
    if ui.switch(rect(x, y, w, 40.0), on) {
        s.set(Place::Support, "enabled", json!(!on));
        if !on {
            s.set(Place::Support, "type", json!("tree"));
        }
    }
    y += 44.0;
    if on || painted {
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
    ui.pop_clip();
    calculate(ui, s, r, wake);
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
