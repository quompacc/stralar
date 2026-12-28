//! Die einfache Ansicht: die wichtigsten Fragen, in der Reihenfolge der Profi-Reiter.

use crate::font::Weight::{Bold, Regular};
use crate::state::State;
use crate::ui::{Rect, Ui, rect};
use crate::view_profile;
use crate::view_side::{self, PAD, calculate, color, slot_name};
use crate::widgets::{Choice, ui_id};
use serde_json::json;
use std::sync::LazyLock;
use stralar_data::Place;
use stralar_engine::pattern_lines;

/// Höhe des ganzen Inhalts, mit Trennschicht.
const CONTENT: f32 = 590.0;

/// Kante des gezeigten Ausschnitts der Füllung in mm.
const SAMPLE: f64 = 16.0;

/// Wert, Name und Bahnen.
type Sample = (&'static str, &'static str, Vec<Vec<[f64; 2]>>);

/// Die Muster zur Auswahl. „Haut und Kern“ braucht mehrere Werte und
/// steht deshalb nur in der Profi-Ansicht.
static PATTERNS: LazyLock<[Sample; 6]> = LazyLock::new(|| {
    [
        ("grid", "Gitter"),
        ("line", "Linien"),
        ("triangle", "Dreieck"),
        ("honeycomb", "Wabe"),
        ("gyroid", "Gyroid"),
        ("crosshatch", "Wechselgitter"),
    ]
    .map(|(key, name)| (key, name, pattern_lines(key, SAMPLE)))
});

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    let body = view_side::frame(ui, r);
    let body = view_side::setup(ui, s, body);
    let own = !s.own_profiles().is_empty();
    let up = ui.scroll(
        ui_id("simple"),
        body,
        CONTENT + if own { 60.0 } else { 0.0 },
    );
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
        s.pick_process(s.qualities()[i]);
    }
    y += 64.0;
    if own {
        view_profile::own_pick(ui, s, rect(x, y - 8.0, w, 56.0));
        y += 60.0;
    }
    label(ui, &mut y, "Stärke");
    if let Some(i) = ui.segments(
        rect(x, y, w, 48.0),
        &["Leicht", "Normal", "Stark"],
        s.strength(),
    ) {
        s.set_strength(i);
    }
    y += 64.0;
    label(ui, &mut y, "Füllung");
    y += patterns(ui, s, x, y, w) + 14.0;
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

/// Kacheln mit den Mustern, wie sie gedruckt werden. Gibt ihre Höhe zurück.
fn patterns(ui: &mut Ui, s: &mut State, x: f32, y: f32, w: f32) -> f32 {
    const GAP: f32 = 8.0;
    const HIGH: f32 = 78.0;
    let t = ui.theme;
    let now = s.settings.get(Place::Process, "sparseInfillPattern");
    let now = now.as_str().unwrap_or_default().to_owned();
    let wide = (w - 2.0 * GAP) / 3.0;
    for (i, (key, name, lines)) in PATTERNS.iter().enumerate() {
        let (column, row) = ((i % 3) as f32, (i / 3) as f32);
        let c = rect(
            x + column * (wide + GAP),
            y + row * (HIGH + GAP),
            wide,
            HIGH,
        );
        let on = now == *key;
        let fill = if on || ui.hovers(c) {
            t.selected
        } else {
            t.raised
        };
        ui.panel(c, 12.0, fill, if on { t.accent } else { t.border });
        let side = 42.0;
        let k = side / SAMPLE as f32;
        let from = [c.x + (c.w - side) / 2.0, c.y + 8.0];
        let ink = if on { t.accent } else { t.dim };
        for l in lines {
            let at = |p: [f64; 2]| [from[0] + p[0] as f32 * k, from[1] + p[1] as f32 * k];
            for ends in l.windows(2) {
                ui.line(at(ends[0]), at(ends[1]), 1.3, ink);
            }
        }
        let below = rect(c.x, c.y + 53.0, c.w, 20.0);
        ui.centered(below, 12.5, if on { Bold } else { Regular }, t.text, name);
        if ui.pressed(c) && !on {
            s.set(Place::Process, "sparseInfillPattern", json!(key));
        }
    }
    2.0 * HIGH + GAP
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
    let note = now.checked_sub(1).map(|i| s.place_text(i));
    let note = note.unwrap_or_default();
    let title = names.get(now).cloned().unwrap_or_default();
    if let Some(i) = ui.pick(ui_id("interface"), r, &title, &note, dot, &list, Some(now)) {
        s.set(Place::Process, "supportInterfaceFilament", json!(i));
    }
}
