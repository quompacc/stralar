//! Karte mit den Teilen, oben rechts in der Ansicht.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::State;
use crate::ui::{Rect, Ui, rect};
use crate::widgets::ui_id;

pub const WIDTH: f32 = 260.0;

pub fn card(ui: &mut Ui, s: &mut State, area: Rect) {
    if s.parts.is_empty() {
        return;
    }
    let t = ui.theme;
    let room = crate::view_tools::free_until(s, area) - area.y - 16.0 - 48.0;
    let shown = s.parts.len().min(8).min((room / 54.0) as usize);
    let r = rect(
        area.right() - WIDTH - 16.0,
        area.y + 16.0,
        WIDTH,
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
        let floats = s.parts[i].lift > 0.0;
        let good = s.on_plate(&s.parts[i]) && !floats;
        let size = s.parts[i].size();
        let note = if good {
            format!("{:.0} × {:.0} × {:.0} mm", size[0], size[1], size[2])
        } else if floats {
            "Schwebt über der Platte".into()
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
