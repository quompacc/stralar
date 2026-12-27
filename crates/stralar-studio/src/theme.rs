//! Farben wie im NIWOE-Desktop.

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
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub selected: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub text: Color,
    pub dim: Color,
    pub border: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    pub bed: Color,
    pub bed_line: Color,
}

pub const DARK: Theme = Theme {
    dark: true,
    background: rgb(0x0b0f17),
    surface: rgb(0x101624),
    raised: rgb(0x182032),
    selected: rgb(0x1d2b47),
    accent: rgb(0x6ea8ff),
    on_accent: rgb(0x0b0f17),
    text: rgb(0xe8ecf3),
    dim: rgb(0xa9b4c7),
    border: rgb(0x2a3447),
    error: rgb(0xff9e9e),
    warning: rgb(0xf2b866),
    success: rgb(0x5fd4a0),
    bed: rgb(0x1a2233),
    bed_line: rgb(0x324162),
};

pub const LIGHT: Theme = Theme {
    dark: false,
    background: rgb(0xe6eaf0),
    surface: rgb(0xeef1f5),
    raised: rgb(0xd9dfe8),
    selected: rgb(0xcfdcf3),
    accent: rgb(0x1d57c2),
    on_accent: rgb(0xffffff),
    text: rgb(0x0f1524),
    dim: rgb(0x364057),
    border: rgb(0xb4becd),
    error: rgb(0x861814),
    warning: rgb(0x663900),
    success: rgb(0x064f35),
    bed: rgb(0xccd5df),
    bed_line: rgb(0xa9b5c5),
};
