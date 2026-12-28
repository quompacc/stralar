//! Anhalten, weiterdrucken und abbrechen, direkt am laufenden Druck.

use crate::device::Device;
use crate::font::Weight::Medium;
use crate::ui::{Rect, Ui, rect};
use stralar_printer::{Control, Status};

const HIGH: f32 = 38.0;

/// Knöpfe am rechten Ende von `r`. Vor dem Abbrechen wird einmal nachgefragt.
pub fn controls(ui: &mut Ui, d: &mut Device, p: &Status, r: Rect) {
    // Ohne Entwicklermodus nähme der Drucker nichts davon an
    if p.locked {
        return;
    }
    let mut x = r.right();
    let mut button = |ui: &mut Ui, text: &str, main: bool, on: bool| {
        let w = ui.width(text, 15.0, Medium) + 36.0;
        x -= w + 10.0;
        ui.button(rect(x + 10.0, r.y, w, HIGH), None, text, main, on)
    };
    let free = !d.is_asked();
    if d.sure {
        if button(ui, "Nein", false, true) {
            d.sure = false;
        }
        if button(ui, "Ja, abbrechen", true, free) {
            d.sure = false;
            d.control(Control::Stop);
        }
        let t = ui.theme;
        ui.text(
            r.x,
            r.y + HIGH / 2.0,
            14.0,
            Medium,
            t.text,
            "Druck wirklich abbrechen?",
        );
        return;
    }
    if d.is_stopping() {
        let (y, ink) = (r.y + HIGH / 2.0, ui.theme.text);
        let text = "Endet nach dem laufenden Schritt";
        ui.text(r.x, y, 14.0, Medium, ink, text);
    }
    if button(
        ui,
        "Abbrechen",
        false,
        free && Control::Stop.suits(p.activity),
    ) {
        d.sure = true;
    }
    if Control::Resume.suits(p.activity) {
        if button(ui, "Weiterdrucken", true, free) {
            d.control(Control::Resume);
        }
    } else if button(
        ui,
        "Anhalten",
        false,
        free && Control::Pause.suits(p.activity),
    ) {
        d.control(Control::Pause);
    }
}
