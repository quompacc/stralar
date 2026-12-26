//! Fügt Zustand, Oberfläche und Grafik zu einem Bild zusammen.

use crate::camera::sub;
use crate::font::Weight::{Bold, Regular};
use crate::gfx::{Beads, Gfx, Mesh, Scene, Vertex};
use crate::icons::Icon;
use crate::state::{Ask, Page, State, Tool};
use crate::theme::{Theme, rgb};
use crate::ui::{Key, Rect, Ui, rect};
use crate::view_simple::color;
use crate::widgets::mix;
use crate::{view_expert, view_filament, view_preview, view_simple, view_top};
use std::sync::Arc;
use stralar_engine::Sliced;
use stralar_gcode::Kind;
use stralar_mesh::Part;

/// Was die Maus in der 3D-Ansicht gerade tut.
#[derive(Clone, Copy)]
enum Drag {
    Part {
        index: usize,
        grab: [f32; 2],
        height: f32,
    },
    Orbit,
    Pan,
}

struct Shown {
    sliced: Arc<Sliced>,
    hidden: Vec<Kind>,
    beads: Option<Beads>,
    starts: Vec<u32>,
}

pub struct App {
    pub state: State,
    pub ui: Ui,
    /// Rechte oder mittlere Taste.
    pub second: bool,
    /// Rad über der 3D-Ansicht.
    area: Rect,
    drag: Option<Drag>,
    last: [f32; 2],
    meshes: Vec<Mesh>,
    meshes_version: Option<u64>,
    shown: Option<Shown>,
}

pub fn vertices(part: &Part) -> Vec<Vertex> {
    let mut at_origin = part.clone();
    at_origin.at = [0.0; 2];
    let mut out = Vec::with_capacity(part.triangles() * 3);
    for t in at_origin.placed() {
        let (a, b) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let normal = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        out.extend(t.map(|at| Vertex { at, normal }));
    }
    out
}

impl App {
    pub fn new(theme: Theme) -> Self {
        Self {
            state: State::new(),
            ui: Ui::new(theme),
            second: false,
            area: Rect::default(),
            drag: None,
            last: [0.0; 2],
            meshes: Vec::new(),
            meshes_version: None,
            shown: None,
        }
    }

    /// Ein Bild. `wake` meldet sich, wenn im Hintergrund etwas fertig ist.
    pub fn frame(
        &mut self,
        gfx: &mut Gfx,
        to: &wgpu::TextureView,
        size: [u32; 2],
        clock: Option<(u32, u32)>,
        wake: &(impl Fn() + Clone + Send + 'static),
    ) {
        let scale = self.ui.scale;
        self.ui.size = [size[0] as f32 / scale, size[1] as f32 / scale];
        self.ui.begin();
        self.build(clock, wake);
        self.ui.end();
        self.upload(gfx);
        if self.ui.fonts.dirty {
            gfx.set_atlas(&self.ui.fonts.pixels);
            self.ui.fonts.dirty = false;
        }
        let (s, a) = (&self.state, self.area);
        let scene = (!matches!(s.page, Page::Filament(_))).then(|| {
            let t = &self.ui.theme;
            let mut scene = Scene {
                view: s.camera.matrix(a.w / a.h),
                eye: s.camera.eye(),
                area: [a.x * scale, a.y * scale, a.w * scale, a.h * scale],
                bed: [s.printer.bed_size.x, s.printer.bed_size.y],
                parts: Vec::new(),
                beads: None,
            };
            if let (Page::Preview, Some(shown)) = (s.page, &self.shown) {
                scene.beads = shown
                    .beads
                    .as_ref()
                    .map(|b| (b, 0..shown_until(&shown.starts, s.layer, s.within)));
            } else {
                for (i, (p, mesh)) in s.parts.iter().zip(&self.meshes).enumerate() {
                    let own = color(s.slots[s.model_slot].color);
                    let c = if !s.on_plate(p) {
                        rgb(0xd2453c)
                    } else if s.selected == Some(i) {
                        mix(own, t.accent, 0.35)
                    } else {
                        own
                    };
                    scene.parts.push((mesh, [p.at[0], p.at[1], 0.0], c));
                }
            }
            scene
        });
        gfx.draw(to, size, &self.ui.theme, scene.as_ref(), &self.ui.quads);
    }

    fn build(&mut self, clock: Option<(u32, u32)>, wake: &(impl Fn() + Clone + Send + 'static)) {
        let (ui, s) = (&mut self.ui, &mut self.state);
        let (w, h) = (ui.size[0], ui.size[1]);
        if s.page == Page::Preview && s.sliced.is_none() {
            s.page = Page::Prepare;
        }
        let run = {
            let wake = wake.clone();
            move |s: &mut State| s.start(wake.clone())
        };
        let body = rect(0.0, view_top::TOP, w, h - view_top::TOP);
        match s.page {
            Page::Filament(slot) => {
                view_filament::page(ui, s, slot);
                if ui.input.keys.contains(&Key::Escape) && ui.edit.is_none() {
                    s.page = Page::Prepare;
                }
            }
            Page::Preview => {
                let side = 320.0;
                self.area = rect(0.0, body.y, w - side, body.h);
                view_preview::legend(ui, s, self.area);
                view_preview::sliders(ui, s, self.area);
                view_top::views(ui, s, self.area);
                view_preview::panel(ui, s, rect(w - side, body.y, side, body.h), clock);
            }
            Page::Prepare => {
                if s.expert {
                    let side = view_expert::WIDTH;
                    self.area = rect(side, body.y, w - side, body.h);
                    view_expert::panel(ui, s, rect(0.0, body.y, side, body.h), &run);
                    view_expert::parts(ui, s, self.area);
                } else {
                    let side = 360.0;
                    self.area = rect(0.0, body.y, w - side, body.h);
                    view_simple::panel(ui, s, rect(w - side, body.y, side, body.h), &run);
                }
                if s.parts.is_empty() {
                    empty(ui, s, self.area);
                } else {
                    view_top::tools(ui, s, self.area);
                }
                view_top::views(ui, s, self.area);
            }
        }
        view_top::top(ui, s);
        if !matches!(s.page, Page::Filament(_)) {
            view_top::message(ui, s, self.area);
            self.state.aspect = self.area.w / self.area.h.max(1.0);
            self.mouse();
            self.keys();
        }
    }

    /// Punkt der Maus in der Ansicht, −1 bis 1.
    fn spot(&self) -> [f32; 2] {
        let (m, a) = (self.ui.input.mouse, self.area);
        [
            (m[0] - a.x) / a.w * 2.0 - 1.0,
            1.0 - (m[1] - a.y) / a.h * 2.0,
        ]
    }

    fn mouse(&mut self) {
        let m = self.ui.input.mouse;
        let moved = [m[0] - self.last[0], m[1] - self.last[1]];
        self.last = m;
        let [x, y] = self.spot();
        let inside = self.area.has(m) && self.ui.popup.is_none();
        if self.ui.input.pressed && inside && !self.ui.used {
            self.ui.used = true;
            self.ui.edit = None;
            let (from, dir) = self.state.camera.ray(x, y, self.state.aspect);
            let parts = if self.state.page == Page::Prepare {
                &self.state.parts[..]
            } else {
                &[]
            };
            let hit = parts
                .iter()
                .enumerate()
                .filter_map(|(i, p)| Some((i, p.hit(from, dir)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            self.drag = Some(match hit {
                Some((index, far)) => {
                    let height = from[2] + dir[2] * far;
                    let at = self.state.parts[index].at;
                    let grab = [
                        from[0] + dir[0] * far - at[0],
                        from[1] + dir[1] * far - at[1],
                    ];
                    self.state.selected = Some(index);
                    Drag::Part {
                        index,
                        grab,
                        height,
                    }
                }
                None => {
                    if self.state.page == Page::Prepare {
                        self.state.selected = None;
                    }
                    if self.ui.input.shift {
                        Drag::Pan
                    } else {
                        Drag::Orbit
                    }
                }
            });
        } else if self.second && self.drag.is_none() && inside {
            self.drag = Some(Drag::Pan);
        } else if !self.ui.input.down && !self.second {
            self.drag = None;
        }
        if moved != [0.0; 2] {
            match self.drag {
                Some(Drag::Orbit) => self.state.camera.orbit(moved[0], moved[1]),
                Some(Drag::Pan) => self.state.camera.pan(moved[0], moved[1], self.area.h),
                Some(Drag::Part {
                    index,
                    grab,
                    height,
                }) if self.state.tool == Tool::Move => {
                    if let Some(p) = self.state.camera.on_plane(x, y, self.state.aspect, height) {
                        let bed = &self.state.printer.bed_size;
                        let at = [
                            (p[0] - grab[0]).clamp(0.0, bed.x),
                            (p[1] - grab[1]).clamp(0.0, bed.y),
                        ];
                        self.state.parts[index].at = at;
                        // Nur verschoben: Das Netz auf der Grafikkarte bleibt gültig
                        self.state.changed();
                    }
                }
                _ => {}
            }
        }
        if inside && self.ui.input.wheel == 0.0 {
            return;
        }
        if inside {
            self.state.camera.zoom(self.ui.wheel_rest());
        }
    }

    fn keys(&mut self) {
        if self.ui.edit.is_some() || self.state.page != Page::Prepare {
            return;
        }
        let Some(i) = self.state.selected else { return };
        for k in self.ui.input.keys.clone() {
            let by = match k {
                Key::Delete | Key::Backspace => {
                    self.state.remove(i);
                    return;
                }
                Key::Escape => {
                    self.state.selected = None;
                    return;
                }
                Key::Left => [-1.0, 0.0],
                Key::Right => [1.0, 0.0],
                Key::Up => [0.0, 1.0],
                Key::Down => [0.0, -1.0],
                Key::Enter | Key::Tab => continue,
            };
            let at = &mut self.state.parts[i].at;
            *at = [at[0] + by[0], at[1] + by[1]];
            self.state.changed();
        }
    }

    /// Bringt neue Teile und Bahnen auf die Grafikkarte.
    fn upload(&mut self, gfx: &Gfx) {
        if self.meshes_version != Some(self.state.parts_version) {
            self.meshes = self
                .state
                .parts
                .iter()
                .map(|p| gfx.load_mesh(&vertices(p)))
                .collect();
            self.meshes_version = Some(self.state.parts_version);
        }
        match &self.state.sliced {
            None => self.shown = None,
            Some(s) => {
                let old = self
                    .shown
                    .as_ref()
                    .is_some_and(|o| Arc::ptr_eq(&o.sliced, s) && o.hidden == self.state.hidden);
                if !old {
                    let p = view_preview::paths(s, &self.state.hidden);
                    self.shown = Some(Shown {
                        sliced: s.clone(),
                        hidden: self.state.hidden.clone(),
                        beads: gfx.load_beads(&p.beads),
                        starts: p.starts,
                    });
                }
            }
        }
    }
}

/// Wie viele Bahnen bis zu dieser Stelle zu sehen sind.
fn shown_until(starts: &[u32], layer: usize, within: f32) -> u32 {
    let (Some(a), Some(b)) = (starts.get(layer), starts.get(layer + 1)) else {
        return 0;
    };
    a + ((b - a) as f32 * within).ceil() as u32
}

fn empty(ui: &mut Ui, s: &mut State, area: Rect) {
    let t = ui.theme;
    let r = rect(
        area.x + area.w / 2.0 - 170.0,
        area.y + area.h / 2.0 - 76.0,
        340.0,
        152.0,
    );
    ui.panel(r, 18.0, t.surface, t.border);
    ui.centered(
        rect(r.x, r.y + 20.0, r.w, 28.0),
        18.0,
        Bold,
        t.text,
        "Noch kein Teil",
    );
    ui.centered(
        rect(r.x, r.y + 46.0, r.w, 24.0),
        14.0,
        Regular,
        t.dim,
        "STL-Datei öffnen",
    );
    if ui.button(
        rect(r.x + 70.0, r.y + 86.0, 200.0, 46.0),
        Some(Icon::Plus),
        "Öffnen",
        true,
        true,
    ) {
        s.ask = Some(Ask::Open);
    }
    ui.block(r);
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
