//! Der fertige Druck in der Leiste der Seite „Drucker“: woraus er entsteht, was vorher
//! geschieht und der Knopf, der ihn startet.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::{Page, State};
use crate::ui::{Rect, Ui, rect};
use crate::view_preview::{duration, grams};
use crate::view_side::{FOOT, PAD, color, main_button, slot_name};
use stralar_printer::Stage;

const ROW: f32 = 34.0;
const SWITCH: f32 = 44.0;
const WARNING: f32 = 28.0;

/// Platz, den [`section`] braucht.
pub fn height(s: &State) -> f32 {
    let Some(sliced) = &s.sliced else { return 0.0 };
    let hurdles = s.hurdles().len() as f32 * 28.0;
    let count = if s.printer.klipper { 1.0 } else { 3.0 };
    let switches = if hurdles > 0.0 { 0.0 } else { count * SWITCH };
    let warning = if sliced.turns > 1 { WARNING } else { 0.0 };
    64.0 + sliced.usage.len() as f32 * ROW + warning + hurdles + switches + 16.0
}

pub fn section(ui: &mut Ui, s: &mut State, r: Rect) {
    let Some(sliced) = s.sliced.clone() else {
        return;
    };
    let t = ui.theme;
    ui.fill(rect(r.x - PAD, r.y, r.w + 2.0 * PAD, 1.0), 0.0, t.border);
    ui.text(r.x, r.y + 28.0, 15.0, Bold, t.text, "Dieser Druck");
    let total: Option<f64> = sliced.usage.iter().map(|u| u.grams).sum();
    let mut facts = duration(sliced.seconds);
    if let Some(g) = total {
        facts += &format!(", {}", grams(g));
    }
    let w = ui.width(&facts, 13.0, Regular);
    ui.text(r.right() - w, r.y + 28.0, 13.0, Regular, t.dim, &facts);
    let mut y = r.y + 48.0;
    for u in &sliced.usage {
        let mid = y + ROW / 2.0;
        // Die Farbe, die wirklich im Fach steckt
        let dot = s.tray(u.slot).and_then(|t| t.color);
        let dot = color(dot.unwrap_or(s.slots[u.slot].color));
        ui.panel(rect(r.x, mid - 9.0, 18.0, 18.0), 9.0, dot, t.border);
        let place = s.place_text(u.slot);
        let w = ui.width(&place, 13.0, Regular);
        let name = slot_name(s, u.slot);
        ui.text_in(r.x + 28.0, mid, r.w - 40.0 - w, 14.0, Medium, t.text, &name);
        ui.text(r.right() - w, mid, 13.0, Regular, t.dim, &place);
        y += ROW;
    }
    y += 4.0;
    if sliced.turns > 1 {
        // Wie hoch der Drucker beim Anhalten steigt, bestimmt er selbst. Neben fertigen Teilen
        // könnte es zu wenig sein
        ui.icon(Icon::Warning, r.x, y, 18.0, t.warning);
        let text = "Teil für Teil: bitte nicht anhalten";
        ui.text_in(r.x + 28.0, y + 9.0, r.w - 28.0, 14.0, Medium, t.text, text);
        y += WARNING;
    }
    let hurdles = s.hurdles();
    for text in &hurdles {
        ui.icon(Icon::Warning, r.x, y, 18.0, t.warning);
        ui.text_in(r.x + 28.0, y + 9.0, r.w - 28.0, 14.0, Medium, t.text, text);
        y += 28.0;
    }
    if !hurdles.is_empty() {
        return;
    }
    let out = &mut s.device.out;
    // Der Voron vermisst die Platte in seinem Startmakro immer, und am Ende zieht er das
    // Filament heraus
    let klipper = s.printer.klipper;
    let ready = if klipper {
        "Platte leer, Filament geladen"
    } else {
        "Druckplatte ist leer"
    };
    let all = [
        ("Druckplatte vermessen", &mut out.level),
        ("Materialfluss einmessen", &mut out.flow),
        (ready, &mut out.cleared),
    ];
    for (name, on) in all.into_iter().skip(if klipper { 2 } else { 0 }) {
        let row = rect(r.x, y, r.w, SWITCH);
        ui.text(r.x, y + SWITCH / 2.0, 14.0, Medium, t.text, name);
        if ui.switch(row, *on) {
            *on = !*on;
        }
        y += SWITCH;
    }
}

/// Der große Knopf, solange ein Drucker verbunden ist, samt Fehlern und Abbrechen.
pub fn button(ui: &mut Ui, s: &mut State, side: Rect) {
    let t = ui.theme;
    let b = main_button(side);
    match s.device.out.stage.clone() {
        Some(Stage::Uploading(percent)) => {
            if ui.progress(b, "Wird gesendet", u32::from(percent)) {
                s.device.out.stop();
            }
            return;
        }
        // Ab hier lässt es sich nur noch am Drucker abbrechen
        Some(Stage::Starting) => {
            ui.button(b, None, "Wird gestartet …", true, false);
            return;
        }
        Some(Stage::Failed(why)) => {
            let lines = (ui.width(&why, 13.0, Regular) / (side.w - 72.0)).ceil();
            let h = lines.max(1.0) * 19.0 + 22.0;
            let e = rect(
                side.x + 12.0,
                side.bottom() - FOOT - h - 8.0,
                side.w - 24.0,
                h,
            );
            ui.panel(e, 12.0, t.raised, t.error);
            let (x, y, w) = (e.x + 14.0, e.y + 11.0, e.w - 28.0);
            ui.paragraph(x, y, w, 13.0, Regular, t.error, &why);
        }
        _ => {}
    }
    if s.sliced.is_none() {
        if ui.button(b, None, "Druck vorbereiten", true, true) {
            s.page = Page::Prepare;
        }
        return;
    }
    let ready = s.may_print() && s.device.out.cleared && !s.device.out.is_busy();
    if ui.button(b, Some(Icon::Printer), "Jetzt drucken", true, ready) {
        s.device.out.stage = None;
        s.device.out.wanted = true;
        ui.again = true;
    }
}
