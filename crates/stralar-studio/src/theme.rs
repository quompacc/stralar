//! Farben wie im NIWOE-Desktop: fünf Farbwelten, jede dunkel und hell, dazu hoher Kontrast.
//!
//! Die Werte stehen dort in `niwoe-tokens` (`color.rs`, `world.rs`), die Mischungen in `control.rs`.
//! Überall sonst gilt die erste Welt.

pub type Color = [f32; 4];

pub const fn rgb(hex: u32) -> Color {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
        1.0,
    ]
}

pub const NONE: Color = [0.0; 4];

/// Was nicht geht: Teile neben der Platte, verbotene Stellen.
pub const FORBIDDEN: Color = rgb(0xd2453c);
/// Aufgemalte Naht.
pub const SEAM: Color = rgb(0xf2a33c);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Hinter der 3D-Ansicht.
    pub background: Color,
    /// Fenster, Leisten und Karten über der 3D-Ansicht.
    pub surface: Color,
    /// Karten auf einer Seite, Felder und Rinnen.
    pub raised: Color,
    /// Was gewählt ist oder unter der Maus liegt.
    pub selected: Color,
    /// Was sich drücken lässt, unter der Maus und am Rand.
    pub control: Color,
    pub control_hover: Color,
    pub rim: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub text: Color,
    pub dim: Color,
    /// Feine Linien.
    pub border: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    pub bed: Color,
    pub bed_line: Color,
}

pub const fn mix(a: Color, b: Color, k: f32) -> Color {
    let mut out = a;
    let mut i = 0;
    while i < 4 {
        out[i] = a[i] + (b[i] - a[i]) * k;
        i += 1;
    }
    out
}

/// Hintergrund, Fläche, Akzent, Schrift und blasse Schrift.
type Colors = [u32; 5];
/// Fehler, Warnung und Erfolg.
type Signs = [u32; 3];

const DARK_SIGNS: Signs = [0xff9e9e, 0xf2b866, 0x5fd4a0];
const LIGHT_SIGNS: Signs = [0x861814, 0x663900, 0x064f35];

/// Name im NIWOE-Desktop, dunkle und helle Seite.
const WORLDS: [(&str, Colors, Colors); 5] = [
    (
        "",
        [0x0b0f17, 0x101624, 0x6ea8ff, 0xe8ecf3, 0xa9b4c7],
        [0xe6eaf0, 0xeef1f5, 0x1d57c2, 0x0f1524, 0x364057],
    ),
    (
        "mocha",
        [0x1d140c, 0x261709, 0xd89854, 0xf2eae4, 0xc8b3a1],
        [0xf2e8df, 0xf6efea, 0x875108, 0x240f00, 0x5b3713],
    ),
    (
        "tokyo",
        [0x141422, 0x18182f, 0xb593ef, 0xeaebf6, 0xb2b4d4],
        [0xe8e9f4, 0xeff0f8, 0x7239b8, 0x12122c, 0x3b3b63],
    ),
    (
        "forest",
        [0x0f1812, 0x101f15, 0x61bf7e, 0xe7eee9, 0xaabdaf],
        [0xe3ede6, 0xecf3ee, 0x2b6f42, 0x011c0c, 0x224a31],
    ),
    (
        "dusk",
        [0x1d1218, 0x26141f, 0xe583b0, 0xf2e9ee, 0xc8afbc],
        [0xf1e6ec, 0xf6eef2, 0x9e2c69, 0x240c1a, 0x583248],
    ),
];

pub const DARK: Theme = theme(WORLDS[0].1, DARK_SIGNS, true);
pub const LIGHT: Theme = theme(WORLDS[0].2, LIGHT_SIGNS, false);

const fn theme(colors: Colors, signs: Signs, dark: bool) -> Theme {
    let [background, surface, accent, text, dim] = colors;
    let (surface, accent, text) = (rgb(surface), rgb(accent), rgb(text));
    // Dunkel hebt sich ein Knopf durch die Schriftfarbe ab, hell durch Weiß
    let (toward, control, hover, rim) = if dark {
        (text, 0.118, 0.18, 0.188)
    } else {
        (rgb(0xffffff), 0.588, 0.843, 0.212)
    };
    let raised = mix(surface, text, 0.055);
    let bed = mix(surface, text, if dark { 0.05 } else { 0.15 });
    Theme {
        dark,
        background: rgb(background),
        surface,
        raised,
        selected: mix(surface, text, 0.102),
        control: mix(surface, toward, control),
        control_hover: mix(surface, toward, hover),
        rim: mix(surface, text, rim),
        accent,
        on_accent: rgb(if dark { 0x0b0f17 } else { 0xffffff }),
        text,
        dim: rgb(dim),
        border: mix(surface, text, 0.102),
        error: rgb(signs[0]),
        warning: rgb(signs[1]),
        success: rgb(signs[2]),
        bed,
        bed_line: mix(bed, mix(text, accent, 0.5), if dark { 0.14 } else { 0.18 }),
    }
}

/// Weiß auf Schwarz oder umgekehrt, mit kräftigen Rändern.
fn strong(dark: bool) -> Theme {
    let (colors, signs, line) = if dark {
        let colors = [0x000000, 0x080808, 0xa8ceff, 0xffffff, 0xdcdcdc];
        (colors, [0xffb4b4, 0xffd280, 0x86f0be], 0xa8a8a8)
    } else {
        let colors = [0xffffff, 0xffffff, 0x083280, 0x000000, 0x2c2c2c];
        (colors, [0x7a0c0c, 0x563000, 0x004228], 0x545454)
    };
    Theme {
        rim: rgb(colors[4]),
        border: rgb(line),
        ..theme(colors, signs, dark)
    }
}

/// Das Aussehen, wie es in den Einstellungen von NIWOE steht: `dark`, `tokyo-light` …
pub fn from_settings(text: &str) -> Option<Theme> {
    let general = text.lines().map(str::trim);
    let general = general.skip_while(|l| *l != "[general]").skip(1);
    let (mut name, mut contrast) = (None, false);
    for line in general.take_while(|l| !l.starts_with('[')) {
        match line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("theme", v)) => name = v.split('"').nth(1),
            Some(("high_contrast", v)) => contrast = v.starts_with("true"),
            _ => {}
        }
    }
    let name = name.unwrap_or("dark");
    let (world, side) = name.rsplit_once('-').unwrap_or(("", name));
    let (_, dark, light) = WORLDS.into_iter().find(|w| w.0 == world)?;
    match side {
        "dark" | "light" if contrast => Some(strong(side == "dark")),
        "dark" => Some(theme(dark, DARK_SIGNS, true)),
        "light" => Some(theme(light, LIGHT_SIGNS, false)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
