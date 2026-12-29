//! Fügt Zustand, Oberfläche und Grafik zu einem Bild zusammen.

use crate::camera::{Camera, Side, add, dot, sub};
use crate::compose::Lettering;
use crate::font::Weight::{Bold, Regular};
use crate::frame::Frame;
use crate::gfx::{Bead, Beads, Gfx, Mesh, Scene, Vertex};
use crate::icons::Icon;
use crate::mouse::Drag;
use crate::state::{Ask, Page, State, Tool};
use crate::theme::{Color, FORBIDDEN, SEAM, Theme};
use crate::tower;
use crate::ui::{Key, Rect, Ui, rect};
use crate::view_side::color;
use crate::view_tools;
use crate::widgets::mix;
use crate::{
    view_device, view_expert, view_filament, view_parts, view_preview, view_side, view_simple,
    view_top,
};
use std::sync::Arc;
use stralar_engine::Sliced;
use stralar_gcode::Kind;
use stralar_mesh::{Coat, Mark, Part, Triangle};
use stralar_printer::Picture;

/// Breite und Höhe des Vorschaubilds am Drucker.
const PORTRAIT: u32 = 512;

struct Shown {
    sliced: Arc<Sliced>,
    hidden: Vec<Kind>,
    /// Farben der Plätze, falls nach Material gefärbt ist.
    tones: Option<Vec<[u8; 3]>>,
    beads: Option<Beads>,
    starts: Vec<u32>,
}

/// Farbe einer bemalten Stelle: fest oder die eines Materialplatzes.
#[derive(Clone, Copy)]
enum Shade {
    Fixed(Color),
    Slot(u8),
}

/// Woran sich die Schnittlinie erkennen lässt: Teile, Teil, Achse, Stelle und Ort.
type CutAt = (u64, usize, usize, f32, [f32; 2]);

pub struct App {
    pub state: State,
    pub ui: Ui,
    pub frame: Frame,
    /// Rechte oder mittlere Taste.
    pub second: bool,
    /// Rad über der 3D-Ansicht.
    pub(crate) area: Rect,
    pub(crate) drag: Option<Drag>,
    pub(crate) last: [f32; 2],
    meshes: Vec<Mesh>,
    meshes_version: Option<u64>,
    /// Bemalte Stellen: Teil, Netz und Farbe.
    painted: Vec<(usize, Mesh, Shade)>,
    painted_version: Option<(u64, u64, Tool)>,
    shown: Option<Shown>,
    seam: Option<(CutAt, Option<Beads>)>,
    /// Der Reinigungsturm und die Größe, für die er gebaut ist.
    tower: Option<([f32; 3], Mesh)>,
    /// Der Text, bevor er übernommen ist.
    text: Option<(Lettering, Option<Mesh>)>,
    /// Das Kamerabild, das gerade auf der Grafikkarte liegt.
    video: Option<Arc<Picture>>,
}

/// Ecken für die Grafikkarte, um `lift` nach außen versetzt.
fn vertices(triangles: impl Iterator<Item = Triangle>, lift: f32) -> Vec<Vertex> {
    let mut out = Vec::with_capacity(triangles.size_hint().0 * 3);
    for t in triangles {
        let (a, b) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let normal = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let k = lift / dot(normal, normal).sqrt().max(1e-9);
        out.extend(t.map(|at| Vertex {
            at: add(at, normal, k),
            normal,
        }));
    }
    out
}

/// Teile liegen auf der Grafikkarte in der Mitte, verschoben wird beim Zeichnen.
fn at_origin(part: &Part) -> Part {
    let mut p = part.clone();
    p.at = [0.0; 2];
    p
}

impl App {
    pub fn new(theme: Theme) -> Self {
        Self {
            state: State::new(),
            ui: Ui::new(theme),
            frame: Frame::new(),
            second: false,
            area: Rect::default(),
            drag: None,
            last: [0.0; 2],
            meshes: Vec::new(),
            meshes_version: None,
            painted: Vec::new(),
            painted_version: None,
            shown: None,
            seam: None,
            tower: None,
            text: None,
            video: None,
        }
    }

    /// Ein Bild. `wake` meldet sich, wenn im Hintergrund etwas fertig ist.
    pub fn frame(
        &mut self,
        gfx: &mut Gfx,
        to: &wgpu::TextureView,
        size: [u32; 2],
        clock: Option<(u32, u32)>,
        wake: &(impl Fn() + Clone + Send + Sync + 'static),
    ) {
        let scale = self.ui.scale;
        self.ui.size = [size[0] as f32 / scale, size[1] as f32 / scale];
        self.ui.begin();
        self.frame.edges(&mut self.ui);
        self.build(clock, wake);
        self.ui.end();
        self.upload(gfx);
        if self.ui.fonts.dirty {
            gfx.set_atlas(&self.ui.fonts.pixels);
            self.ui.fonts.dirty = false;
        }
        if self.state.device.out.wanted {
            let order = self.portrait(gfx).and_then(|p| self.state.order(p));
            match order {
                Some(order) => self.state.device.send(order, wake.clone()),
                None => self.state.device.out.stop(),
            }
            wake();
        }
        let (s, a) = (&self.state, self.area);
        let scene = (!s.page.is_flat()).then(|| {
            let t = &self.ui.theme;
            let mut scene = Scene {
                view: s.camera.matrix(a.w / a.h),
                eye: s.camera.eye(),
                area: [a.x * scale, a.y * scale, a.w * scale, a.h * scale],
                bed: [s.printer.bed_size.x, s.printer.bed_size.y],
                plate: true,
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
                    let own = color(s.slots[s.slot_of(p)].color);
                    let c = if !s.on_plate(p) {
                        FORBIDDEN
                    } else if s.selected == Some(i) {
                        mix(own, t.accent, 0.35)
                    } else if s.tool == Tool::Join && s.partner() == Some(i) {
                        mix(own, t.warning, 0.6)
                    } else {
                        own
                    };
                    scene.parts.push((mesh, [p.at[0], p.at[1], 0.0], c));
                }
                for (i, mesh, c) in &self.painted {
                    let at = s.parts[*i].at;
                    let c = match c {
                        Shade::Fixed(c) => *c,
                        Shade::Slot(k) => s
                            .slots
                            .get(usize::from(*k))
                            .map_or(FORBIDDEN, |s| color(s.color)),
                    };
                    scene.parts.push((mesh, [at[0], at[1], 0.0], c));
                }
                if let (Some([at, _]), Some((_, mesh))) = (s.tower.shown, &self.tower) {
                    let [r, g, b, _] = view_preview::kind_color(Kind::Tower);
                    scene.parts.push((mesh, at, [r, g, b, 0.6]));
                }
                if let Some((l, Some(mesh))) = &self.text {
                    let own = l.ink.and_then(|k| s.slots.get(usize::from(k)));
                    let [r, g, b, _] = match own {
                        Some(slot) => color(slot.color),
                        None if l.sunk => t.warning,
                        None => t.success,
                    };
                    scene.parts.push((mesh, [0.0; 3], [r, g, b, 0.35]));
                }
                if let Some((_, Some(b))) = &self.seam {
                    scene.beads = Some((b, 0..b.count));
                }
            }
            scene
        });
        gfx.draw(to, size, &self.ui.theme, scene.as_ref(), &self.ui.quads);
    }

    fn build(
        &mut self,
        clock: Option<(u32, u32)>,
        wake: &(impl Fn() + Clone + Send + Sync + 'static),
    ) {
        let (ui, s) = (&mut self.ui, &mut self.state);
        let (w, h) = (ui.size[0], ui.size[1]);
        if s.page == Page::Preview && s.sliced.is_none() {
            s.page = Page::Prepare;
        }
        // Die Materialplätze richten sich nach dem Drucker, also gleich nach dem Start verbinden
        s.follow_device();
        if s.device.wants_link() {
            s.device.connect(wake.clone());
        }
        // Auch beim anderen Drucker kann noch etwas unterwegs sein
        for d in [&mut s.parked, &mut s.device] {
            d.follow();
            if let Some(note) = d.note.take() {
                s.message = Some(note);
            }
            if d.out.follow() {
                s.message = Some("Der Druck beginnt".into());
            }
        }
        s.follow_stock();
        let run = {
            let wake = wake.clone();
            move |s: &mut State| s.start(wake.clone())
        };
        let body = rect(0.0, view_top::TOP, w, h - view_top::TOP);
        let (area, side) = view_side::split(body);
        self.area = area;
        match s.page {
            Page::Filament(slot) => {
                view_filament::page(ui, s, slot);
                if ui.input.keys.contains(&Key::Escape) && ui.edit.is_none() {
                    s.page = Page::Prepare;
                }
            }
            Page::Device => {
                if s.device.is_linked() {
                    s.device.watch(wake.clone());
                }
                let wake = wake.clone();
                view_device::page(ui, s, body, &move |d| d.connect(wake.clone()));
                view_top::message(ui, s, area);
            }
            Page::Preview => {
                view_preview::legend(ui, s, area);
                view_preview::sliders(ui, s, area);
                view_top::views(ui, s, area);
                view_preview::panel(ui, s, side, clock);
            }
            Page::Prepare => {
                s.follow_bond(ui.input.down);
                s.follow_tower();
                view_tools::bond(ui, s, area);
                view_tools::measured(ui, s, area);
                if s.expert {
                    view_expert::panel(ui, s, side, &run);
                } else {
                    view_simple::panel(ui, s, side, &run);
                }
                view_parts::card(ui, s, area);
                if s.parts.is_empty() {
                    empty(ui, s, area);
                }
                view_tools::tools(ui, s, area);
                view_top::views(ui, s, area);
            }
        }
        if s.page != Page::Device {
            s.device.close_camera();
        }
        view_top::top(ui, s, &mut self.frame);
        if !s.page.is_flat() {
            view_top::message(ui, s, self.area);
            self.state.aspect = self.area.w / self.area.h.max(1.0);
            self.mouse();
            self.keys();
            self.show_brush();
        }
    }

    /// Bild der Teile für das Display des Druckers.
    pub(crate) fn portrait(&self, gfx: &mut Gfx) -> Option<Picture> {
        let s = &self.state;
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for b in s.parts.iter().map(Part::bounds) {
            min = std::array::from_fn(|i| min[i].min(b.min[i]));
            max = std::array::from_fn(|i| max[i].max(b.max[i]));
        }
        let camera = Camera::fit(Side::Free, min, max, 1.0);
        let mut scene = Scene {
            view: camera.matrix(1.0),
            eye: camera.eye(),
            area: [0.0, 0.0, PORTRAIT as f32, PORTRAIT as f32],
            bed: [s.printer.bed_size.x, s.printer.bed_size.y],
            plate: false,
            parts: Vec::new(),
            beads: None,
        };
        for (p, mesh) in s.parts.iter().zip(&self.meshes) {
            let own = color(s.slots[s.slot_of(p)].color);
            scene.parts.push((mesh, [p.at[0], p.at[1], 0.0], own));
        }
        for (i, mesh, shade) in &self.painted {
            if let Shade::Slot(k) = shade
                && let Some(slot) = s.slots.get(usize::from(*k))
            {
                let at = s.parts[*i].at;
                scene
                    .parts
                    .push((mesh, [at[0], at[1], 0.0], color(slot.color)));
            }
        }
        Some(Picture {
            width: PORTRAIT,
            height: PORTRAIT,
            pixels: gfx.portrait(PORTRAIT, &self.ui.theme, &scene)?,
        })
    }

    /// Bringt neue Teile und Bahnen auf die Grafikkarte.
    fn upload(&mut self, gfx: &mut Gfx) {
        let next = &self.state.device.picture;
        let shown = |p: &Arc<Picture>| self.video.as_ref().is_some_and(|v| Arc::ptr_eq(v, p));
        if let Some(p) = next.as_ref().filter(|p| !shown(p)) {
            gfx.set_video([p.width, p.height], &p.pixels);
            self.video = Some(p.clone());
        }
        if self.meshes_version != Some(self.state.parts_version) {
            self.meshes = self
                .state
                .parts
                .iter()
                .map(|p| gfx.load_mesh(&vertices(at_origin(p).placed(), 0.0)))
                .collect();
            self.meshes_version = Some(self.state.parts_version);
        }
        let s = &self.state;
        let version = Some((s.parts_version, s.paint_version, s.tool));
        if self.painted_version != version {
            self.painted = painted(s, gfx);
            self.painted_version = version;
        }
        let cut = s
            .selected
            .filter(|_| s.tool == Tool::Cut && s.page == Page::Prepare)
            .map(|i| {
                (
                    s.parts_version,
                    i,
                    s.cut_axis,
                    s.cut_place(i),
                    s.parts[i].at,
                )
            });
        if cut != self.seam.as_ref().map(|c| c.0) {
            let color = self.ui.theme.warning;
            self.seam = cut.map(|c| (c, gfx.load_beads(&seam(&s.parts[c.1], c.2, c.3, color))));
        }
        let size = s.tower.shown.map(|[a, b]| sub(b, a));
        // Beim Schieben ändert sich die Größe höchstens in der letzten Stelle
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01);
        match (size, &self.tower) {
            (Some(size), Some((old, _))) if near(size, *old) => {}
            (Some(size), _) => {
                let v = vertices(tower::faces(size).into_iter(), 0.0);
                self.tower = Some((size, gfx.load_mesh(&v)));
            }
            (None, _) => self.tower = None,
        }
        let shown = s.tool == Tool::Text && s.lettering.on.is_some();
        if !shown {
            self.text = None;
        } else if self.text.as_ref().is_none_or(|t| t.0 != s.lettering) {
            let mesh = s.lettering.ready().map(|(i, spot, rings)| {
                let l = &s.lettering;
                let body = s.parts[i].stamp(&rings, spot, l.deep, l.sunk);
                gfx.load_mesh(&vertices(body.into_iter(), 0.0))
            });
            self.text = Some((s.lettering.clone(), mesh));
        }
        match &self.state.sliced {
            None => self.shown = None,
            Some(s) => {
                let st = &self.state;
                let tones = st
                    .by_material
                    .then(|| st.slots.iter().map(|s| s.color).collect::<Vec<_>>());
                let old = self.shown.as_ref().is_some_and(|o| {
                    Arc::ptr_eq(&o.sliced, s) && o.hidden == self.state.hidden && o.tones == tones
                });
                if !old {
                    let slots = self.state.by_material.then_some(&self.state.slots[..]);
                    let p = view_preview::paths(s, &self.state.hidden, slots);
                    self.shown = Some(Shown {
                        sliced: s.clone(),
                        hidden: self.state.hidden.clone(),
                        tones,
                        beads: gfx.load_beads(&p.beads),
                        starts: p.starts,
                    });
                }
            }
        }
    }
}

/// Beim Malen sind nur die eigene Bemalung und die Materialien zu sehen, sonst alles.
fn painted(s: &State, gfx: &Gfx) -> Vec<(usize, Mesh, Shade)> {
    let mut out = Vec::new();
    for (i, p) in s.parts.iter().map(at_origin).enumerate() {
        for k in 0..s.slots.len() as u8 {
            // Tiefer als Stützen und Naht, die liegen darüber
            let v = vertices(p.painted(Coat::Color, Mark::Color(k)), PAINT / 2.0);
            if !v.is_empty() {
                out.push((i, gfx.load_mesh(&v), Shade::Slot(k)));
            }
        }
        for coat in [Coat::Support, Coat::Seam] {
            if matches!(s.tool, Tool::Paint(c) if c != coat) {
                continue;
            }
            for mark in [Mark::Here, Mark::Never] {
                let v = vertices(p.painted(coat, mark), PAINT);
                if !v.is_empty() {
                    let color = match (coat, mark) {
                        (_, Mark::Never) => FORBIDDEN,
                        (Coat::Support, _) => view_preview::kind_color(Kind::Support),
                        _ => SEAM,
                    };
                    let [r, g, b, _] = color;
                    out.push((i, gfx.load_mesh(&v), Shade::Fixed([r, g, b, 0.35])));
                }
            }
        }
    }
    out
}

/// So hoch liegt die Farbe über der Fläche, in mm. Sonst flimmern beide ineinander.
const PAINT: f32 = 0.04;

/// Die Schnittlinie auf dem Teil und ein Rahmen darum, `at` ab der unteren Kante.
fn seam(part: &Part, axis: usize, at: f32, color: Color) -> Vec<Bead> {
    let b = part.bounds();
    let at = b.min[axis] + at;
    let size = part.size();
    let wide = (size[0].max(size[1]).max(size[2]) / 200.0).clamp(0.15, 1.5);
    let mut lines = part.outline(axis, at);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let corner = |i: usize| {
        let mut p = [at; 3];
        let out = 12.0 * wide;
        p[u] = if i == 0 || i == 3 {
            b.min[u] - out
        } else {
            b.max[u] + out
        };
        p[v] = if i < 2 {
            b.min[v] - out
        } else {
            b.max[v] + out
        };
        // Unter dem Bett ist nichts zu sehen
        p[2] = p[2].max(0.0);
        p
    };
    lines.extend((0..4).map(|i| [corner(i), corner((i + 1) % 4)]));
    let color = color.map(|c| (c * 255.0) as u8);
    lines
        .into_iter()
        .map(|l| {
            // Bahnen hängen unter ihrer Höhe, die Linie soll mittig liegen
            let [a, b] = l.map(|p| [p[0], p[1], p[2] + wide / 2.0]);
            Bead {
                a,
                b,
                size: [wide, wide],
                color,
            }
        })
        .collect()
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
        "3MF oder STL öffnen",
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

#[cfg(test)]
#[path = "color_tests.rs"]
mod color_tests;

#[cfg(test)]
#[path = "cut_tests.rs"]
mod cut_tests;

#[cfg(test)]
#[path = "device_tests.rs"]
mod device_tests;
#[cfg(test)]
#[path = "shelf_tests.rs"]
mod shelf_tests;
#[cfg(test)]
#[path = "tower_tests.rs"]
mod tower_tests;
