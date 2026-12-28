//! Das Druckprofil wählen, eigene sichern und entfernen.

use crate::icons::Icon;
use crate::state::{State, compatible};
use crate::ui::{Key, Rect, Ui, rect};
use crate::widgets::{choices, ui_id};

/// Breite des Knopfs neben der Auswahl.
const SIDE: f32 = 104.0;

/// Auswahl aller Druckprofile, die eigenen zuerst. Daneben sichern oder entfernen.
pub fn row(ui: &mut Ui, s: &mut State, r: Rect) {
    if s.shelf.naming.is_some() {
        return naming(ui, s, r);
    }
    let own = s.own_profiles();
    let list = compatible(s.printer);
    let mut names: Vec<String> = Vec::new();
    names.extend(own.iter().map(|i| s.shelf.profiles[*i].name.clone()));
    names.extend(list.iter().map(|p| p.title()));
    let chosen = s.own_profile();
    let now = match chosen {
        Some(i) => own.iter().position(|o| *o == i),
        None => list
            .iter()
            .position(|p| p.id == s.process.id)
            .map(|i| i + own.len()),
    };
    let title = now.map(|i| names[i].clone()).unwrap_or_default();
    let changes = s.changes();
    let note = match changes {
        0 if chosen.is_some() => format!("Eigenes, nach {}", s.process.title()),
        0 => "Unverändert".to_owned(),
        1 => "1 Wert geändert".to_owned(),
        n => format!("{n} Werte geändert"),
    };
    let side = match (changes, chosen) {
        (0, None) => 0.0,
        (0, Some(_)) => r.h + 8.0,
        _ => SIDE + 8.0,
    };
    let field = rect(r.x, r.y, r.w - side, r.h);
    let all = choices(names.iter().map(String::as_str));
    if let Some(i) = ui.pick(ui_id("process"), field, &title, &note, None, &all, now) {
        match i.checked_sub(own.len()) {
            Some(i) => s.pick_process(list[i]),
            None => s.use_profile(own[i]),
        }
        return;
    }
    let b = rect(field.right() + 8.0, r.y, side - 8.0, r.h);
    if changes > 0 {
        if ui.button(b, None, "Sichern", false, true) {
            s.start_naming();
            ui.start_edit(ui_id("profile name"));
        }
    } else if let Some(i) = chosen
        && ui.icon_button(b, Icon::Trash, ui.theme.dim)
    {
        s.remove_profile(i);
    }
}

/// Name für die jetzigen Werte, an der Stelle der Auswahl.
fn naming(ui: &mut Ui, s: &mut State, r: Rect) {
    let now = s.shelf.naming.clone().unwrap_or_default();
    let close = rect(r.right() - 36.0, r.y + 6.0, 36.0, 36.0);
    let b = rect(close.x - 4.0 - SIDE, r.y, SIDE, r.h);
    let field = rect(r.x, r.y, b.x - r.x - 8.0, r.h);
    let editing = ui.edit.is_some();
    let enter = editing && ui.input.keys.contains(&Key::Enter);
    let escape = editing && ui.input.keys.contains(&Key::Escape);
    let hint = Some((None, "Name des Profils"));
    if let Some(text) = ui.field(ui_id("profile name"), field, &now, "", false, hint) {
        s.shelf.naming = Some(text);
    }
    let name = s.shelf.naming.clone().unwrap_or_default();
    let known = s.shelf.profile(name.trim()).is_some();
    let ready = !name.trim().is_empty();
    let text = if known { "Ersetzen" } else { "Sichern" };
    if (ui.button(b, None, text, true, ready) || enter) && ready {
        s.save_profile();
        ui.edit = None;
    } else if ui.icon_button(close, Icon::Close, ui.theme.dim) || escape {
        s.shelf.naming = None;
        ui.edit = None;
    }
}

/// Die eigenen Profile für die einfache Ansicht.
pub fn own_pick(ui: &mut Ui, s: &mut State, r: Rect) {
    let own = s.own_profiles();
    let names: Vec<String> = std::iter::once("Kein eigenes Profil".to_owned())
        .chain(own.iter().map(|i| s.shelf.profiles[*i].name.clone()))
        .collect();
    let now = s
        .own_profile()
        .and_then(|i| own.iter().position(|o| *o == i))
        .map_or(0, |i| i + 1);
    let note = match (now, s.changes()) {
        (0, _) => format!("{} zur Auswahl", own.len()),
        (_, 0) => "Eigenes Profil".to_owned(),
        _ => "Eigenes Profil, geändert".to_owned(),
    };
    let all = choices(names.iter().map(String::as_str));
    if let Some(i) = ui.pick(ui_id("own"), r, &names[now], &note, None, &all, Some(now)) {
        match i.checked_sub(1) {
            Some(i) => s.use_profile(own[i]),
            None => s.pick_process(s.process),
        }
    }
}
