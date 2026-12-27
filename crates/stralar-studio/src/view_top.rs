//! Kopfzeile und die Leisten über der 3D-Ansicht.

use crate::camera::Side;
use crate::font::Weight::{Bold, Regular};
use crate::icons::Icon;
use crate::state::{Ask, Page, State, Tool};
use crate::theme::Color;
use crate::ui::{Rect, Ui, rect};
use crate::widgets::ui_id;

pub const TOP: f32 = 64.0;

pub fn top(ui: &mut Ui, s: &mut State) {
    let t = ui.theme;
    let w = ui.size[0];
    ui.fill(rect(0.0, 0.0, w, TOP), 0.0, t.surface);
    ui.fill(rect(0.0, TOP - 1.0, w, 1.0), 0.0, t.border);
    ui.icon(Icon::Printer, 18.0, 20.0, 24.0, t.accent);
    ui.text(52.0, 32.0, 15.0, Bold, t.text, "Stralar Studio");
    if let Some(p) = s.parts.first() {
        let more = if s.parts.len() > 1 {
            format!("{} und {} weitere", p.name, s.parts.len() - 1)
        } else {
            p.name.clone()
        };
        ui.text_in(168.0, 32.0, w / 2.0 - 320.0, 14.0, Regular, t.dim, &more);
    }
    let page = match s.page {
        Page::Prepare => Some(0),
        Page::Preview => Some(1),
        Page::Filament(_) => None,
    };
    match ui.segments(
        rect(w / 2.0 - 116.0, 10.0, 232.0, 44.0),
        &["Vorbereiten", "Vorschau"],
        page,
    ) {
        Some(0) => s.page = Page::Prepare,
        Some(1) if s.sliced.is_some() => s.page = Page::Preview,
        Some(_) => s.message = Some("Erst die Vorschau berechnen".into()),
        None => {}
    }
    // Gilt nur für die Einstellungen, steht deshalb nur dort
    if s.page == Page::Prepare
        && let Some(m) = ui.segments(
            rect(w - 180.0, 10.0, 160.0, 44.0),
            &["Einfach", "Profi"],
            Some(usize::from(s.expert)),
        )
    {
        s.expert = m == 1;
    }
}

/// Werkzeuge für Teile. Jedes steht mit Namen da, immer an derselben Stelle. Ohne
/// ausgewähltes Teil sind alle bis auf „Hinzufügen“ blass.
pub fn tools(ui: &mut Ui, s: &mut State, area: Rect) {
    let t = ui.theme;
    let chosen = s.selected;
    let list = [
        (Icon::Plus, "Hinzufügen"),
        (Icon::Move, "Bewegen"),
        (Icon::Turn, "Drehen"),
        (Icon::Size, "Größe"),
        (Icon::Flat, "Flach legen"),
        (Icon::Copy, "Verdoppeln"),
        (Icon::Trash, "Entfernen"),
    ];
    let r = rect(
        area.x + 16.0,
        area.y + 16.0,
        162.0,
        list.len() as f32 * 44.0 + 12.0,
    );
    ui.panel(r, 14.0, t.surface, t.border);
    for (i, (icon, name)) in list.into_iter().enumerate() {
        let c = rect(r.x + 6.0, r.y + 6.0 + i as f32 * 44.0, r.w - 12.0, 44.0);
        let on = chosen.is_some()
            && matches!(
                (i, s.tool),
                (1, Tool::Move) | (2, Tool::Turn) | (3, Tool::Size)
            );
        let ready = i == 0 || chosen.is_some();
        if on || (ready && ui.hovers(c)) {
            ui.fill(c, 10.0, if on { t.selected } else { t.raised });
        }
        let pale = |mut c: Color| {
            c[3] *= if ready { 1.0 } else { 0.4 };
            c
        };
        let ink = pale(if on { t.accent } else { t.dim });
        ui.icon(icon, c.x + 10.0, c.y + 12.0, 20.0, ink);
        ui.text(
            c.x + 40.0,
            c.y + 22.0,
            14.0,
            if on { Bold } else { Regular },
            pale(t.text),
            name,
        );
        if ui.pressed(c) {
            match (i, chosen) {
                (0, _) => s.ask = Some(Ask::Open),
                (_, None) => s.message = Some("Erst ein Teil anklicken".into()),
                (1, _) => s.tool = Tool::Move,
                (2, _) => s.tool = Tool::Turn,
                (3, _) => s.tool = Tool::Size,
                (4, Some(p)) => s.edit(p, |p| p.lay_flat()),
                (5, Some(p)) => s.copy(p),
                (6, Some(p)) => s.remove(p),
                _ => {}
            }
        }
    }
    ui.block(r);
    if let Some(p) = s.selected {
        tool_panel(ui, s, p, r.x, r.bottom() + 8.0);
    }
}

fn tool_panel(ui: &mut Ui, s: &mut State, p: usize, x: f32, y: f32) {
    let t = ui.theme;
    let show = |v: f32| format!("{:.1}", v).trim_end_matches(".0").replace('.', ",");
    let read = |t: String| {
        t.trim()
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
    };
    match s.tool {
        Tool::Move => {
            let r = rect(x, y, 246.0, 48.0);
            ui.panel(r, 12.0, t.surface, t.border);
            for (i, name) in ["X", "Y"].into_iter().enumerate() {
                let fx = r.x + 12.0 + i as f32 * 114.0;
                ui.text(fx, r.y + 24.0, 14.0, Bold, t.dim, name);
                let at = s.parts[p].at[i];
                if let Some(v) = ui
                    .field(
                        ui_id(["mx", "my"][i]),
                        rect(fx + 18.0, r.y + 7.0, 88.0, 34.0),
                        &show(at),
                        "mm",
                        false,
                        None,
                    )
                    .and_then(read)
                {
                    s.edit(p, |p| p.at[i] = v.clamp(-1000.0, 1000.0));
                }
            }
            ui.block(r);
        }
        Tool::Turn => {
            let r = rect(x, y, 294.0, 48.0);
            ui.panel(r, 12.0, t.surface, t.border);
            for (i, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                if ui.button(
                    rect(r.x + 7.0 + i as f32 * 94.0, r.y + 6.0, 90.0, 36.0),
                    None,
                    &format!("{name} um 90°"),
                    false,
                    true,
                ) {
                    let by = if ui.input.shift { -90.0 } else { 90.0 };
                    s.edit(p, |p| p.turn(i, by));
                }
            }
            ui.block(r);
        }
        Tool::Size => {
            let size = s.parts[p].size();
            let r = rect(x, y, 354.0, 48.0);
            ui.panel(r, 12.0, t.surface, t.border);
            let percent = s.parts[p].scale * 100.0;
            if let Some(v) = ui
                .field(
                    ui_id("scale"),
                    rect(r.x + 7.0, r.y + 7.0, 96.0, 34.0),
                    &show(percent),
                    "%",
                    false,
                    None,
                )
                .and_then(read)
                .filter(|v| *v >= 1.0)
            {
                s.edit(p, |p| p.set_scale(v / 100.0));
            }
            let text = format!(
                "{} × {} × {} mm",
                show(size[0]),
                show(size[1]),
                show(size[2])
            );
            ui.text_in(
                r.x + 116.0,
                r.y + 24.0,
                r.w - 124.0,
                14.0,
                Regular,
                t.dim,
                &text,
            );
            ui.block(r);
        }
    }
}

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
