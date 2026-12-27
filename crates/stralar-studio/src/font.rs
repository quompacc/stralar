//! Schrift: Adwaita Sans, dieselbe wie im NIWOE-Desktop.

use std::collections::HashMap;
use stralar_engine::Rings;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Command, Format, PathData, Vector};
use swash::{FontRef, NormalizedCoord};

const DATA: &[u8] = include_bytes!("../../../assets/AdwaitaSans-Regular.ttf");
pub const ATLAS: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

impl Weight {
    fn value(self) -> f32 {
        match self {
            Weight::Regular => 400.0,
            Weight::Medium => 500.0,
            Weight::Bold => 620.0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Glyph {
    /// Platz im Atlas.
    pub at: [u32; 2],
    pub size: [u32; 2],
    /// Versatz vom Schreibpunkt, y nach unten.
    pub offset: [i32; 2],
}

pub struct Fonts {
    font: FontRef<'static>,
    context: ScaleContext,
    coords: [Vec<NormalizedCoord>; 3],
    glyphs: HashMap<(u16, u32, u8, Weight), Option<Glyph>>,
    pub pixels: Vec<u8>,
    pub dirty: bool,
    pen: [u32; 3],
}

/// So weit dürfen gerade Stücke von einer Rundung abweichen, in mm.
const CHORD: f32 = 0.01;

/// Die Ränder eines Zeichens aus geraden Stücken.
fn rings(path: impl PathData) -> Vec<Vec<Vector>> {
    let mut out: Vec<Vec<Vector>> = Vec::new();
    for part in path.commands() {
        if let Command::MoveTo(p) = part {
            out.push(vec![p]);
            continue;
        }
        let Some(ring) = out.last_mut() else { continue };
        let last = ring[ring.len() - 1];
        match part {
            Command::QuadTo(b, c) => {
                let bend = last - b * 2.0 + c;
                let n = (bend.length() / 4.0 / CHORD).sqrt().ceil().max(1.0);
                for i in 1..=n as usize {
                    let t = i as f32 / n;
                    let u = 1.0 - t;
                    ring.push(last * (u * u) + b * (2.0 * u * t) + c * (t * t));
                }
            }
            // Diese Schrift hat nur quadratische Bögen
            Command::LineTo(p) | Command::CurveTo(_, _, p) => ring.push(p),
            Command::MoveTo(_) | Command::Close => {}
        }
    }
    out
}

impl Fonts {
    /// Die Umrisse eines Textes, `size` mm hoch am großen Buchstaben und um die Mitte herum.
    pub fn outline(text: &str, size: f32) -> Rings {
        let font = FontRef::from_index(DATA, 0).expect("the bundled font is valid");
        let weight = [("wght", Weight::Bold.value())];
        let coords: Vec<_> = font.variations().normalized_coords(weight).collect();
        let metrics = font.metrics(&coords);
        let em = size * f32::from(metrics.units_per_em) / metrics.cap_height.max(1.0);
        let widths = font.glyph_metrics(&coords).scale(em);
        let mut context = ScaleContext::new();
        let mut scaler = context
            .builder(font)
            .size(em)
            .hint(false)
            .normalized_coords(&coords)
            .build();
        let mut out: Rings = Vec::new();
        let mut pen = 0.0;
        for c in text.chars() {
            let id = font.charmap().map(c);
            let glyph = scaler.scale_outline(id);
            out.extend(glyph.iter().flat_map(|o| rings(o.path())).map(|ring| {
                let place = |p: Vector| [f64::from(pen + p.x), f64::from(p.y - size / 2.0)];
                ring.into_iter().map(place).collect()
            }));
            pen += widths.advance_width(id);
        }
        for p in out.iter_mut().flatten() {
            p[0] -= f64::from(pen / 2.0);
        }
        out
    }

    pub fn new() -> Self {
        let font = FontRef::from_index(DATA, 0).expect("the bundled font is valid");
        let coords = [Weight::Regular, Weight::Medium, Weight::Bold].map(|w| {
            font.variations()
                .normalized_coords([("wght", w.value())])
                .collect()
        });
        Self {
            font,
            context: ScaleContext::new(),
            coords,
            glyphs: HashMap::new(),
            pixels: vec![0; (ATLAS * ATLAS) as usize],
            dirty: true,
            pen: [1, 1, 0],
        }
    }

    pub fn advance(&self, c: char, size: f32, weight: Weight) -> f32 {
        let id = self.font.charmap().map(c);
        self.font
            .glyph_metrics(&self.coords[weight as usize])
            .scale(size)
            .advance_width(id)
    }

    pub fn width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        let map = self.font.charmap();
        let m = self
            .font
            .glyph_metrics(&self.coords[weight as usize])
            .scale(size);
        text.chars().map(|c| m.advance_width(map.map(c))).sum()
    }

    /// Ein Zeichen in echten Bildpunkten. `sub` ist der Rest von x in Vierteln.
    pub fn glyph(&mut self, c: char, size: f32, weight: Weight, sub: u8) -> Option<Glyph> {
        let id = self.font.charmap().map(c);
        let key = (id, (size * 16.0).round() as u32, sub, weight);
        if let Some(g) = self.glyphs.get(&key) {
            return *g;
        }
        let glyph = self.draw(id, size, weight, sub);
        self.glyphs.insert(key, glyph);
        glyph
    }

    fn draw(&mut self, id: u16, size: f32, weight: Weight, sub: u8) -> Option<Glyph> {
        let mut scaler = self
            .context
            .builder(self.font)
            .size(size)
            .hint(false)
            .normalized_coords(&self.coords[weight as usize])
            .build();
        let image = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(f32::from(sub) / 4.0, 0.0))
            .render(&mut scaler, id)?;
        let (w, h) = (image.placement.width, image.placement.height);
        if w == 0 || h == 0 || w + 2 > ATLAS {
            return None;
        }
        if self.pen[0] + w + 1 > ATLAS {
            self.pen = [1, self.pen[1] + self.pen[2] + 1, 0];
        }
        if self.pen[1] + h + 1 > ATLAS {
            // Voll: neu anfangen. Kommt nur bei sehr vielen Größen vor
            self.glyphs.clear();
            self.pixels.fill(0);
            self.pen = [1, 1, 0];
        }
        let at = [self.pen[0], self.pen[1]];
        for y in 0..h {
            let from = (y * w) as usize;
            let to = ((at[1] + y) * ATLAS + at[0]) as usize;
            self.pixels[to..to + w as usize].copy_from_slice(&image.data[from..from + w as usize]);
        }
        self.pen[0] += w + 1;
        self.pen[2] = self.pen[2].max(h);
        self.dirty = true;
        Some(Glyph {
            at,
            size: [w, h],
            offset: [image.placement.left, -image.placement.top],
        })
    }
}
