//! Eine kleine eigene Oberfläche: Jedes Bild baut sie neu auf.
//!
//! Alle Maße sind unabhängig von der Skalierung des Bildschirms.

use crate::font::{ATLAS, Fonts, Weight};
use crate::gfx::Quad;
use crate::icons::{Icon, strokes};
use crate::theme::{Color, NONE, Theme};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn has(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[1] >= self.y && p[0] < self.x + self.w && p[1] < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn cut(&self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(
            x,
            y,
            (self.right().min(o.right()) - x).max(0.0),
            (self.bottom().min(o.bottom()) - y).max(0.0),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Undo,
    Redo,
    Copy,
}

pub type Id = u64;

/// Eine Kennung aus Text und Nummer.
pub fn id(name: &str, n: usize) -> Id {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in name.bytes().chain(n.to_le_bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Was seit dem letzten Bild geschah.
#[derive(Debug, Default)]
pub struct Input {
    pub mouse: [f32; 2],
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub wheel: f32,
    pub keys: Vec<Key>,
    pub typed: String,
    pub shift: bool,
    /// Strg, auf dem Mac die Befehlstaste.
    pub command: bool,
}

pub(crate) struct Edit {
    pub id: Id,
    pub text: String,
    pub all: bool,
}

pub struct Ui {
    pub theme: Theme,
    pub scale: f32,
    /// Größe des Fensters.
    pub size: [f32; 2],
    pub input: Input,
    pub fonts: Fonts,
    pub quads: Vec<Quad>,
    overlay: Vec<Quad>,
    on_overlay: bool,
    clips: Vec<Rect>,
    pub active: Option<Id>,
    pub(crate) edit: Option<Edit>,
    /// Offene Auswahlliste und ihr Platz im letzten Bild.
    pub(crate) popup: Option<(Id, Rect)>,
    pub(crate) scrolls: HashMap<Id, f32>,
    /// Felder in Reihenfolge, für die Tabulatortaste.
    pub(crate) fields: Vec<Id>,
    /// Es muss gleich noch ein Bild geben.
    pub again: bool,
    /// Die Maus wurde schon verbraucht.
    pub used: bool,
}

impl Ui {
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            scale: 1.0,
            size: [1360.0, 860.0],
            input: Input::default(),
            fonts: Fonts::new(),
            quads: Vec::new(),
            overlay: Vec::new(),
            on_overlay: false,
            clips: Vec::new(),
            active: None,
            edit: None,
            popup: None,
            scrolls: HashMap::new(),
            fields: Vec::new(),
            again: false,
            used: false,
        }
    }

    pub fn begin(&mut self) {
        self.quads.clear();
        self.overlay.clear();
        self.clips.clear();
        self.fields.clear();
        self.again = false;
        self.used = false;
    }

    /// Schließt das Bild ab und vergisst die einmaligen Eingaben.
    pub fn end(&mut self) {
        if self.input.pressed && !self.used {
            self.edit = None;
        }
        if self.input.keys.contains(&Key::Tab) && !self.fields.is_empty() {
            let at = self
                .edit
                .as_ref()
                .and_then(|e| self.fields.iter().position(|f| *f == e.id));
            let n = self.fields.len();
            let next = match (at, self.input.shift) {
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
                (None, _) => 0,
            };
            self.edit = Some(Edit {
                id: self.fields[next],
                text: String::new(),
                all: true,
            });
            self.again = true;
        }
        if self.input.released {
            self.active = None;
        }
        self.again |= self.input.pressed || self.input.released || !self.input.keys.is_empty();
        self.input.pressed = false;
        self.input.released = false;
        self.input.wheel = 0.0;
        self.input.keys.clear();
        self.input.typed.clear();
        let mut top = std::mem::take(&mut self.overlay);
        self.quads.append(&mut top);
        self.overlay = top;
    }

    // ---- Zeichnen ---------------------------------------------------------

    fn push(&mut self, r: Rect, color: Color, extra: [f32; 4], params: [f32; 4]) {
        let clip = self
            .clips
            .last()
            .copied()
            .unwrap_or(rect(-1e5, -1e5, 2e5, 2e5));
        let s = self.scale;
        if r.x > clip.right() || r.y > clip.bottom() || r.right() < clip.x || r.bottom() < clip.y {
            return;
        }
        let q = Quad {
            rect: [r.x * s, r.y * s, r.w * s, r.h * s],
            clip: [clip.x * s, clip.y * s, clip.w * s, clip.h * s],
            color,
            extra,
            params,
        };
        if self.on_overlay {
            self.overlay.push(q)
        } else {
            self.quads.push(q)
        }
    }

    /// Auf ganze Bildpunkte gelegt, damit Kanten scharf sind.
    fn snapped(&self, r: Rect) -> Rect {
        let f = |v: f32| (v * self.scale).round() / self.scale;
        let (x, y) = (f(r.x), f(r.y));
        rect(x, y, f(r.right()) - x, f(r.bottom()) - y)
    }

    pub fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        let r = self.snapped(r);
        self.push(r, color, [0.0; 4], [0.0, radius * self.scale, 0.0, 0.0]);
    }

    pub fn outline(&mut self, r: Rect, radius: f32, color: Color) {
        let r = self.snapped(r);
        let width = self.scale.round().max(1.0);
        self.push(r, color, [0.0; 4], [0.0, radius * self.scale, width, 0.0]);
    }

    /// Das Kamerabild, an den Ecken rund.
    pub fn video(&mut self, r: Rect, radius: f32) {
        let r = self.snapped(r);
        let whole = [0.0, 0.0, 1.0, 1.0];
        self.push(r, [1.0; 4], whole, [4.0, radius * self.scale, 0.0, 0.0]);
    }

    /// Weicher Schatten rund um eine Fläche.
    pub fn shadow(&mut self, r: Rect) {
        let soft = 22.0;
        let r = rect(
            r.x - soft,
            r.y - soft + 6.0,
            r.w + 2.0 * soft,
            r.h + 2.0 * soft,
        );
        let color = [0.0, 0.0, 0.0, if self.theme.dark { 0.6 } else { 0.22 }];
        self.push(r, color, [0.0; 4], [3.0, soft * 1.5 * self.scale, 0.0, 0.0]);
    }

    /// Fläche mit Rand.
    pub fn panel(&mut self, r: Rect, radius: f32, fill: Color, border: Color) {
        self.fill(r, radius, fill);
        if border != NONE {
            self.outline(r, radius, border);
        }
    }

    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, color: Color) {
        let k = size / 24.0;
        for [ax, ay, bx, by] in strokes(icon) {
            self.line(
                [x + ax * k, y + ay * k],
                [x + bx * k, y + by * k],
                1.7 * k,
                color,
            );
        }
    }

    /// Ein Strich mit runden Enden.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
        let s = self.scale;
        let g = width + 1.0;
        let r = rect(
            a[0].min(b[0]) - g,
            a[1].min(b[1]) - g,
            (a[0] - b[0]).abs() + 2.0 * g,
            (a[1] - b[1]).abs() + 2.0 * g,
        );
        let ends = [a[0] * s, a[1] * s, b[0] * s, b[1] * s];
        self.push(r, color, ends, [2.0, (width * s / 2.0).max(0.6), 0.0, 0.0]);
    }

    pub fn width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        self.fonts.width(text, size * self.scale, weight) / self.scale
    }

    /// Schreibt eine Zeile. `y` ist die Mitte der Zeile.
    pub fn text(&mut self, x: f32, y: f32, size: f32, weight: Weight, color: Color, text: &str) {
        let s = self.scale;
        let px = size * s;
        let mut pen = x * s;
        let base = (y * s + px * 0.355).round();
        for c in text.chars() {
            let sub = ((pen.fract() * 4.0) as u8).min(3);
            if let Some(g) = self.fonts.glyph(c, px, weight, sub) {
                let r = rect(
                    (pen.floor() + g.offset[0] as f32) / s,
                    (base + g.offset[1] as f32) / s,
                    g.size[0] as f32 / s,
                    g.size[1] as f32 / s,
                );
                let a = ATLAS as f32;
                let uv = [
                    g.at[0] as f32 / a,
                    g.at[1] as f32 / a,
                    (g.at[0] + g.size[0]) as f32 / a,
                    (g.at[1] + g.size[1]) as f32 / a,
                ];
                self.push(r, color, uv, [1.0, 0.0, 0.0, 0.0]);
            }
            pen += self.fonts.advance(c, px, weight);
        }
    }

    /// Kürzt mit … auf die Breite.
    pub fn fitted(&self, text: &str, size: f32, weight: Weight, most: f32) -> String {
        if self.width(text, size, weight) <= most {
            return text.to_owned();
        }
        let mut out: String = text.to_owned();
        while !out.is_empty() && self.width(&out, size, weight) + size > most {
            out.pop();
        }
        out.truncate(out.trim_end().len());
        out + "…"
    }

    /// Schreibt gekürzt in eine Breite.
    pub fn text_in(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        weight: Weight,
        color: Color,
        text: &str,
    ) {
        let t = self.fitted(text, size, weight, w);
        self.text(x, y, size, weight, color, &t);
    }

    pub fn centered(&mut self, r: Rect, size: f32, weight: Weight, color: Color, text: &str) {
        let t = self.fitted(text, size, weight, r.w);
        let w = self.width(&t, size, weight);
        self.text(
            r.x + (r.w - w) / 2.0,
            r.y + r.h / 2.0,
            size,
            weight,
            color,
            &t,
        );
    }

    /// Schreibt mehrzeilig und gibt die Höhe zurück.
    pub fn paragraph(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        size: f32,
        weight: Weight,
        color: Color,
        text: &str,
    ) -> f32 {
        let step = size * 1.45;
        let mut line = String::new();
        let mut n = 0.0;
        for word in text.split_whitespace() {
            let next = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.width(&next, size, weight) > w {
                self.text(x, y + step * (n + 0.5), size, weight, color, &line);
                n += 1.0;
                line = word.to_owned();
            } else {
                line = next;
            }
        }
        self.text(x, y + step * (n + 0.5), size, weight, color, &line);
        step * (n + 1.0)
    }

    // ---- Eingabe ----------------------------------------------------------

    pub fn push_clip(&mut self, r: Rect) {
        let r = self.clips.last().map_or(r, |c| c.cut(r));
        self.clips.push(r);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// Alles hierin liegt über der übrigen Oberfläche.
    pub(crate) fn overlay<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        let clips = std::mem::take(&mut self.clips);
        self.on_overlay = true;
        let r = f(self);
        self.on_overlay = false;
        self.clips = clips;
        r
    }

    pub fn hovers(&self, r: Rect) -> bool {
        let blocked = !self.on_overlay && self.popup.is_some();
        !blocked
            && r.has(self.input.mouse)
            && self.clips.last().is_none_or(|c| c.has(self.input.mouse))
    }

    /// Ein Druck auf die Fläche. Gilt beim Drücken, nicht beim Loslassen.
    pub fn pressed(&mut self, r: Rect) -> bool {
        let hit = self.input.pressed && !self.used && self.hovers(r);
        self.used |= hit;
        hit
    }

    /// Eine Fläche, die Klicks schluckt, damit sie nicht in die 3D-Ansicht gehen.
    pub fn block(&mut self, r: Rect) {
        if self.input.pressed && r.has(self.input.mouse) && self.popup.is_none() && !self.used {
            self.used = true;
            self.edit = None;
        }
    }

    /// Was vom Mausrad noch niemand verbraucht hat.
    pub fn wheel_rest(&mut self) -> f32 {
        std::mem::take(&mut self.input.wheel)
    }

    /// Rollbarer Bereich. Gibt die Verschiebung nach oben zurück.
    pub fn scroll(&mut self, id: Id, r: Rect, content: f32) -> f32 {
        let most = (content - r.h).max(0.0);
        let hover = self.hovers(r);
        let at = self.scrolls.entry(id).or_insert(0.0);
        if hover && self.input.wheel != 0.0 {
            *at -= self.input.wheel * 48.0;
            self.input.wheel = 0.0;
        }
        *at = at.clamp(0.0, most);
        let at = *at;
        if most > 0.5 {
            let h = (r.h * r.h / content).max(32.0);
            let y = r.y + (r.h - h) * at / most;
            let c = self.theme.border;
            self.fill(rect(r.right() - 7.0, y + 3.0, 4.0, h - 6.0), 2.0, c);
        }
        at
    }
}
