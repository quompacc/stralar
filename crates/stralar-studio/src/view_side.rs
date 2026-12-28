//! Die Seitenleiste: auf jeder Seite rechts, gleich breit und gleich aufgeteilt.
//!
//! Oben Drucker, Material und Druckplatte, darunter der Inhalt der Seite, unten der eine große Knopf.

use crate::font::Weight::{Medium, Regular};
use crate::state::{Page, State, Work};
use crate::theme::Color;
use crate::ui::{Rect, Ui, rect};
use crate::widgets::{Choice, choices, ui_id};
use stralar_data::{Plate, Printer, printers};

pub const WIDTH: f32 = 420.0;
pub const FOOT: f32 = 84.0;
/// Abstand des Inhalts zum Rand der Leiste.
pub const PAD: f32 = 20.0;
const SETUP: f32 = 182.0;

/// Teilt das Fenster unter der Kopfzeile in Ansicht und Seitenleiste.
pub fn split(body: Rect) -> (Rect, Rect) {
    let w = body.w - WIDTH;
    (
        rect(body.x, body.y, w, body.h),
        rect(body.x + w, body.y, WIDTH, body.h),
    )
}

/// Zeichnet die leere Leiste und gibt den Platz über dem großen Knopf zurück.
pub fn frame(ui: &mut Ui, r: Rect) -> Rect {
    let t = ui.theme;
    ui.fill(r, 0.0, t.surface);
    ui.fill(rect(r.x, r.y, 1.0, r.h), 0.0, t.border);
    ui.fill(rect(r.x, r.bottom() - FOOT, r.w, 1.0), 0.0, t.border);
    rect(r.x, r.y, r.w, r.h - FOOT)
}

pub fn main_button(r: Rect) -> Rect {
    rect(r.x + PAD, r.bottom() - FOOT + 18.0, r.w - 2.0 * PAD, 48.0)
}

pub fn label(ui: &mut Ui, x: f32, y: f32, text: &str) {
    let c = ui.theme.dim;
    ui.text(x, y + 9.0, 13.0, Medium, c, text);
}

/// Drucker, Material und Druckplatte. Gibt den Platz darunter zurück.
pub fn setup(ui: &mut Ui, s: &mut State, r: Rect) -> Rect {
    let t = ui.theme;
    let (x, y) = (r.x + PAD, r.y + 16.0);
    let left = 150.0;
    let right = r.w - 2.0 * PAD - left - 10.0;
    label(ui, x, y, "Drucker");
    label(ui, x + left + 10.0, y, "Material");
    printer_pick(ui, s, rect(x, y + 24.0, left, 56.0));
    material_pick(ui, s, rect(x + left + 10.0, y + 24.0, right, 56.0));
    plate_pick(ui, s, rect(x, y + 88.0, r.w - 2.0 * PAD, 56.0));
    ui.fill(rect(r.x, r.y + SETUP - 6.0, r.w, 1.0), 0.0, t.border);
    rect(r.x, r.y + SETUP, r.w, r.h - SETUP)
}

fn printer_pick(ui: &mut Ui, s: &mut State, r: Rect) {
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

fn material_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let mut names: Vec<String> = (0..s.slots.len())
        .map(|i| match s.is_empty(i) {
            true => format!("{}  Leer", s.place(i)),
            false => format!("{}  {}", s.place(i), slot_name(s, i)),
        })
        .collect();
    names.push("Anderes Filament …".into());
    let list: Vec<Choice> = names
        .iter()
        .enumerate()
        .map(|(i, n)| Choice {
            name: n,
            dot: s
                .slots
                .get(i)
                .filter(|_| !s.is_empty(i))
                .map(|q| color(q.color)),
        })
        .collect();
    let dot = color(s.slots[s.model_slot].color);
    let f = s.slots[s.model_slot].filament().clone();
    let mut note = s.place_text(s.model_slot);
    if s.slots[s.model_slot].own.is_some() {
        note += ", eigenes";
    } else if f.vendor != "Generic" {
        note = format!("{note}, {}", f.vendor);
    }
    if let Some(i) = ui.pick(
        ui_id("material"),
        r,
        &f.name,
        &note,
        Some(dot),
        &list,
        Some(s.model_slot),
    ) {
        if s.is_empty(i) {
            s.message = Some(format!("{} ist leer", s.place_text(i)));
        } else if i < s.slots.len() {
            s.model_slot = i;
            s.changed();
        } else {
            s.candidate = Some(s.pick_of(s.model_slot));
            s.page = Page::Filament(s.model_slot);
        }
    }
}

/// Die aufgelegte Platte. Mit ihr ändern sich Betttemperatur und Abstand der ersten Schicht.
fn plate_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let f = s.slots[s.model_slot].filament();
    let v = f.for_printer(&s.printer.id);
    let heat = |p: Plate| match v.and_then(|v| v.bed(p)) {
        Some((first, _)) => format!("{first:.0} °C"),
        None => format!("nicht für {}", f.material),
    };
    let names = Plate::ALL.map(|p| format!("{}, {}", p.name(), heat(p)));
    let note = format!("Druckplatte, {}", heat(s.plate));
    let now = Plate::ALL.iter().position(|p| *p == s.plate);
    if let Some(i) = ui.pick(
        ui_id("plate"),
        r,
        s.plate.name(),
        &note,
        None,
        &choices(names.iter().map(String::as_str)),
        now,
    ) && Plate::ALL[i] != s.plate
    {
        s.plate = Plate::ALL[i];
        s.device.out.cleared = false;
        s.changed();
    }
}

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

pub fn slot_name(s: &State, i: usize) -> String {
    let f = s.slots[i].filament();
    if f.vendor == "Generic" || s.slots[i].own.is_some() {
        f.name.clone()
    } else {
        format!("{} {}", f.vendor, f.name)
    }
}

/// Der eine große Knopf, samt Fehlern und Abbrechen.
pub fn calculate(ui: &mut Ui, s: &mut State, r: Rect, wake: &dyn Fn(&mut State)) {
    let t = ui.theme;
    let b = main_button(r);
    if let Work::Failed(text) = &s.work {
        let text = text.clone();
        let lines = (ui.width(&text, 13.0, Regular) / (r.w - 72.0))
            .ceil()
            .max(1.0);
        let box_h = lines * 19.0 + 22.0;
        let e = rect(
            r.x + 12.0,
            r.bottom() - FOOT - box_h - 8.0,
            r.w - 24.0,
            box_h,
        );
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
    if let Work::Running { progress, .. } = &s.work {
        let percent = progress.percent();
        if ui.progress(b, "Wird berechnet", percent) {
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
