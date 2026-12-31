//! Seite „Drucker“: was er gerade tut, was eingelegt ist und ob der Druck zu ihm passt.

use crate::device::Device;
use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::state::State;
use crate::theme::Color;
use crate::ui::{Rect, Ui, rect};
use crate::view_control::controls;
use crate::view_preview::duration;
use crate::view_print;
use crate::view_side::{self, PAD, color, label, with_nozzle};
use crate::widgets::ui_id;
use stralar_data::FilamentLibrary;
use stralar_printer::{Activity, Misfit, Phase, Picture, Sight, Status, Tray, misfits};

pub fn page(ui: &mut Ui, s: &mut State, body: Rect, connect: &dyn Fn(&mut Device)) {
    let t = ui.theme;
    ui.fill(body, 0.0, t.background);
    let (area, side) = view_side::split(body);
    let view = s.device.view.clone();
    match &view.status {
        Some(status) if view.phase == Phase::Online => {
            let model = view.identity.as_ref().and_then(|i| i.model);
            let sight = s
                .device
                .sight
                .map(|e| (e, ratio(s.device.picture.as_deref())));
            overview(
                ui,
                area,
                model.unwrap_or("Unbekanntes Modell"),
                status,
                sight,
                &mut s.device,
            );
        }
        _ => nothing(ui, area, &view.phase),
    }
    let r = view_side::frame(ui, side);
    let r = view_side::setup(ui, s, r);
    if view.phase == Phase::Online && view.status.is_some() {
        let more = view_print::height(s);
        let up = ui.scroll(ui_id("print"), r, 56.0 + FIT + more);
        ui.push_clip(r);
        let at = |y: f32| rect(r.x + PAD, y, r.w - 2.0 * PAD, 0.0);
        let y = linked(ui, &mut s.device, at(r.y - up));
        let y = fit(ui, s, at(y));
        view_print::section(ui, s, at(y));
        ui.pop_clip();
        return view_print::button(ui, s, side);
    }
    access(ui, &mut s.device, r);
    let b = view_side::main_button(side);
    if s.device.is_linked() {
        if ui.button(b, None, "Abbrechen", false, true) {
            s.device.disconnect();
        }
    } else if ui.button(b, None, "Verbinden", true, s.device.is_ready()) {
        connect(&mut s.device);
    }
}

/// Höchster Platz für den Vergleich mit dem Drucker.
const FIT: f32 = 168.0;

/// Kurz, zu wem die Verbindung steht. Gibt das untere Ende zurück.
fn linked(ui: &mut Ui, d: &mut Device, r: Rect) -> f32 {
    let t = ui.theme;
    ui.icon(Icon::Check, r.x, r.y + 14.0, 18.0, t.success);
    let x = r.x + 28.0;
    ui.text(x, r.y + 23.0, 15.0, Bold, t.text, "Verbunden");
    let b = rect(r.right() - 92.0, r.y + 6.0, 92.0, 34.0);
    if ui.button(b, None, "Trennen", false, true) {
        d.disconnect();
    }
    r.y + 52.0
}

/// Statt der Übersicht, solange kein Drucker antwortet.
fn nothing(ui: &mut Ui, area: Rect, phase: &Phase) {
    let t = ui.theme;
    let (title, text, ink) = match phase {
        Phase::Offline => ("Kein Drucker verbunden", "", t.text),
        Phase::Connecting | Phase::Online => ("Verbindet …", "", t.text),
        Phase::Waiting => ("Nicht erreichbar", "Neuer Versuch läuft", t.warning),
        Phase::Refused(why) => ("Nicht verbunden", *why, t.error),
    };
    let w = (ui.width(text, 14.0, Regular) + 60.0).clamp(340.0, area.w - 32.0);
    let r = rect(
        area.x + (area.w - w) / 2.0,
        area.y + area.h / 2.0 - 60.0,
        w,
        if text.is_empty() { 116.0 } else { 140.0 },
    );
    ui.panel(r, 18.0, t.surface, t.border);
    ui.icon(Icon::Printer, r.x + w / 2.0 - 15.0, r.y + 22.0, 30.0, ink);
    let line = |y: f32| rect(r.x, r.y + y, r.w, 24.0);
    ui.centered(line(66.0), 17.0, Bold, t.text, title);
    ui.centered(line(94.0), 14.0, Regular, t.dim, text);
}

/// Breite zu Höhe des Kamerabilds. Bevor eines da ist, gilt das der X1.
fn ratio(p: Option<&Picture>) -> f32 {
    p.map_or(1760.0 / 1080.0, |p| p.width as f32 / p.height as f32)
}

/// Höhe der Zeile mit dem Licht.
const LAMP: f32 = 56.0;

fn overview(
    ui: &mut Ui,
    area: Rect,
    model: &str,
    p: &Status,
    camera: Option<(Sight, f32)>,
    d: &mut Device,
) {
    let t = ui.theme;
    let most = area.w - 48.0;
    // Mit Kamera ist alles so breit wie das Bild, und darunter bleibt Platz für den Rest
    let high = camera.map(|(_, k)| (most / k).min(area.h * 0.58));
    let w = camera
        .zip(high)
        .map_or(most, |((_, k), h)| (h * k).max(560.0).min(most));
    let x = area.x + (area.w - w) / 2.0;
    let over = high.map_or(0.0, |h| h + 14.0);
    let rows = p.trays.len().div_ceil(2).max(1) as f32;
    let klipper = d.klipper.is_some();
    let below = if klipper { 90.0 } else { 74.0 * rows };
    let light = d.light();
    let lamp = light.map_or(0.0, |_| LAMP + 14.0);
    let up = ui.scroll(ui_id("device"), area, over + 416.0 + lamp + below);
    ui.push_clip(area);
    let mut y = area.y + 20.0 - up;
    if let (Some((sight, _)), Some(h)) = (camera, high) {
        eye(ui, rect(x, y, w, h), sight);
        y += over;
    }
    let busy = matches!(
        p.activity,
        Activity::Preparing | Activity::Printing | Activity::Paused
    );
    let job = p.job.as_ref().filter(|_| busy);
    let now = rect(x, y, w, if job.is_some() { 198.0 } else { 92.0 });
    ui.panel(now, 16.0, t.surface, t.border);
    ui.text_in(x + 20.0, y + 30.0, w - 200.0, 20.0, Bold, t.text, model);
    let (text, ink) = activity(p, &t);
    let tw = ui.width(text, 14.0, Bold);
    ui.text(x + w - 20.0 - tw, y + 30.0, 14.0, Bold, ink, text);
    match job {
        Some(job) => {
            let left = p
                .minutes_left
                .map(|m| format!("noch {}", duration(f64::from(m) * 60.0)));
            let left = left.unwrap_or_default();
            let lw = ui.width(&left, 14.0, Regular);
            ui.text_in(x + 20.0, y + 64.0, w - 60.0 - lw, 14.0, Medium, t.text, job);
            ui.text(x + w - 20.0 - lw, y + 64.0, 14.0, Regular, t.dim, &left);
            let done = p.percent.unwrap_or(0);
            let bar = rect(x + 20.0, y + 86.0, w - 40.0, 8.0);
            ui.fill(bar, 4.0, t.raised);
            let part = rect(
                bar.x,
                bar.y,
                (bar.w * f32::from(done) / 100.0).max(8.0),
                8.0,
            );
            ui.fill(part, 4.0, t.accent);
            let mut facts = format!("{done} %");
            if let Some((now, all)) = p.layer {
                facts += &format!(", Schicht {now} von {all}");
            }
            ui.text(x + 20.0, y + 112.0, 13.0, Regular, t.dim, &facts);
            controls(ui, d, p, rect(x + 20.0, y + 142.0, w - 40.0, 0.0));
        }
        None => {
            let text = p.notice.as_deref().unwrap_or("Kein Druck läuft");
            ui.text_in(x + 20.0, y + 64.0, w - 40.0, 14.0, Regular, t.dim, text);
        }
    }
    warmth(ui, rect(x, now.bottom() + 14.0, w, 88.0), p);
    let mut y = now.bottom() + 116.0;
    if let Some(on) = light {
        let r = rect(x, y, w, LAMP);
        ui.panel(r, 16.0, t.surface, t.border);
        ui.text(x + 20.0, y + LAMP / 2.0, 15.0, Medium, t.text, "Licht");
        if ui.switch(rect(x + 20.0, y, w - 40.0, LAMP), on) {
            d.switch_light(!on);
        }
        y += lamp;
    }
    y += 18.0;
    if klipper {
        mainsail(ui, d, rect(x, y - 18.0, w, 76.0));
        return ui.pop_clip();
    }
    ui.text(x, y, 15.0, Bold, t.text, "Eingelegt");
    if p.trays.is_empty() {
        ui.text(x, y + 32.0, 14.0, Regular, t.dim, "Kein Filament erkannt");
    }
    let half = (w - 14.0) / 2.0;
    for (i, tray) in p.trays.iter().enumerate() {
        let c = rect(
            x + (i % 2) as f32 * (half + 14.0),
            y + 20.0 + (i / 2) as f32 * 74.0,
            half,
            62.0,
        );
        spool(ui, c, tray);
    }
    ui.pop_clip();
}

/// Der Weg zur ganzen Anzeige des Druckers: Bewegen, Vorheizen, Dateien, Makros.
fn mainsail(ui: &mut Ui, d: &Device, r: Rect) {
    let t = ui.theme;
    ui.panel(r, 16.0, t.surface, t.border);
    let b = rect(r.right() - 188.0, r.y + 18.0, 168.0, 40.0);
    let (x, w) = (r.x + 20.0, b.x - r.x - 36.0);
    ui.text_in(x, r.y + 28.0, w, 15.0, Bold, t.text, "Mainsail");
    let text = "Bewegen, vorheizen, Dateien und Makros";
    ui.text_in(x, r.y + 50.0, w, 13.0, Regular, t.dim, text);
    if let Some(url) = d.website()
        && ui.button(b, None, "Im Browser öffnen", false, true)
    {
        crate::system::browse(&url);
    }
}

/// Das Kamerabild oder, warum keines da ist.
fn eye(ui: &mut Ui, r: Rect, sight: Sight) {
    let t = ui.theme;
    if sight == Sight::Live {
        ui.video(r, 16.0);
        return ui.outline(r, 16.0, t.border);
    }
    ui.panel(r, 16.0, t.surface, t.border);
    let text = match sight {
        Sight::Off => "Kein Kamerabild. Am Drucker die Live-Ansicht im Netzwerk einschalten.",
        _ => "Kamera verbindet …",
    };
    ui.centered(r, 14.0, Regular, t.dim, text);
}

fn activity(p: &Status, t: &crate::theme::Theme) -> (&'static str, Color) {
    if p.trouble {
        return ("Meldet einen Fehler", t.error);
    }
    match p.activity {
        Activity::Unknown => ("Zustand unbekannt", t.dim),
        Activity::Idle => ("Bereit", t.success),
        Activity::Preparing => ("Bereitet vor", t.accent),
        Activity::Printing => ("Druckt", t.accent),
        Activity::Paused => ("Angehalten", t.warning),
        Activity::Finished => ("Fertig", t.success),
        Activity::Failed => ("Abgebrochen", t.warning),
    }
}

/// Temperaturen, soweit der Drucker sie misst.
fn warmth(ui: &mut Ui, r: Rect, p: &Status) {
    let t = ui.theme;
    let list = [
        ("Düse", p.nozzle),
        ("Bett", p.bed),
        ("Kammer", p.chamber.map(|c| (c, 0.0))),
    ];
    let known: Vec<_> = list
        .into_iter()
        .filter_map(|(n, v)| Some((n, v?)))
        .collect();
    let w = (r.w - 14.0 * (known.len().max(1) - 1) as f32) / known.len().max(1) as f32;
    for (i, (name, (now, want))) in known.into_iter().enumerate() {
        let c = rect(r.x + i as f32 * (w + 14.0), r.y, w, r.h);
        ui.panel(c, 16.0, t.surface, t.border);
        ui.text(c.x + 20.0, c.y + 26.0, 13.0, Regular, t.dim, name);
        let value = format!("{now:.0} °C");
        ui.text(c.x + 20.0, c.y + 56.0, 22.0, Bold, t.text, &value);
        if want > 0.0 {
            let x = c.x + 28.0 + ui.width(&value, 22.0, Bold);
            let goal = format!("Ziel {want:.0}");
            ui.text(x, c.y + 58.0, 13.0, Regular, t.dim, &goal);
        }
    }
}

fn spool(ui: &mut Ui, c: Rect, tray: &Tray) {
    let t = ui.theme;
    let border = if tray.loaded { t.accent } else { t.border };
    ui.panel(c, 14.0, t.surface, border);
    let dot = tray.color.map_or(t.raised, color);
    ui.panel(
        rect(c.x + 16.0, c.y + 18.0, 26.0, 26.0),
        13.0,
        dot,
        t.border,
    );
    let left = tray.left.map(|n| format!("{n} %")).unwrap_or_default();
    let lw = ui.width(&left, 13.0, Regular);
    let name = match (&tray.name, tray.material.as_str()) {
        _ if tray.empty => "Leer",
        (Some(n), _) => n,
        (None, "") => "Unbekannt",
        (None, m) => FilamentLibrary::get()
            .reported(&tray.code, m)
            .map_or(m, |i| &FilamentLibrary::get().filaments[i].name),
    };
    let w = c.w - 84.0 - lw;
    ui.text_in(c.x + 56.0, c.y + 21.0, w, 14.0, Medium, t.text, name);
    let mut place = tray.place.clone();
    if tray.loaded {
        place += ", in der Düse";
    }
    ui.text_in(c.x + 56.0, c.y + 42.0, w, 13.0, Regular, t.dim, &place);
    ui.text(
        c.right() - 16.0 - lw,
        c.y + 31.0,
        13.0,
        Regular,
        t.dim,
        &left,
    );
}

/// Adresse und Zugangscode.
fn access(ui: &mut Ui, d: &mut Device, r: Rect) {
    let t = ui.theme;
    let (x, w, y) = (r.x + PAD, r.w - 2.0 * PAD, r.y + 8.0);
    ui.text(x, y + 14.0, 15.0, Bold, t.text, "Verbindung");
    let any = !d.address.is_empty() || !d.code.is_empty();
    if any && ui.icon_button(rect(x + w - 32.0, y - 2.0, 32.0, 32.0), Icon::Trash, t.dim) {
        d.forget();
        ui.edit = None;
    }
    label(ui, x, y + 38.0, "Adresse");
    let at = |y: f32| rect(x, y, w, 44.0);
    let hint = Some((None, "Wie 192.168.178.40"));
    let id = ui_id("device address");
    if let Some(text) = ui.field(id, at(y + 60.0), &d.address, "", false, hint) {
        d.set_address(text);
    }
    if d.klipper.is_some() {
        return;
    }
    label(ui, x, y + 116.0, "Zugangscode");
    let id = ui_id("device code");
    let edits = ui.edit.as_ref().is_some_and(|e| e.id == id);
    // Beim Tippen lesbar, danach verdeckt. Ein neuer ersetzt den alten ganz
    let hidden = "•".repeat(d.code.chars().count());
    let shown = if edits { d.code.clone() } else { hidden };
    let hint = Some((None, "Im Menü des Druckers"));
    let was = ui.edit.as_ref().map(|e| e.id);
    if let Some(text) = ui.field(id, at(y + 138.0), &shown, "", false, hint) {
        d.set_code(text);
    }
    if let Some(e) = ui.edit.as_mut().filter(|e| e.id == id && was != Some(id)) {
        e.text.clone_from(&d.code);
    }
}

/// Ob der Druck zum verbundenen Drucker passt, und wenn nicht, was zu tun ist. Gibt das
/// untere Ende zurück.
fn fit(ui: &mut Ui, s: &mut State, r: Rect) -> f32 {
    let t = ui.theme;
    let nozzle = s.printer.nozzle_diameter;
    let wrong = misfits(&s.device.view, &s.printer.model, nozzle);
    // Eben getrennt
    if wrong.contains(&Misfit::NotConnected) {
        return r.y;
    }
    ui.fill(rect(r.x - PAD, r.y, r.w + 2.0 * PAD, 1.0), 0.0, t.border);
    let (title, ink) = if wrong.is_empty() {
        ("Passt zum Drucker", t.text)
    } else {
        ("Passt nicht zum Drucker", t.error)
    };
    ui.text(r.x, r.y + 28.0, 15.0, Bold, ink, title);
    let model = wrong.iter().find_map(|m| match m {
        Misfit::Model(m) => {
            let klipper = s.device.klipper.is_some();
            let unknown = if klipper {
                "Bauraum oder Startmakro ist anders"
            } else {
                "Modell nicht erkannt"
            };
            Some(m.map_or(unknown.into(), |m| format!("Modell ist {m}")))
        }
        _ => None,
    });
    let size = wrong.iter().find_map(|m| match m {
        Misfit::Nozzle(list) if list.is_empty() => Some("Düse nicht erkannt".into()),
        Misfit::Nozzle(list) => {
            let all: Vec<String> = list.iter().map(|n| mm(*n)).collect();
            Some(format!("Düse ist {}", all.join(" und ")))
        }
        _ => None,
    });
    let mut y = r.y + 48.0;
    for (bad, good) in [
        (model, format!("Modell {}", s.printer.model)),
        (size, format!("Düse {}", mm(nozzle))),
    ] {
        let (icon, ink) = if bad.is_some() {
            (Icon::Warning, t.error)
        } else {
            (Icon::Check, t.success)
        };
        ui.icon(icon, r.x, y, 18.0, ink);
        let text = bad.unwrap_or(good);
        ui.text_in(r.x + 28.0, y + 9.0, r.w - 28.0, 14.0, Medium, t.text, &text);
        y += 28.0;
    }
    if wrong.is_empty() {
        return y + 8.0;
    }
    // Übernehmen geht nur, wenn es den Drucker mit genau dieser Düse gibt
    let view = &s.device.view;
    let model = view.identity.as_ref().and_then(|i| i.model);
    let size = view.status.as_ref().and_then(|p| p.nozzles.first());
    if let (Some(model), Some(size)) = (model, size)
        && let Some(p) = with_nozzle(model, *size)
        && misfits(view, &p.model, p.nozzle_diameter).is_empty()
        && ui.button(
            rect(r.x, y + 8.0, r.w, 44.0),
            None,
            "Vom Drucker übernehmen",
            false,
            true,
        )
    {
        s.set_printer(p);
    }
    y + 64.0
}

fn mm(n: f32) -> String {
    format!("{n} mm").replace('.', ",")
}
