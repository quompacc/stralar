/// Was eine Bahn druckt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    OuterWall,
    InnerWall,
    Infill,
    Solid,
    Bridge,
    Support,
    Interface,
    Skirt,
    Tower,
    Travel,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::OuterWall,
        Kind::InnerWall,
        Kind::Infill,
        Kind::Solid,
        Kind::Bridge,
        Kind::Support,
        Kind::Interface,
        Kind::Skirt,
        Kind::Tower,
        Kind::Travel,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::OuterWall => "Außenwand",
            Kind::InnerWall => "Innenwand",
            Kind::Infill => "Füllung",
            Kind::Solid => "Volle Flächen",
            Kind::Bridge => "Brücken",
            Kind::Support => "Stützen",
            Kind::Interface => "Trennschicht",
            Kind::Skirt => "Rand",
            Kind::Tower => "Reinigungsturm",
            Kind::Travel => "Leerfahrten",
        }
    }

    /// Die Beschriftung in der Datei, das Gegenstück zu `from_label`.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::OuterWall => "WALL_OUTER",
            Kind::InnerWall => "WALL_INNER",
            Kind::Infill => "INFILL",
            Kind::Solid | Kind::Travel => "SOLID_INFILL",
            Kind::Bridge => "BRIDGE",
            Kind::Support => "SUPPORT",
            Kind::Interface => "SUPPORT_INTERFACE",
            Kind::Skirt => "SKIRT",
            Kind::Tower => "PRIME_TOWER",
        }
    }

    fn from_label(label: &str) -> Kind {
        match label {
            "WALL_OUTER" => Kind::OuterWall,
            "WALL_INNER" | "GAP_FILL" => Kind::InnerWall,
            "INFILL" | "SKIN_TRANSITION" => Kind::Infill,
            "BRIDGE" => Kind::Bridge,
            "SUPPORT" => Kind::Support,
            "SUPPORT_INTERFACE" => Kind::Interface,
            "SKIRT" => Kind::Skirt,
            l if l.starts_with("PRIME_TOWER") => Kind::Tower,
            _ => Kind::Solid,
        }
    }
}

/// Eine Fahrt des Druckkopfs, mit oder ohne Material.
#[derive(Debug, Clone, Copy)]
pub struct Move {
    pub from: [f32; 3],
    pub to: [f32; 3],
    /// Vorgeschobenes Filament in Millimetern, negativ beim Zurückziehen.
    pub extruded: f32,
    /// Dauer in Sekunden. Erst [`crate::time`] rechnet Anfahren und Bremsen ein.
    pub seconds: f32,
    /// Verlangtes Tempo in mm/s.
    pub speed: f32,
    /// Beschleunigung in mm/s², 0 wenn nichts eingestellt ist.
    pub accel: f32,
    pub kind: Kind,
    pub tool: u8,
    /// Zeile im G-Code, ab 0.
    pub line: u32,
}

impl Move {
    pub fn length(&self) -> f32 {
        let d: [f32; 3] = std::array::from_fn(|i| self.to[i] - self.from[i]);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }

    pub fn length_xy(&self) -> f32 {
        (self.to[0] - self.from[0]).hypot(self.to[1] - self.from[1])
    }

    pub fn prints(&self) -> bool {
        self.extruded > 0.0 && self.length_xy() > 1e-4
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Layer {
    /// Höhe der Düse beim Drucken.
    pub z: f32,
    /// Höhe der Schicht selbst.
    pub height: f32,
    /// Erste Fahrt der Schicht; die letzte liegt vor der nächsten Schicht.
    pub first: usize,
}

#[derive(Debug, Default)]
pub struct Program {
    pub moves: Vec<Move>,
    pub layers: Vec<Layer>,
    /// Fahrten von der ersten Schicht bis zur letzten druckenden Fahrt. Davor
    /// und danach laufen die Abläufe des Druckers.
    pub body: std::ops::Range<usize>,
    /// Temperaturen: Zeile, Düse oder Bett, Grad.
    pub heats: Vec<(u32, bool, f32)>,
    /// Zeilen mit `G28`.
    pub homes: Vec<u32>,
    /// Materialwechsel, auch die in den Abläufen am Anfang und Ende.
    pub changes: Vec<Change>,
}

/// Ein Materialwechsel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// Zeile mit `T`.
    pub line: u32,
    pub tool: u8,
    /// Zeilen, zwischen denen der Drucker den Wechsel ausführt (`M620` und `M621`).
    /// Ohne diesen Rahmen schneidet und spült er nicht.
    pub frame: Option<(u32, u32)>,
}

impl Program {
    /// Die Fahrten einer Schicht.
    pub fn layer_moves(&self, layer: usize) -> std::ops::Range<usize> {
        let first = self.layers[layer].first;
        let end = self
            .layers
            .get(layer + 1)
            .map_or(self.body.end, |l| l.first);
        first..end.max(first)
    }
}

struct Head {
    at: [f32; 3],
    e: f32,
    feed: f32,
    absolute: bool,
    absolute_e: bool,
    /// Beim Drucken und bei Leerfahrten.
    accel: [f32; 2],
}

/// Liest ein ganzes Programm. Unbekannte Befehle werden übergangen.
pub fn read(text: &str) -> Program {
    let mut p = Program::default();
    let mut h = Head {
        at: [0.0; 3],
        e: 0.0,
        feed: 1500.0,
        absolute: true,
        absolute_e: true,
        accel: [0.0; 2],
    };
    let (mut kind, mut tool) = (Kind::Solid, 0u8);
    let mut started = false;
    // Zeile und Material eines angefangenen Wechsels
    let mut frame: Option<(u32, u8)> = None;
    for (n, raw) in text.lines().enumerate() {
        let n = n as u32;
        let line = raw.trim_start();
        if let Some(comment) = line.strip_prefix(';') {
            if let Some(label) = comment.strip_prefix("TYPE:") {
                kind = Kind::from_label(label.trim());
            } else if comment.starts_with("LAYER:") {
                if !started {
                    p.body.start = p.moves.len();
                    started = true;
                }
                p.layers.push(Layer {
                    z: 0.0,
                    height: 0.0,
                    first: p.moves.len(),
                });
            }
            continue;
        }
        let code = line.split(';').next().unwrap_or("");
        let mut words = code.split_whitespace();
        let Some(command) = words.next() else {
            continue;
        };
        let value = |letter: char| {
            code.split_whitespace()
                .skip(1)
                .find_map(|w| w.strip_prefix(letter))
                .and_then(|v| v.parse::<f32>().ok())
        };
        match command {
            "G0" | "G1" | "G2" | "G3" => {
                if let Some(f) = value('F').filter(|f| *f > 0.0) {
                    h.feed = f;
                }
                let from = h.at;
                for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = value(letter) {
                        h.at[i] = if h.absolute { v } else { h.at[i] + v };
                    }
                }
                let mut extruded = 0.0;
                if let Some(v) = value('E') {
                    extruded = if h.absolute_e { v - h.e } else { v };
                    h.e = if h.absolute_e { v } else { h.e + v };
                }
                let mut add = |from: [f32; 3], to: [f32; 3], extruded: f32, length: f32| {
                    p.moves.push(Move {
                        from,
                        to,
                        extruded,
                        seconds: length.max(if from == to { extruded.abs() } else { 0.0 }) * 60.0
                            / h.feed,
                        speed: h.feed / 60.0,
                        accel: h.accel[usize::from(extruded <= 0.0)],
                        kind: if extruded > 0.0 && from != to {
                            kind
                        } else {
                            Kind::Travel
                        },
                        tool,
                        line: n,
                    });
                };
                if matches!(command, "G2" | "G3") {
                    let centre = [
                        from[0] + value('I').unwrap_or(0.0),
                        from[1] + value('J').unwrap_or(0.0),
                    ];
                    let points = arc(from, h.at, centre, command == "G2");
                    let part = extruded / points.len() as f32;
                    let mut last = from;
                    for q in points {
                        let length = (q[0] - last[0]).hypot(q[1] - last[1]);
                        add(last, q, part, length);
                        last = q;
                    }
                } else {
                    let to = h.at;
                    let d: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
                    add(
                        from,
                        to,
                        extruded,
                        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(),
                    );
                }
            }
            // Warten zählt als Fahrt ohne Weg
            "G4" | "M400" | "SYNC" => {
                let s = value(if command == "SYNC" { 'T' } else { 'S' }).unwrap_or(0.0)
                    + value('P').unwrap_or(0.0) / 1000.0;
                p.moves.push(Move {
                    from: h.at,
                    to: h.at,
                    extruded: 0.0,
                    seconds: s,
                    speed: 0.0,
                    accel: 0.0,
                    kind: Kind::Travel,
                    tool,
                    line: n,
                });
            }
            // Das Makro sucht den Nullpunkt. Täte es das nicht, führe Klipper gar nicht erst los
            "PRINT_START" => p.homes.push(n),
            "G28" => {
                p.homes.push(n);
                if code.split_whitespace().count() == 1 {
                    h.at = [0.0; 3];
                }
            }
            "G90" => (h.absolute, h.absolute_e) = (true, h.absolute_e),
            "G91" => h.absolute = false,
            "M82" => h.absolute_e = true,
            "M83" => h.absolute_e = false,
            "M204" => {
                for (letter, which) in [('S', 0..2), ('P', 0..1), ('T', 1..2)] {
                    if let Some(a) = value(letter) {
                        h.accel[which].fill(a);
                    }
                }
            }
            "G92" => {
                if let Some(v) = value('E') {
                    h.e = v;
                }
                for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = value(letter) {
                        h.at[i] = v;
                    }
                }
            }
            "M104" | "M109" => p.heats.extend(value('S').map(|s| (n, false, s))),
            "M140" | "M190" => p.heats.extend(value('S').map(|s| (n, true, s))),
            c if c.len() > 1 && c.starts_with('T') => {
                if let Ok(t) = c[1..].parse::<u8>().map(|t| t.min(15))
                    && c.len() <= 3
                {
                    tool = t;
                    p.changes.push(Change {
                        line: n,
                        tool,
                        frame: None,
                    });
                }
            }
            "M620" => frame = switched(code).map(|t| (n, t)),
            "M621" => {
                let whole = frame.take().filter(|f| switched(code) == Some(f.1));
                // Am Anfang ist das Material schon da, dann steht kein `T` dazwischen
                if let Some((_, to)) = whole {
                    tool = to;
                }
                if let Some(((from, to), c)) = whole.zip(p.changes.last_mut())
                    && c.line > from
                    && c.tool == to
                {
                    c.frame = Some((from, n));
                }
            }
            _ => {}
        }
    }
    finish(&mut p, started);
    p
}

/// Das Material in `M620 S1A`.
fn switched(code: &str) -> Option<u8> {
    let word = code.split_whitespace().find_map(|w| w.strip_prefix('S'))?;
    word.strip_suffix('A')?.parse().ok()
}

/// Bestimmt das Ende des Drucks und die Höhe der Schichten.
fn finish(p: &mut Program, started: bool) {
    if !started {
        p.body = 0..0;
        return;
    }
    let last = p.moves[p.body.start..]
        .iter()
        .rposition(Move::prints)
        .map_or(0, |i| i + 1);
    p.body.end = p.body.start + last;
    let mut below = 0.0;
    for i in 0..p.layers.len() {
        let range = p.layer_moves(i);
        let z = p.moves[range].iter().find(|m| m.prints()).map(|m| m.to[2]);
        let z = z.unwrap_or(below);
        // Beim Drucken Teil für Teil fängt das nächste wieder unten an
        if z < below {
            below = 0.0;
        }
        p.layers[i].z = z;
        p.layers[i].height = z - below;
        below = z;
    }
    // Eine Schicht ohne Material ist keine
    p.layers.retain(|l| l.height > 1e-4);
}

fn arc(from: [f32; 3], to: [f32; 3], c: [f32; 2], clockwise: bool) -> Vec<[f32; 3]> {
    let radius = (from[0] - c[0]).hypot(from[1] - c[1]);
    let start = (from[1] - c[1]).atan2(from[0] - c[0]);
    let mut sweep = (to[1] - c[1]).atan2(to[0] - c[0]) - start;
    let turn = std::f32::consts::TAU;
    if clockwise && sweep >= -1e-5 {
        sweep -= turn;
    } else if !clockwise && sweep <= 1e-5 {
        sweep += turn;
    }
    let steps = ((sweep.abs() * radius / 0.5).ceil() as usize).clamp(2, 180);
    (1..=steps)
        .map(|i| {
            if i == steps {
                return to;
            }
            let t = i as f32 / steps as f32;
            let a = start + sweep * t;
            [
                c[0] + radius * a.cos(),
                c[1] + radius * a.sin(),
                from[2] + (to[2] - from[2]) * t,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: &str = "G28\nM83\nG1 X5 E3 F600\nM82\nG92 E0\n;LAYER:0\nG1 Z0.2 F600\n;TYPE:WALL_OUTER\nG0 X10 Y10 F6000\nG1 X20 Y10 E1 F600\n;LAYER:1\nG1 Z0.4\n;TYPE:SUPPORT\nG1 X20 Y20 E2\nG1 E1.2\nG91\nG1 Z10\nG90\nG0 X0 Y0\n";

    #[test]
    fn reads_layers_kinds_and_modes() {
        let p = read(SMALL);
        assert_eq!(p.layers.len(), 2);
        assert!((p.layers[1].z - 0.4).abs() < 1e-6 && (p.layers[1].height - 0.2).abs() < 1e-6);
        let printing: Vec<_> = p.moves[p.body.clone()]
            .iter()
            .filter(|m| m.prints())
            .collect();
        assert_eq!(printing.len(), 2);
        assert_eq!(
            (printing[0].kind, printing[1].kind),
            (Kind::OuterWall, Kind::Support)
        );
        assert!((printing[1].extruded - 1.0).abs() < 1e-6);
        assert!((printing[0].seconds - 1.0).abs() < 1e-4);
        // Der Ablauf danach zählt nicht zum Druck, seine Höhe wird aber verfolgt
        assert!(p.moves.last().unwrap().to[2] > 10.0);
        assert!(p.body.end < p.moves.len());
    }

    #[test]
    fn an_arc_ends_exactly_where_it_should() {
        let p = read(";LAYER:0\nG1 X10 Y0 Z0.2 F600\n;TYPE:WALL_OUTER\nG3 X-10 Y0 I-10 J0 E5\n");
        let last = p.moves.last().unwrap();
        assert_eq!(last.to, [-10.0, 0.0, 0.2]);
        assert!(p.moves.iter().any(|m| m.to[1] > 9.9));
        let sum: f32 = p.moves.iter().map(|m| m.extruded).sum();
        assert!((sum - 5.0).abs() < 1e-3);
    }
}
