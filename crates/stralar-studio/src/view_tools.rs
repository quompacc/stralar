//! Werkzeuge links oben und ihr Feld darunter.

use crate::cutting::{CUT_SIDES, Found, Hold, Keep};
use crate::font::Weight::{Bold, Regular};
use crate::icons::Icon;
use crate::mouse::on_screen;
use crate::state::{Ask, State, Tool};
use crate::theme::Color;
use crate::ui::{Rect, Ui, rect};
use crate::widgets::ui_id;
use crate::{view_compose, view_paint};
use stralar_mesh::{Coat, Pin};

/// Was ein Eintrag der Leiste tut.
#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Open,
    Arrange,
    Use(Tool),
    Flat,
    Copy,
    Remove,
}

/// Erst die ganze Platte, dann alles für das ausgewählte Teil.
pub const LIST: [(Icon, &str, Do); 16] = [
    (Icon::Plus, "Hinzufügen", Do::Open),
    (Icon::Arrange, "Anordnen", Do::Arrange),
    (Icon::Measure, "Messen", Do::Use(Tool::Measure)),
    (Icon::Move, "Bewegen", Do::Use(Tool::Move)),
    (Icon::Turn, "Drehen", Do::Use(Tool::Turn)),
    (Icon::Size, "Größe", Do::Use(Tool::Size)),
    (Icon::Flat, "Gut hinlegen", Do::Flat),
    (Icon::Mirror, "Spiegeln", Do::Use(Tool::Mirror)),
    (Icon::Cut, "Schneiden", Do::Use(Tool::Cut)),
    (Icon::Join, "Kombinieren", Do::Use(Tool::Join)),
    (Icon::Text, "Text", Do::Use(Tool::Text)),
    (
        Icon::PaintColor,
        "Farbe malen",
        Do::Use(Tool::Paint(Coat::Color)),
    ),
    (
        Icon::PaintSupport,
        "Stützen malen",
        Do::Use(Tool::Paint(Coat::Support)),
    ),
    (
        Icon::PaintSeam,
        "Naht malen",
        Do::Use(Tool::Paint(Coat::Seam)),
    ),
    (Icon::Copy, "Verdoppeln", Do::Copy),
    (Icon::Trash, "Entfernen", Do::Remove),
];

/// Höhe eines Eintrags. In niedrigen Fenstern rückt die Leiste zusammen.
const ROW: f32 = 36.0;
/// So viel nehmen die Blickrichtungen unten ein, samt Abstand.
const FOOT: f32 = 68.0;
/// Breite des größten Felds.
pub const PANEL: f32 = 354.0;

/// Platz der Leiste.
fn bar(area: Rect) -> Rect {
    let row = ((area.h - 16.0 - FOOT - 12.0) / LIST.len() as f32).min(ROW);
    let h = LIST.len() as f32 * row + 12.0;
    rect(area.x + 16.0, area.y + 16.0, 162.0, h)
}

/// Höhe des Felds zu einem Werkzeug.
pub fn height(tool: Tool) -> f32 {
    match tool {
        Tool::Move | Tool::Turn | Tool::Size | Tool::Mirror | Tool::Measure => 48.0,
        Tool::Paint(_) => 94.0,
        Tool::Cut => 166.0,
        Tool::Join => 142.0,
        Tool::Text => 188.0,
    }
}

/// Ecke des Felds: oben neben der Leiste. In schmalen Fenstern stehen dort die Teile, dann
/// kommt es nach unten, über die Blickrichtungen.
fn panel_at(tool: Tool, area: Rect) -> (f32, f32) {
    let r = bar(area);
    let beside = area.w >= 2.0 * 16.0 + r.w + 8.0 + PANEL + 8.0 + crate::view_parts::WIDTH;
    let y = if beside {
        r.y
    } else {
        area.bottom() - FOOT - height(tool)
    };
    (r.right() + 8.0, y)
}

/// Bis hierhin darf die Karte mit den Teilen reichen.
pub fn free_until(s: &State, area: Rect) -> f32 {
    match panel_at(s.tool, area).1 {
        y if y > area.y + 16.0 => y - 8.0,
        _ => area.bottom() - FOOT,
    }
}

/// Werkzeuge für Teile. Jedes steht mit Namen da, immer an derselben Stelle. Was gerade
/// nicht geht, ist blass.
pub fn tools(ui: &mut Ui, s: &mut State, area: Rect) {
    let t = ui.theme;
    let r = bar(area);
    let row = (r.h - 12.0) / LIST.len() as f32;
    ui.panel(r, 14.0, t.surface, t.border);
    for (i, (icon, name, what)) in LIST.into_iter().enumerate() {
        let c = rect(r.x + 6.0, r.y + 6.0 + i as f32 * row, r.w - 12.0, row);
        let hint = match what {
            Do::Open => None,
            Do::Arrange | Do::Use(Tool::Measure | Tool::Paint(_) | Tool::Text) => {
                s.parts.is_empty().then_some("Erst ein Teil hinzufügen")
            }
            Do::Use(Tool::Join) if s.parts.len() < 2 => Some("Dafür braucht es zwei Teile"),
            _ if s.selected.is_some() => None,
            _ => Some("Erst ein Teil anklicken"),
        };
        let ready = hint.is_none();
        let on = ready && what == Do::Use(s.tool);
        if on || (ready && ui.hovers(c)) {
            ui.fill(c, 10.0, if on { t.selected } else { t.raised });
        }
        let pale = |mut c: Color| {
            c[3] *= if ready { 1.0 } else { 0.4 };
            c
        };
        let ink = pale(if on { t.accent } else { t.dim });
        ui.icon(icon, c.x + 10.0, c.y + row / 2.0 - 10.0, 20.0, ink);
        let weight = if on { Bold } else { Regular };
        ui.text(
            c.x + 40.0,
            c.y + row / 2.0,
            14.0,
            weight,
            pale(t.text),
            name,
        );
        if ui.pressed(c) {
            match hint {
                Some(h) => s.message = Some(h.into()),
                None => run(s, what),
            }
        }
    }
    ui.block(r);
    let (x, y) = panel_at(s.tool, area);
    match (s.tool, s.selected) {
        (Tool::Measure, _) if !s.parts.is_empty() => measure_panel(ui, s, x, y),
        (Tool::Paint(Coat::Color), _) if !s.parts.is_empty() => {
            view_paint::color_panel(ui, s, x, y);
        }
        (Tool::Paint(coat), _) if !s.parts.is_empty() => {
            view_paint::paint_panel(ui, s, coat, x, y);
        }
        (Tool::Text, _) if !s.parts.is_empty() => view_compose::text_panel(ui, s, x, y),
        (Tool::Join, _) => view_compose::join_panel(ui, s, x, y),
        (_, Some(p)) => tool_panel(ui, s, p, x, y),
        _ => {}
    }
}

fn run(s: &mut State, what: Do) {
    match (what, s.selected) {
        (Do::Open, _) => s.ask = Some(Ask::Open),
        (Do::Arrange, _) => s.arrange(),
        (Do::Use(tool), _) => {
            s.tool = tool;
            s.cut_at = None;
            s.measured.clear();
            s.lettering.on = None;
        }
        (Do::Flat, Some(p)) => s.edit(p, |p| p.lay_for_print()),
        (Do::Copy, Some(p)) => s.copy(p),
        (Do::Remove, Some(p)) => s.remove(p),
        _ => {}
    }
}

fn show(v: f32) -> String {
    // Plus 0 macht aus −0 eine 0
    let v = (v * 10.0).round() / 10.0 + 0.0;
    format!("{v:.1}").trim_end_matches(".0").replace('.', ",")
}

fn read(t: String) -> Option<f32> {
    let v = t.trim().replace(',', ".").parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

/// Zahlenfeld eines Werkzeugs.
pub fn number(ui: &mut Ui, name: &str, r: Rect, value: f32, unit: &str) -> Option<f32> {
    ui.field(ui_id(name), r, &show(value), unit, false, None)
        .and_then(read)
}

fn tool_panel(ui: &mut Ui, s: &mut State, p: usize, x: f32, y: f32) {
    let t = ui.theme;
    let h = height(s.tool);
    let open = |ui: &mut Ui, w: f32| {
        let r = rect(x, y, w, h);
        ui.panel(r, 12.0, t.surface, t.border);
        r
    };
    let r = match s.tool {
        Tool::Move => {
            let r = open(ui, PANEL + 24.0);
            for (i, name) in ["X", "Y"].into_iter().enumerate() {
                let fx = r.x + 12.0 + i as f32 * 114.0;
                ui.text(fx, r.y + 24.0, 14.0, Bold, t.dim, name);
                let id = ["mx", "my"][i];
                let f = rect(fx + 18.0, r.y + 7.0, 88.0, 34.0);
                if let Some(v) = number(ui, id, f, s.parts[p].at[i], "mm") {
                    s.edit_typed(id, p, |p| p.at[i] = v.clamp(-1000.0, 1000.0));
                }
            }
            let fx = r.x + 240.0;
            ui.text(fx, r.y + 24.0, 14.0, Bold, t.dim, "Höhe");
            let f = rect(fx + 42.0, r.y + 7.0, 88.0, 34.0);
            if let Some(v) = number(ui, "mz", f, s.parts[p].lift, "mm") {
                s.edit_typed("mz", p, |p| p.lift = v.clamp(0.0, 1000.0));
            }
            r
        }
        Tool::Turn => {
            let r = open(ui, 278.0);
            let f = rect(r.x + 7.0, r.y + 7.0, 84.0, 34.0);
            if let Some(v) = number(ui, "angle", f, s.turn_by, "°") {
                s.turn_by = v.clamp(-360.0, 360.0);
            }
            for (i, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                let b = rect(r.x + 99.0 + i as f32 * 58.0, r.y + 6.0, 54.0, 36.0);
                if ui.button(b, None, name, false, true) {
                    let by = s.turn_by;
                    s.edit(p, |p| p.turn(i, by));
                }
            }
            r
        }
        Tool::Size => {
            let size = s.parts[p].size().map(show);
            let r = open(ui, PANEL);
            let f = rect(r.x + 7.0, r.y + 7.0, 96.0, 34.0);
            let v = number(ui, "scale", f, s.parts[p].scale * 100.0, "%");
            if let Some(v) = v.filter(|v| *v >= 1.0) {
                s.edit_typed("scale", p, |p| p.set_scale(v / 100.0));
            }
            let text = format!("{} × {} × {} mm", size[0], size[1], size[2]);
            let (tx, ty) = (r.x + 116.0, r.y + 24.0);
            ui.text_in(tx, ty, r.w - 124.0, 14.0, Regular, t.dim, &text);
            r
        }
        Tool::Mirror => {
            let r = open(ui, PANEL);
            for (i, [a, b]) in CUT_SIDES.into_iter().enumerate() {
                let name = format!("{a}/{}", b.to_lowercase());
                let b = rect(r.x + 6.0 + i as f32 * 114.0, r.y + 6.0, 112.0, 36.0);
                if ui.button(b, None, &name, false, true) {
                    s.edit(p, |p| p.mirror(i));
                }
            }
            r
        }
        Tool::Cut => {
            let r = open(ui, PANEL);
            cut_panel(ui, s, p, r);
            r
        }
        Tool::Measure | Tool::Paint(_) | Tool::Join | Tool::Text => return,
    };
    ui.block(r);
}

fn cut_panel(ui: &mut Ui, s: &mut State, p: usize, r: Rect) {
    let axes = rect(r.x + 7.0, r.y + 6.0, 222.0, 38.0);
    // Die übliche Richtung zuerst
    let order = [2, 0, 1];
    let chosen = order.iter().position(|a| *a == s.cut_axis);
    if let Some(i) = ui.segments(axes, &["Höhe", "Breite", "Tiefe"], chosen) {
        s.cut_axis = order[i];
        s.cut_at = None;
    }
    let f = rect(r.right() - 117.0, r.y + 8.0, 110.0, 34.0);
    if let Some(v) = number(ui, "cut", f, s.cut_place(p), "mm") {
        s.cut_at = Some(v);
    }
    let [low, high] = CUT_SIDES[s.cut_axis];
    let keep = [Keep::Both, Keep::Low, Keep::High];
    let chosen = keep.iter().position(|k| *k == s.cut_keep);
    let which = rect(r.x + 7.0, r.y + 50.0, 222.0, 38.0);
    if let Some(i) = ui.segments(which, &["Beide", low, high], chosen) {
        s.cut_keep = keep[i];
    }
    let b = rect(r.right() - 117.0, r.y + 51.0, 110.0, 36.0);
    if ui.button(b, None, "Schneiden", true, true) {
        s.cut(p);
    }
    let t = ui.theme;
    let row = rect(r.x + 7.0, r.y + 94.0, r.w - 14.0, 38.0);
    let holds = [Hold::None, Hold::Pins, Hold::Tail];
    let both = s.cut_keep == Keep::Both;
    let chosen = holds.iter().position(|h| *h == s.bond.hold && both);
    if let Some(i) = ui.segments(row, &["Glatt", "Stifte", "Schwalbenschwanz"], chosen)
        && both
    {
        s.bond.hold = holds[i];
        s.follow_bond(false);
    }
    let text = match (both, s.bond.found()) {
        (false, _) => "Verbinden geht nur, wenn beide bleiben".into(),
        (_, Some(Found::Pins(pins))) => pins_text(pins),
        (_, Some(Found::Tail(None))) => "Hier ist kein Platz dafür".into(),
        (_, Some(Found::Tail(Some(t)))) => {
            format!("{} mm breit, {} mm hoch", show(t.width), show(t.high))
        }
        (_, None) if s.bond.hold == Hold::None => "Zum Kleben ohne Hilfe".into(),
        (_, None) => String::new(),
    };
    ui.text(r.x + 14.0, r.y + 148.0, 13.0, Regular, t.dim, &text);
}

/// Wie viele Stifte der Schnitt bekommt und wie dick sie sind.
fn pins_text(pins: &[Pin]) -> String {
    let Some(first) = pins.first() else {
        return "Hier ist kein Platz dafür".into();
    };
    let sizes = pins.iter().map(|p| p.size);
    let (low, high) = sizes.fold((first.size, first.size), |(a, b), s| (a.min(s), b.max(s)));
    let thick = if low == high {
        show(low)
    } else {
        format!("{} bis {}", show(low), show(high))
    };
    let name = if pins.len() == 1 { "Stift" } else { "Stifte" };
    format!("{} {name}, {thick} mm dick", pins.len())
}

fn measure_panel(ui: &mut Ui, s: &State, x: f32, y: f32) {
    let t = ui.theme;
    let r = rect(x, y, PANEL, height(s.tool));
    ui.panel(r, 12.0, t.surface, t.border);
    let text = match s.measured[..] {
        [a, b] => {
            let d: [f32; 3] = std::array::from_fn(|i| (b[i] - a[i]).abs());
            let far = d[0].hypot(d[1]).hypot(d[2]);
            ui.text(r.x + 14.0, r.y + 24.0, 15.0, Bold, t.text, &length(far));
            format!("X {}   Y {}   Z {}", show(d[0]), show(d[1]), show(d[2]))
        }
        [_] => "Zweiten Punkt anklicken".into(),
        _ => "Ersten Punkt anklicken".into(),
    };
    let tx = if s.measured.len() == 2 { 124.0 } else { 14.0 };
    ui.text_in(
        r.x + tx,
        r.y + 24.0,
        r.w - tx - 10.0,
        14.0,
        Regular,
        t.dim,
        &text,
    );
    ui.block(r);
}

/// Auf Hundertstel, wie an einem Messschieber.
fn length(v: f32) -> String {
    format!("{v:.2} mm").replace('.', ",")
}

/// Zeichnet Löcher oder Leiste über das Teil, denn sie liegen darin.
pub fn bond(ui: &mut Ui, s: &State, area: Rect) {
    let t = ui.theme;
    ui.push_clip(area);
    for [a, b] in s.bond_lines() {
        if let (Some(a), Some(b)) = (on_screen(s, area, a), on_screen(s, area, b)) {
            ui.line(a, b, 2.0, t.warning);
        }
    }
    ui.pop_clip();
}

/// Zeichnet die Messpunkte und die Strecke über die Teile, auch wenn sie dahinter liegen.
pub fn measured(ui: &mut Ui, s: &State, area: Rect) {
    let t = ui.theme;
    ui.push_clip(area);
    let spots: Vec<_> = s
        .measured
        .iter()
        .filter_map(|p| on_screen(s, area, *p))
        .collect();
    if let [a, b] = spots[..] {
        ui.line(a, b, 5.0, t.surface);
        ui.line(a, b, 2.5, t.warning);
    }
    for [x, y] in &spots {
        ui.fill(rect(x - 6.0, y - 6.0, 12.0, 12.0), 6.0, t.surface);
        ui.fill(rect(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, t.warning);
    }
    if let ([a, b], [p, q]) = (&spots[..], &s.measured[..]) {
        let d: f32 = (0..3).map(|i| (p[i] - q[i]).powi(2)).sum();
        let text = length(d.sqrt());
        let w = ui.width(&text, 14.0, Bold) + 20.0;
        let (x, y) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
        let r = rect(x - w / 2.0, y - 14.0, w, 28.0);
        ui.panel(r, 9.0, t.surface, t.border);
        ui.centered(r, 14.0, Bold, t.text, &text);
    }
    ui.pop_clip();
}
