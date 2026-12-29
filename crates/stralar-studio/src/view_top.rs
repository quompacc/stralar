//! Kopfzeile und die Leisten über der 3D-Ansicht.

use crate::camera::Side;
use crate::font::Weight::{Bold, Regular};
use crate::frame::{self, Frame};
use crate::icons::Icon;
use crate::state::{Page, State};
use crate::ui::{Rect, Ui, rect};
use crate::widgets::mix;

pub const TOP: f32 = frame::HEIGHT;

pub fn top(ui: &mut Ui, s: &mut State, frame: &mut Frame) {
    let t = ui.theme;
    let w = ui.size[0];
    ui.fill(rect(0.0, 0.0, w, TOP), 0.0, t.surface);
    ui.fill(rect(0.0, TOP - 1.0, w, 1.0), 0.0, t.border);
    ui.icon(Icon::Layers, 18.0, 15.0, 22.0, t.accent);
    ui.text(50.0, TOP / 2.0, 15.0, Bold, t.text, "Stralar Studio");
    if let Some(p) = s.parts.first() {
        let more = if s.parts.len() > 1 {
            {
                let n = s.parts.len() - 1;
                let end = if n == 1 { "weiteres" } else { "weitere" };
                format!("{} und {n} {end}", p.name)
            }
        } else {
            p.name.clone()
        };
        ui.text_in(
            168.0,
            TOP / 2.0,
            w / 2.0 - 354.0,
            14.0,
            Regular,
            t.dim,
            &more,
        );
    }
    let page = match s.page {
        Page::Prepare => Some(0),
        Page::Preview => Some(1),
        Page::Device => Some(2),
        Page::Filament(_) => None,
    };
    match ui.segments(
        rect(w / 2.0 - 166.0, 8.0, 332.0, 36.0),
        &["Vorbereiten", "Vorschau", "Drucker"],
        page,
    ) {
        Some(0) => s.page = Page::Prepare,
        Some(2) => s.page = Page::Device,
        Some(1) if s.sliced.is_some() => s.page = Page::Preview,
        Some(_) => s.message = Some("Erst die Vorschau berechnen".into()),
        None => {}
    }
    // Gilt nur für die Einstellungen, steht deshalb nur dort
    if s.page == Page::Prepare
        && let Some(m) = ui.segments(
            rect(frame.start(w) - 176.0, 8.0, 160.0, 36.0),
            &["Einfach", "Profi"],
            Some(usize::from(s.expert)),
        )
    {
        s.expert = m == 1;
    }
    frame.bar(ui);
}

/// Blickrichtungen und, nur beim Vorbereiten, der Weg zurück.
pub fn views(ui: &mut Ui, s: &mut State, area: Rect) {
    let t = ui.theme;
    let names = ["Teile", "Platte", "Oben", "Vorne", "Seite"];
    let widths = names.map(|n| ui.width(n, 13.0, Regular) + 24.0);
    let r = rect(
        area.x + 16.0,
        area.bottom() - 60.0,
        widths.iter().sum::<f32>() + 8.0,
        44.0,
    );
    ui.panel(r, 12.0, t.surface, t.border);
    let mut x = r.x + 4.0;
    for (i, (name, w)) in names.into_iter().zip(widths).enumerate() {
        let c = rect(x, r.y + 4.0, w, 36.0);
        if ui.hovers(c) {
            ui.fill(c, 8.0, t.raised);
        }
        ui.centered(c, 13.0, Regular, t.dim, name);
        if ui.pressed(c) {
            match i {
                0 => s.look_at_parts(),
                1 => s.look(Side::Free),
                2 => s.look(Side::Top),
                3 => s.look(Side::Front),
                _ => s.look(Side::Right),
            }
        }
        x += w;
    }
    ui.block(r);
    if s.page == Page::Prepare {
        steps(ui, s, r.right() + 10.0, r.y);
    }
}

fn steps(ui: &mut Ui, s: &mut State, x: f32, y: f32) {
    let t = ui.theme;
    let list = [(Icon::Undo, "Rückgängig"), (Icon::Redo, "Wiederholen")];
    let widths = list.map(|(_, n)| ui.width(n, 13.0, Regular) + 50.0);
    let r = rect(x, y, widths.iter().sum::<f32>() + 8.0, 44.0);
    ui.panel(r, 12.0, t.surface, t.border);
    let mut x = r.x + 4.0;
    for (i, ((icon, name), w)) in list.into_iter().zip(widths).enumerate() {
        let c = rect(x, r.y + 4.0, w, 36.0);
        let ready = s.history.can()[i];
        if ready && ui.hovers(c) {
            ui.fill(c, 8.0, t.raised);
        }
        let ink = if ready {
            t.dim
        } else {
            mix(t.dim, t.surface, 0.6)
        };
        ui.icon(icon, c.x + 11.0, c.y + 9.0, 18.0, ink);
        ui.text(c.x + 37.0, c.y + 18.0, 13.0, Regular, ink, name);
        if ui.pressed(c) && ready {
            if i == 0 { s.undo() } else { s.redo() }
        }
        x += w;
    }
    ui.block(r);
}

/// Meldung unten in der Mitte der Ansicht.
pub fn message(ui: &mut Ui, s: &mut State, area: Rect) {
    let Some(text) = s.message.clone() else {
        return;
    };
    let t = ui.theme;
    let w = (ui.width(&text, 14.0, Regular) + 80.0).min(area.w - 40.0);
    let r = rect(area.x + (area.w - w) / 2.0, area.bottom() - 124.0, w, 44.0);
    ui.panel(r, 12.0, t.surface, t.border);
    ui.text_in(
        r.x + 16.0,
        r.y + 22.0,
        r.w - 60.0,
        14.0,
        Regular,
        t.text,
        &text,
    );
    if ui.icon_button(
        rect(r.right() - 40.0, r.y + 6.0, 32.0, 32.0),
        Icon::Close,
        t.dim,
    ) {
        s.message = None;
    }
    ui.block(r);
}
