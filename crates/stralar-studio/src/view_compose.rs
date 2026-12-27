//! Die Felder der Werkzeuge „Kombinieren“ und „Text“.

use crate::font::Weight::{Medium, Regular};
use crate::state::State;
use crate::ui::{Ui, rect};
use crate::view_paint::inks;
use crate::view_tools::{PANEL, height, number};
use crate::widgets::{choices, ui_id};
use stralar_mesh::Join;

pub fn join_panel(ui: &mut Ui, s: &mut State, x: f32, y: f32) {
    let (Some(own), Some(other)) = (s.selected, s.partner()) else {
        return;
    };
    let t = ui.theme;
    let r = rect(x, y, PANEL, height(s.tool));
    ui.panel(r, 12.0, t.surface, t.border);
    let others: Vec<usize> = (0..s.parts.len()).filter(|i| *i != own).collect();
    let names: Vec<String> = others.iter().map(|i| s.parts[*i].name.clone()).collect();
    let list = choices(names.iter().map(String::as_str));
    let chosen = others.iter().position(|i| *i == other);
    let row = rect(r.x + 7.0, r.y + 7.0, r.w - 14.0, 40.0);
    ui.text(row.x + 6.0, row.y + 20.0, 14.0, Medium, t.dim, "Mit");
    let row = rect(row.x + 40.0, row.y, row.w - 40.0, row.h);
    let name = s.parts[other].name.clone();
    if let Some(i) = ui.pick(ui_id("partner"), row, &name, "", None, &list, chosen) {
        s.partner = Some(others[i]);
    }
    let ways = [Join::Both, Join::Less, Join::Shared];
    let row = rect(r.x + 7.0, r.y + 53.0, r.w - 14.0, 38.0);
    let chosen = ways.iter().position(|w| *w == s.join_how);
    if let Some(i) = ui.segments(row, &["Verbinden", "Abziehen", "Schnittmenge"], chosen) {
        s.join_how = ways[i];
    }
    let own = &s.parts[own].name;
    let text = match s.join_how {
        Join::Both => "Beide werden ein Teil".into(),
        Join::Less => format!("{own} ohne {name}"),
        Join::Shared => "Nur was beide teilen, bleibt".into(),
    };
    ui.text_in(
        r.x + 14.0,
        r.y + 117.0,
        r.w - 140.0,
        13.0,
        Regular,
        t.dim,
        &text,
    );
    let b = rect(r.right() - 117.0, r.y + 98.0, 110.0, 36.0);
    if ui.button(b, None, "Übernehmen", true, true) {
        s.join();
    }
    ui.block(r);
}

pub fn text_panel(ui: &mut Ui, s: &mut State, x: f32, y: f32) {
    let t = ui.theme;
    let r = rect(x, y, PANEL, height(s.tool));
    ui.panel(r, 12.0, t.surface, t.border);
    let l = &mut s.lettering;
    let row = rect(r.x + 7.0, r.y + 7.0, r.w - 14.0, 38.0);
    if let Some(v) = ui.field(
        ui_id("words"),
        row,
        &l.words,
        "",
        false,
        Some((None, "Text eingeben")),
    ) {
        l.words = v;
    }
    for (i, (name, id, value, unit)) in [
        ("Höhe", "letters", &mut l.size, "mm"),
        ("Tiefe", "depth", &mut l.deep, "mm"),
        ("Winkel", "lean", &mut l.angle, "°"),
    ]
    .into_iter()
    .enumerate()
    {
        let c = rect(r.x + 7.0 + i as f32 * 114.0, r.y + 53.0, 112.0, 34.0);
        let label = if i == 2 { 52.0 } else { 40.0 };
        ui.text(c.x + 3.0, c.y + 17.0, 13.0, Medium, t.dim, name);
        let f = rect(c.x + label, c.y, c.w - label - 2.0, c.h);
        if let Some(v) = number(ui, id, f, *value, unit) {
            *value = match i {
                0 => v.clamp(1.0, 200.0),
                1 => v.clamp(0.1, 50.0),
                _ => v.clamp(-360.0, 360.0),
            };
        }
    }
    let row = rect(r.x + 7.0, r.y + 94.0, r.w - 14.0, 38.0);
    if let Some(ink) = inks(ui, &s.slots, row, "Wie Teil", l.ink) {
        l.ink = ink;
    }
    let row = rect(r.x + 7.0, r.y + 142.0, 178.0, 38.0);
    if let Some(i) = ui.segments(row, &["Erhaben", "Vertieft"], Some(usize::from(l.sunk))) {
        l.sunk = i == 1;
    }
    let b = rect(r.right() - 161.0, r.y + 143.0, 154.0, 36.0);
    let (name, ready) = match l {
        _ if l.words.trim().is_empty() => ("Übernehmen", false),
        _ if l.on.is_none() => ("Teil anklicken", false),
        _ => ("Übernehmen", true),
    };
    if ui.button(b, None, name, true, ready) {
        s.write();
    }
    ui.block(r);
}
