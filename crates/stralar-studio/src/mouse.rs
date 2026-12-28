//! Maus und Tasten in der 3D-Ansicht.

use crate::app::App;
use crate::camera::{add, cross, dot, sub};
use crate::state::{Page, State, Tool, Way};
use crate::tower;
use crate::ui::{Key, Rect, rect};
use stralar_mesh::{Coat, Hit, Point, Spot};

/// Was die Maus in der 3D-Ansicht gerade tut.
#[derive(Clone, Copy)]
pub enum Drag {
    Part {
        index: usize,
        grab: [f32; 2],
        height: f32,
    },
    /// Verschiebt den Reinigungsturm.
    Tower {
        grab: [f32; 2],
        height: f32,
    },
    /// Zieht den Schnitt über das ausgewählte Teil.
    Cut,
    Paint(Coat),
    /// Schiebt den Text über die Teile.
    Text,
    Orbit {
        /// Bis hierher bewegt. Fast nichts war ein Klick.
        way: f32,
    },
    Pan,
}

/// So weit darf die Maus bei einem Klick rutschen.
const STILL: f32 = 4.0;
/// So nahe rastet ein Messpunkt an einer Ecke ein.
const SNAP: f32 = 12.0;

/// Wo ein Punkt des Raums im Fenster liegt.
pub fn on_screen(s: &State, area: Rect, p: Point) -> Option<[f32; 2]> {
    let [x, y] = s.camera.project(p, s.aspect)?;
    Some([
        area.x + (x + 1.0) / 2.0 * area.w,
        area.y + (1.0 - y) / 2.0 * area.h,
    ])
}

impl App {
    /// Ein Punkt des Fensters in der Ansicht, −1 bis 1.
    fn spot(&self, m: [f32; 2]) -> [f32; 2] {
        let a = self.area;
        [
            (m[0] - a.x) / a.w * 2.0 - 1.0,
            1.0 - (m[1] - a.y) / a.h * 2.0,
        ]
    }

    /// Das Teil unter der Maus, der getroffene Punkt und das Dreieck.
    fn under_mouse(&self) -> Option<(usize, Point, Hit)> {
        self.under(self.ui.input.mouse)
    }

    fn under(&self, mouse: [f32; 2]) -> Option<(usize, Point, Hit)> {
        if self.state.page != Page::Prepare {
            return None;
        }
        let [x, y] = self.spot(mouse);
        let (from, dir) = self.state.camera.ray(x, y, self.state.aspect);
        let parts = self.state.parts.iter().enumerate();
        parts
            .filter_map(|(i, p)| Some((i, p.hit(from, dir)?)))
            .min_by(|a, b| a.1.far.total_cmp(&b.1.far))
            .map(|(i, h)| (i, add(from, dir, h.far), h))
    }

    pub(crate) fn mouse(&mut self) {
        let m = self.ui.input.mouse;
        let moved = [m[0] - self.last[0], m[1] - self.last[1]];
        self.last = m;
        let inside = self.area.has(m) && self.ui.popup.is_none();
        if self.ui.input.pressed && inside && !self.ui.used {
            self.ui.used = true;
            self.ui.edit = None;
            self.state.history.settle();
            self.drag = Some(self.grab());
            // Der Weg bis zum Druck gehört nicht zum Ziehen
            return;
        } else if self.second && self.drag.is_none() && inside {
            self.drag = Some(Drag::Pan);
        } else if !self.ui.input.down && !self.second {
            let click = matches!(self.drag.take(), Some(Drag::Orbit { way }) if way < STILL);
            if click && self.state.tool == Tool::Measure {
                self.measure();
            }
        }
        if moved != [0.0; 2] {
            self.pull(moved);
        }
        if inside {
            self.state.camera.zoom(self.ui.wheel_rest());
        }
    }

    /// Ein Druck in die Ansicht: Was fasst er an?
    fn grab(&mut self) -> Drag {
        let free = if self.ui.input.shift {
            Drag::Pan
        } else {
            Drag::Orbit { way: 0.0 }
        };
        // Beim Messen wählt ein Klick Punkte, keine Teile
        if self.state.tool == Tool::Measure && self.state.page == Page::Prepare {
            return free;
        }
        if let Tool::Paint(coat) = self.state.tool
            && self.state.page == Page::Prepare
        {
            let Some((i, _, hit)) = self.under_mouse() else {
                return free;
            };
            self.stroke(coat, [0.0; 2]);
            if !self.state.parts[i].can_paint(coat, hit.index) {
                self.state.message = Some("Stützen gehen nur an Unterseiten".into());
            }
            return Drag::Paint(coat);
        }
        if self.state.tool == Tool::Text && self.state.page == Page::Prepare {
            return if self.put_text() { Drag::Text } else { free };
        }
        if let Some(drag) = self.grab_tower() {
            return drag;
        }
        let Some((index, at, _)) = self.under_mouse() else {
            if self.state.page == Page::Prepare {
                self.state.selected = None;
            }
            return free;
        };
        if self.state.tool == Tool::Join
            && self.state.parts.len() > 1
            && self.state.selected.is_some_and(|i| i != index)
        {
            self.state.partner = Some(index);
            return free;
        }
        let before = self.state.selected.replace(index);
        if self.state.tool == Tool::Cut {
            if before != Some(index) {
                self.state.cut_at = None;
                return free;
            }
            self.set_cut(index, at);
            return Drag::Cut;
        }
        let own = self.state.parts[index].at;
        Drag::Part {
            index,
            grab: [at[0] - own[0], at[1] - own[1]],
            height: at[2],
        }
    }

    /// Der Reinigungsturm, wenn er unter der Maus liegt und kein Teil davor.
    fn grab_tower(&mut self) -> Option<Drag> {
        let s = &mut self.state;
        let own = s
            .tower
            .shown
            .filter(|_| s.page == Page::Prepare && s.tool == Tool::Move)?;
        let [x, y] = self.spot(self.ui.input.mouse);
        let (from, dir) = self.state.camera.ray(x, y, self.state.aspect);
        let far = tower::hit(own, from, dir)?;
        if self.under_mouse().is_some_and(|(_, _, h)| h.far < far) {
            return None;
        }
        self.state.selected = None;
        let at = add(from, dir, far);
        let middle = [0, 1].map(|i| (own[0][i] + own[1][i]) / 2.0);
        Some(Drag::Tower {
            grab: [at[0] - middle[0], at[1] - middle[1]],
            height: at[2],
        })
    }

    fn pull(&mut self, moved: [f32; 2]) {
        match &mut self.drag {
            Some(Drag::Orbit { way }) => {
                *way += moved[0].hypot(moved[1]);
                self.state.camera.orbit(moved[0], moved[1]);
            }
            Some(Drag::Pan) => self.state.camera.pan(moved[0], moved[1], self.area.h),
            Some(Drag::Paint(coat)) => {
                let coat = *coat;
                self.stroke(coat, moved);
            }
            Some(Drag::Text) => {
                self.put_text();
            }
            Some(Drag::Cut) => {
                if let Some((i, at, _)) = self.under_mouse()
                    && self.state.selected == Some(i)
                {
                    self.set_cut(i, at);
                }
            }
            Some(Drag::Tower { grab, height }) => {
                let (grab, height) = (*grab, *height);
                let [x, y] = self.spot(self.ui.input.mouse);
                let s = &mut self.state;
                if let Some(p) = s.camera.on_plane(x, y, s.aspect, height) {
                    s.move_tower([p[0] - grab[0], p[1] - grab[1]]);
                }
            }
            Some(Drag::Part {
                index,
                grab,
                height,
            }) if self.state.tool == Tool::Move => {
                let (index, grab, height) = (*index, *grab, *height);
                let [x, y] = self.spot(self.ui.input.mouse);
                let s = &mut self.state;
                if let Some(p) = s.camera.on_plane(x, y, s.aspect, height) {
                    let bed = &s.printer.bed_size;
                    let at = [
                        (p[0] - grab[0]).clamp(0.0, bed.x),
                        (p[1] - grab[1]).clamp(0.0, bed.y),
                    ];
                    s.remember_once("pull", index);
                    s.parts[index].at = at;
                    s.moved();
                }
            }
            _ => {}
        }
    }

    /// Setzt den Text dorthin, wo die Maus ein Teil trifft.
    fn put_text(&mut self) -> bool {
        let Some((i, at, hit)) = self.under_mouse() else {
            return false;
        };
        let [a, b, c] = hit.face;
        let n = cross(sub(b, a), sub(c, a));
        let l = dot(n, n).sqrt();
        if l > 0.0 {
            let out = n.map(|v| v / l);
            self.state.lettering.on = Some((
                i,
                Spot {
                    at,
                    out,
                    angle: 0.0,
                },
            ));
        }
        true
    }

    /// Malt entlang des Wegs, den die Maus seit dem letzten Bild gemacht hat.
    fn stroke(&mut self, coat: Coat, moved: [f32; 2]) {
        let m = self.ui.input.mouse;
        let wide = self.brush_width(m).unwrap_or(f32::MAX);
        // Bei schnellen Zügen dazwischen auch, sonst bleiben Lücken
        let steps = (moved[0].hypot(moved[1]) / (wide / 4.0).max(2.0)).ceil();
        let steps = if self.state.brush_way != Way::Brush {
            1.0
        } else {
            steps.clamp(1.0, 12.0)
        };
        for k in (0..steps as u32).rev() {
            let t = k as f32 / steps;
            let at = [m[0] - moved[0] * t, m[1] - moved[1] * t];
            if let Some((i, p, hit)) = self.under(at) {
                let [x, y] = self.spot(at);
                let look = self.state.camera.ray(x, y, self.state.aspect).1;
                self.state.paint(coat, i, p, look, &hit);
            }
        }
    }

    /// Breite des Pinsels auf dem Bildschirm, wenn er dort auf einem Teil liegt.
    fn brush_width(&self, mouse: [f32; 2]) -> Option<f32> {
        let (_, p, _) = self.under(mouse)?;
        let side = add(p, self.state.camera.axes().1, self.state.brush_size);
        let [a, b] = [p, side].map(|p| on_screen(&self.state, self.area, p));
        Some(b?[0] - a?[0])
    }

    /// Zeigt den Pinsel unter der Maus.
    pub(crate) fn show_brush(&mut self) {
        let m = self.ui.input.mouse;
        let painting =
            matches!(self.state.tool, Tool::Paint(_)) && self.state.brush_way == Way::Brush;
        if !painting || !self.area.has(m) || self.ui.popup.is_some() {
            return;
        }
        if let Some(w) = self.brush_width(m) {
            let r = rect(m[0] - w / 2.0, m[1] - w / 2.0, w, w);
            let (dark, light) = (self.ui.theme.surface, self.ui.theme.text);
            self.ui.outline(r, w / 2.0, light);
            let r = rect(r.x - 1.0, r.y - 1.0, w + 2.0, w + 2.0);
            self.ui.outline(r, w / 2.0 + 1.0, dark);
        }
    }

    /// Der Schnitt geht durch den Punkt unter der Maus, auf Zehntel gerundet.
    fn set_cut(&mut self, i: usize, at: Point) {
        let axis = self.state.cut_axis;
        let from = self.state.parts[i].bounds().min[axis];
        self.state.cut_at = Some(((at[axis] - from) * 10.0).round() / 10.0);
    }

    /// Nimmt den Punkt unter der Maus, nahe einer Ecke genau die Ecke.
    fn measure(&mut self) {
        let Some((_, at, hit)) = self.under_mouse() else {
            return self.state.measured.clear();
        };
        let mouse = self.ui.input.mouse;
        let near = |p: &Point| {
            on_screen(&self.state, self.area, *p)
                .map_or(f32::MAX, |q| (q[0] - mouse[0]).hypot(q[1] - mouse[1]))
        };
        let corner = hit
            .face
            .into_iter()
            .min_by(|a, b| near(a).total_cmp(&near(b)));
        let point = corner.filter(|c| near(c) < SNAP).unwrap_or(at);
        if self.state.measured.len() == 2 {
            self.state.measured.clear();
        }
        self.state.measured.push(point);
    }

    pub(crate) fn keys(&mut self) {
        if self.ui.edit.is_some() || self.state.page != Page::Prepare {
            return;
        }
        for k in std::mem::take(&mut self.ui.input.keys) {
            // Danach gibt es noch ein Bild, die Tasten selbst sind schon verbraucht
            self.ui.again = true;
            let s = &mut self.state;
            let by = match (k, s.selected) {
                (Key::Undo, _) => {
                    s.undo();
                    continue;
                }
                (Key::Redo, _) => {
                    s.redo();
                    continue;
                }
                (Key::Escape, _) if !s.measured.is_empty() => {
                    s.measured.clear();
                    continue;
                }
                (Key::Escape, _) => {
                    s.selected = None;
                    continue;
                }
                (Key::Delete | Key::Backspace, Some(i)) => {
                    s.remove(i);
                    continue;
                }
                (Key::Copy, Some(i)) => {
                    s.copy(i);
                    continue;
                }
                (Key::Left, Some(i)) => (i, [-1.0, 0.0]),
                (Key::Right, Some(i)) => (i, [1.0, 0.0]),
                (Key::Up, Some(i)) => (i, [0.0, 1.0]),
                (Key::Down, Some(i)) => (i, [0.0, -1.0]),
                _ => continue,
            };
            s.remember_once("keys", by.0);
            let at = &mut s.parts[by.0].at;
            *at = [at[0] + by.1[0], at[1] + by.1[1]];
            s.moved();
        }
    }
}
