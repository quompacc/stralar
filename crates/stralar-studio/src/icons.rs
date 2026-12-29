//! Eigene Symbole, 24 Einheiten breit: `M`/`L` mit Punkten, `O` ist ein Kreis.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Minus,
    Move,
    Turn,
    Size,
    Flat,
    Mirror,
    Cut,
    Measure,
    Arrange,
    PaintColor,
    PaintSupport,
    PaintSeam,
    Join,
    Text,
    Undo,
    Redo,
    Copy,
    Trash,
    Down,
    Back,
    Search,
    Check,
    Warning,
    Close,
    Fill,
    Reset,
    Eye,
    EyeOff,
    Printer,
    Layers,
    Save,
}

fn path(icon: Icon) -> &'static str {
    match icon {
        Icon::Plus => "M12 5 L12 19 M5 12 L19 12",
        Icon::Minus => "M5 12 L19 12",
        Icon::Move => {
            "M12 3 L12 21 M3 12 L21 12 M9 6 L12 3 L15 6 M9 18 L12 21 L15 18 M6 9 L3 12 L6 15 M18 9 L21 12 L18 15"
        }
        Icon::Turn => {
            "M20 12 L19.4 15 L17.7 17.7 L15 19.4 L12 20 L9 19.4 L6.300 17.7 L4.6 15 L4 12 L4.6 9 L6.3 6.300 L9 4.6 L12 4 L15 4.6 L18.5 7 M19 3 L19 7.5 L14.500 7.5"
        }
        Icon::Size => "M4 14 L4 20 L10 20 M20 10 L20 4 L14 4 M4 20 L11 13 M20 4 L13 11",
        Icon::Flat => "M4 20 L20 20 M7 15.5 L12 5 L17 15.5 L7 15.5",
        Icon::Mirror => {
            "M12 3 L12 6 M12 8.500 L12 11.500 M12 14 L12 17 M12 19.500 L12 21 M9 6 L9 18 L3 18 L9 6 M15 6 L15 18 L21 18 L15 6"
        }
        Icon::Cut => "O6 7 2.500 O6 17 2.500 M8.200 8.300 L20 16.500 M8.200 15.700 L20 7.500",
        Icon::Measure => {
            "M3 16 L16 3 L21 8 L8 21 L3 16 M6.200 12.800 L8.200 14.800 M9.400 9.600 L12 12.200 M12.600 6.400 L14.600 8.400"
        }
        Icon::Arrange => {
            "M4 4 L10.500 4 L10.500 12 L4 12 L4 4 M13.500 4 L20 4 L20 8 L13.500 8 L13.500 4 M4 15 L10.500 15 L10.500 20 L4 20 L4 15 M13.500 11 L20 11 L20 20 L13.500 20 L13.500 11"
        }
        Icon::PaintColor => {
            "M12 3 L17 10 L18.500 14 L17.500 17.500 L15 20 L12 20.700 L9 20 L6.500 17.500 L5.500 14 L7 10 L12 3 M9 14.500 L10 17 L12 18"
        }
        Icon::PaintSupport => {
            "M3 5 L21 5 L21 9 L3 9 L3 5 M7 9 L7 13 L12 16 L12 21 M17 9 L17 13 L12 16 M8 21 L16 21"
        }
        Icon::PaintSeam => {
            "M5 4 L19 4 L19 20 L5 20 L5 4 M12 5 L12 6.500 M12 9 L12 11 M12 13.500 L12 15.500 M12 18 L12 19"
        }
        Icon::Join => "M9 4 L4 4 L4 15 L9 15 M9 4 L15 4 L15 9 M9 15 L9 20 L20 20 L20 9 L15 9",
        Icon::Text => "M5 7 L5 4.500 L19 4.500 L19 7 M12 4.500 L12 19.500 M9 19.500 L15 19.500",
        Icon::Undo => {
            "M8 5 L4 9 L8 13 M4 9 L14 9 L17.500 10.500 L19.500 14 L17.500 17.500 L14 19 L9 19"
        }
        Icon::Redo => {
            "M16 5 L20 9 L16 13 M20 9 L10 9 L6.500 10.500 L4.500 14 L6.500 17.500 L10 19 L15 19"
        }
        Icon::Copy => "M9 9 L20 9 L20 20 L9 20 L9 9 M15 9 L15 4 L4 4 L4 15 L9 15",
        Icon::Trash => {
            "M4 7 L20 7 M9 7 L9 4 L15 4 L15 7 M6 7 L7 20 L17 20 L18 7 M10 11 L10 16 M14 11 L14 16"
        }
        Icon::Down => "M6 9 L12 15 L18 9",
        Icon::Back => "M20 12 L4 12 M10 6 L4 12 L10 18",
        Icon::Search => "O11 11 7 M16 16 L20.500 20.5",
        Icon::Check => "M5 13 L9.500 17.5 L19 7",
        Icon::Warning => "M12 4 L21 20 L3 20 L12 4 M12 10 L12 14.500 M12 17.4 L12 17.5",
        Icon::Close => "M6.500 6.500 L17.500 17.500 M17.500 6.500 L6.500 17.500",
        Icon::Fill => "M5 5 L19 5 L19 19 L5 19 L5 5",
        Icon::Reset => {
            "M5 5 L5 10 L10 10 M5 10 L7 7 L10 5.2 L13.500 5 L17 6.700 L19.300 10 L19.300 14 L17 17.300 L13.500 19 L9.500 18.700 L6.500 16.500"
        }
        Icon::Eye => {
            "M3 12 L6 8.500 L9 6.800 L12 6.300 L15 6.800 L18 8.500 L21 12 L18 15.500 L15 17.200 L12 17.700 L9 17.200 L6 15.500 L3 12 O12 12 2.600"
        }
        Icon::EyeOff => {
            "M3 12 L6 8.500 L9 6.800 L12 6.300 L15 6.800 L18 8.500 L21 12 L18 15.500 L15 17.200 L12 17.700 L9 17.200 L6 15.500 L3 12 M5 19 L19 5"
        }
        Icon::Printer => {
            "M5 4 L19 4 L19 20 L5 20 L5 4 M8 8 L16 8 M12 8 L12 12 M8 16.500 L16 16.500"
        }
        Icon::Layers => {
            "M12 3 L21 7.500 L12 12 L3 7.500 L12 3 M3 12 L12 16.500 L21 12 M3 16.500 L12 21 L21 16.500"
        }
        Icon::Save => "M12 4 L12 15 M7.500 10.500 L12 15 L16.500 10.500 M4 20 L20 20",
    }
}

/// Die Striche eines Symbols, je vier Zahlen: von x, y nach x, y.
pub fn strokes(icon: Icon) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    let mut last = [0.0f32; 2];
    let mut words = path(icon).split_whitespace();
    while let Some(word) = words.next() {
        let (kind, x) = word.split_at(1);
        let x: f32 = x.parse().unwrap_or(0.0);
        let mut next = || {
            words
                .next()
                .and_then(|w| w.parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        let y = next();
        match kind {
            "O" => {
                let r = next();
                let p = |i: i32| {
                    let a = i as f32 / 20.0 * std::f32::consts::TAU;
                    [x + r * a.cos(), y + r * a.sin()]
                };
                out.extend((0..20).map(|i| [p(i)[0], p(i)[1], p(i + 1)[0], p(i + 1)[1]]));
            }
            "L" => {
                out.push([last[0], last[1], x, y]);
                last = [x, y];
            }
            _ => last = [x, y],
        }
    }
    out
}
