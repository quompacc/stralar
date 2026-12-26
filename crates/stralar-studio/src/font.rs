//! Schrift: Adwaita Sans, dieselbe wie im NIWOE-Desktop.

use std::collections::HashMap;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};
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

impl Fonts {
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
