//! Die Felder der Werkzeuge zum Bemalen.

use crate::font::Weight::{Bold, Medium};
use crate::state::{State, Way};
use crate::ui::{Rect, Ui, rect};
use crate::view_side::color;
use crate::view_tools::{PANEL, height, number};
use crate::widgets::GROOVE;
use stralar_engine::Slot;
use stralar_mesh::{Coat, Mark};

/// Auswahl eines Materialplatzes, davor `none` für keinen. Gibt den angeklickten zurück.
pub fn inks(
    ui: &mut Ui,
    slots: &[Slot],
    r: Rect,
    none: &str,
    chosen: Option<u8>,
) -> Option<Option<u8>> {
    let t = ui.theme;
    ui.fill(r, GROOVE, t.raised);
    let first = ui.width(none, 13.0, Bold) + 18.0;
    let w = (r.w - 8.0 - first) / slots.len() as f32;
    let mut out = None;
    for i in 0..=slots.len() {
        let c = if i == 0 {
            rect(r.x + 4.0, r.y + 4.0, first, r.h - 8.0)
        } else {
            let x = r.x + 4.0 + first + (i - 1) as f32 * w;
            rect(x, r.y + 4.0, w, r.h - 8.0)
        };
        let own = i.checked_sub(1).map(|k| k as u8);
        let on = chosen == own;
        if on {
            ui.panel(c, GROOVE - 2.0, t.control, t.rim);
        } else if ui.hovers(c) {
            ui.fill(c, GROOVE - 2.0, t.selected);
        }
        let (ink, weight) = if on { (t.text, Bold) } else { (t.dim, Medium) };
        if let Some(slot) = i.checked_sub(1).map(|k| &slots[k]) {
            let dot = rect(c.x + 7.0, c.y + c.h / 2.0 - 7.0, 14.0, 14.0);
            ui.panel(dot, 7.0, color(slot.color), t.rim);
            let name = &slot.filament().material;
            let tx = dot.right() + 5.0;
            let room = c.right() - tx - 2.0;
            // Bei vielen Plätzen reicht es nur für die Farbe
            if room > 24.0 {
                ui.text_in(tx, c.y + c.h / 2.0, room, 13.0, weight, ink, name);
            }
        } else {
            ui.centered(c, 13.0, weight, ink, none);
        }
        if ui.pressed(c) && !on {
            out = Some(own);
        }
    }
    out
}

/// Material für Stellen, Flächen oder ganze Teile.
pub fn color_panel(ui: &mut Ui, s: &mut State, x: f32, y: f32) {
    let t = ui.theme;
    let r = rect(x, y, PANEL, height(s.tool));
    ui.panel(r, 12.0, t.surface, t.border);
    let row = rect(r.x + 7.0, r.y + 6.0, r.w - 14.0, 38.0);
    if let Some(ink) = inks(ui, &s.slots, row, "Radieren", s.ink) {
        s.ink = ink;
    }
    let ways = [Way::Brush, Way::Face, Way::Part];
    let chosen = ways.iter().position(|w| *w == s.brush_way);
    let row = rect(r.x + 7.0, r.y + 50.0, 178.0, 38.0);
    if let Some(i) = ui.segments(row, &["Pinsel", "Fläche", "Teil"], chosen) {
        s.brush_way = ways[i];
    }
    if s.brush_way == Way::Brush {
        let f = rect(r.x + 189.0, r.y + 52.0, 72.0, 34.0);
        if let Some(v) = number(ui, "brush", f, s.brush_size, "mm") {
            s.brush_size = v.clamp(0.5, 100.0);
        }
    }
    let any = s
        .parts
        .iter()
        .any(|p| p.is_painted(Coat::Color) || p.color.is_some());
    let b = rect(r.right() - 89.0, r.y + 51.0, 82.0, 36.0);
    if ui.button(b, None, "Alles weg", false, any) {
        s.wipe(Coat::Color);
    }
    ui.block(r);
}

/// Stützen und Naht: hierhin, nicht hier, wegwischen.
pub fn paint_panel(ui: &mut Ui, s: &mut State, coat: Coat, x: f32, y: f32) {
    let t = ui.theme;
    let r = rect(x, y, PANEL, height(s.tool));
    ui.panel(r, 12.0, t.surface, t.border);
    let marks = [Some(Mark::Here), Some(Mark::Never), None];
    let names = match coat {
        Coat::Support => ["Stützen", "Keine", "Radieren"],
        Coat::Seam | Coat::Color => ["Hierhin", "Nicht hier", "Radieren"],
    };
    let chosen = marks.iter().position(|m| *m == s.brush);
    let row = rect(r.x + 7.0, r.y + 6.0, r.w - 14.0, 38.0);
    if let Some(i) = ui.segments(row, &names, chosen) {
        s.brush = marks[i];
    }
    let how = rect(r.x + 7.0, r.y + 50.0, 154.0, 38.0);
    if let Some(i) = ui.segments(
        how,
        &["Pinsel", "Fläche"],
        Some(usize::from(s.brush_way != Way::Brush)),
    ) {
        s.brush_way = [Way::Brush, Way::Face][i];
    }
    if s.brush_way == Way::Brush {
        let f = rect(r.x + 169.0, r.y + 52.0, 80.0, 34.0);
        if let Some(v) = number(ui, "brush", f, s.brush_size, "mm") {
            s.brush_size = v.clamp(0.5, 100.0);
        }
    }
    let any = s.parts.iter().any(|p| p.is_painted(coat));
    let b = rect(r.right() - 97.0, r.y + 51.0, 90.0, 36.0);
    if ui.button(b, None, "Alles weg", false, any) {
        s.wipe(coat);
    }
    ui.block(r);
}
