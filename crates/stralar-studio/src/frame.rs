//! Der eigene Fensterrahmen: Knöpfe oben rechts, Greifen an der Kopfzeile, Ziehen an den Rändern.
//!
//! Maße und Zeichen wie in den Programmen von NIWOE (dort `WindowBar`), damit kein Fenster anders ist.
//! Unter Windows und auf dem Mac bleibt der Rahmen des Systems.

use crate::icons::{Icon, strokes};
use crate::ui::{Rect, Ui, rect};
use std::time::{Duration, Instant};

/// Höhe der Kopfzeile.
pub const HEIGHT: f32 = 52.0;
const BUTTON: f32 = 32.0;
const ICON: f32 = 18.0;
const LINE: f32 = 1.5;
const RADIUS: f32 = 8.0;
/// Hinter dem letzten Knopf.
const END: f32 = 12.0;
/// So nah am Rand zieht die Maus an der Größe.
const EDGE: f32 = 4.0;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Deckkraft unter der Maus und zusätzlich beim Drücken.
const HOVER: f32 = 14.0 / 255.0;
const PRESSED: f32 = 20.0 / 255.0;

/// Was das Fenster tun soll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Move,
    /// An diesem Rand oder dieser Ecke ziehen: waagrecht und senkrecht je -1, 0 oder 1.
    Pull([i8; 2]),
    Minimize,
    /// Den Bildschirm füllen oder zurück.
    Fill,
    Close,
}

#[derive(Debug)]
pub struct Frame {
    /// Das Programm zeichnet den Rahmen selbst.
    pub own: bool,
    /// Der Desktop kann Fenster ablegen.
    pub minimizes: bool,
    pub filled: bool,
    /// Eckige Knöpfe, wie der Desktop.
    pub square: bool,
    pub wish: Option<Wish>,
    /// Der Rand unter der Maus.
    pub edge: Option<[i8; 2]>,
    /// Der gedrückte Knopf. Er wirkt beim Loslassen, wer vorher wegzieht, lässt es bleiben.
    held: Option<Wish>,
    last: Option<Instant>,
}

impl Frame {
    pub fn new() -> Self {
        Self {
            own: cfg!(target_os = "linux"),
            minimizes: true,
            filled: false,
            square: false,
            wish: None,
            edge: None,
            held: None,
            last: None,
        }
    }

    fn buttons(&self) -> impl Iterator<Item = (Icon, Wish)> + use<> {
        let fill = if self.filled { Icon::Copy } else { Icon::Fill };
        let minimize = self.minimizes.then_some((Icon::Minus, Wish::Minimize));
        let rest = [(fill, Wish::Fill), (Icon::Close, Wish::Close)];
        let all = minimize.into_iter().chain(rest);
        all.filter({
            let own = self.own;
            move |_| own
        })
    }

    /// Wo die Knöpfe beginnen, sonst das Ende des Fensters.
    pub fn start(&self, width: f32) -> f32 {
        width - END - self.buttons().count() as f32 * BUTTON
    }

    /// Vor allem anderen: Der Rand geht vor dem, was darunter liegt.
    pub fn edges(&mut self, ui: &mut Ui) {
        let side = |at: f32, end: f32| match at {
            _ if at < EDGE => -1,
            _ if at >= end - EDGE => 1,
            _ => 0,
        };
        let [x, y] = ui.input.mouse;
        let [w, h] = ui.size;
        let inside = rect(0.0, 0.0, w, h).has([x, y]);
        let free = self.own && !self.filled && inside && ui.active.is_none();
        self.edge = Some([side(x, w), side(y, h)]).filter(|e| free && *e != [0, 0]);
        if let Some(edge) = self.edge
            && ui.input.pressed
        {
            ui.used = true;
            self.wish = Some(Wish::Pull(edge));
        }
    }

    /// Nach allem anderen in der Kopfzeile: Was dort frei ist, bewegt das Fenster.
    pub fn bar(&mut self, ui: &mut Ui) {
        if !self.own {
            return;
        }
        let w = ui.size[0];
        let mut x = self.start(w);
        for (icon, wish) in self.buttons() {
            let r = rect(x, (HEIGHT - BUTTON) / 2.0, BUTTON, BUTTON);
            if ui.pressed(r) {
                self.held = Some(wish);
            }
            let held = self.held == Some(wish);
            self.button(ui, r, icon, held);
            if held && ui.input.released && ui.hovers(r) {
                self.wish = Some(wish);
            }
            x += BUTTON;
        }
        if ui.input.released {
            self.held = None;
        }
        if ui.pressed(rect(0.0, 0.0, w, HEIGHT)) {
            ui.edit = None;
            let twice = self.last.is_some_and(|t| t.elapsed() < DOUBLE_CLICK);
            self.last = (!twice).then(Instant::now);
            self.wish = Some(if twice { Wish::Fill } else { Wish::Move });
        }
    }

    fn button(&self, ui: &mut Ui, r: Rect, icon: Icon, held: bool) {
        let ink = ui.theme.text;
        if ui.hovers(r) {
            let alpha = HOVER + if held { PRESSED } else { 0.0 };
            let radius = if self.square { 0.0 } else { RADIUS };
            ui.fill(r, radius, [ink[0], ink[1], ink[2], alpha]);
        }
        let k = ICON / 24.0;
        let (x, y) = (r.x + (r.w - ICON) / 2.0, r.y + (r.h - ICON) / 2.0);
        for [ax, ay, bx, by] in strokes(icon) {
            let (a, b) = ([x + ax * k, y + ay * k], [x + bx * k, y + by * k]);
            ui.line(a, b, LINE * k, ink);
        }
    }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;
