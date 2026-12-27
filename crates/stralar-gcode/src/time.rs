//! Rechnet die Druckzeit so, wie der Drucker fährt: mit Anfahren, Bremsen und Ecken.

use crate::read::Program;
use crate::write::Act;

/// Grenzen des Druckers, jeweils für die Ebene, die Höhe und das Filament.
/// Tempo in mm/s, Beschleunigung in mm/s².
#[derive(Debug, Clone, Copy)]
pub struct Machine {
    pub speed: [f64; 3],
    pub accel: [f64; 3],
    /// Tempo, um das sich eine Achse ohne Bremsen ändern darf.
    pub jerk: [f64; 3],
    /// So lange dauert es, ein Material heraus- und das nächste hineinzufahren, in Sekunden.
    pub change: f64,
}

/// Achse zu Grenze: X und Y teilen sich eine.
const LIMIT: [usize; 4] = [0, 0, 1, 2];

struct Block {
    length: f64,
    /// Anteil jeder Achse am Weg.
    along: [f64; 4],
    top: f64,
    accel: f64,
    /// Tempo am Anfang.
    enter: f64,
    /// Setzt einen Bogen fort, der nur zum Lesen zerlegt ist.
    smooth: bool,
}

impl Block {
    /// `None`, wenn sich nichts bewegt. `accel` 0 heißt: so schnell der Drucker kann.
    fn new([x, y, z]: [f64; 3], e: f64, speed: f64, accel: f64, k: &Machine) -> Option<Self> {
        let way = (x * x + y * y + z * z).sqrt();
        let length = if way > 1e-6 { way } else { e.abs() };
        if length < 1e-6 || speed <= 0.0 {
            return None;
        }
        let along = [x, y, z, e].map(|v| v / length);
        let flat = x.hypot(y) / length;
        let mut top = speed;
        let mut accel = if accel > 0.0 { accel } else { k.accel[0] };
        for (share, i) in [(flat, 0), (along[2].abs(), 1), (along[3].abs(), 2)] {
            if share > 1e-9 {
                top = top.min(k.speed[i] / share);
                accel = accel.min(k.accel[i] / share);
            }
        }
        Some(Self {
            length,
            along,
            top,
            accel,
            enter: 0.0,
            smooth: false,
        })
    }

    /// Schnellster Übergang vom Block davor.
    fn corner(&self, before: &Block, k: &Machine) -> f64 {
        let v = self.top.min(before.top);
        if self.smooth {
            return v;
        }
        let mut share: f64 = 1.0;
        for axis in 0..4 {
            let (a, b) = (before.along[axis] * v, self.along[axis] * v);
            // Kehrt eine Achse um, zählt wie in Marlin nur die schnellere Seite
            let change = if a * b < 0.0 {
                a.abs().max(b.abs())
            } else {
                (a - b).abs()
            };
            let jerk = k.jerk[LIMIT[axis]];
            if change > jerk {
                share = share.min(jerk / change);
            }
        }
        v * share
    }

    fn seconds(&self, leave: f64) -> f64 {
        let a = self.accel;
        // Höchstes Tempo, wenn der Weg zum Anfahren und Bremsen gerade reicht
        let peak = ((2.0 * a * self.length + self.enter.powi(2) + leave.powi(2)) / 2.0).sqrt();
        let v = peak.min(self.top).max(self.enter).max(leave);
        let ramps = (2.0 * v * v - self.enter.powi(2) - leave.powi(2)) / (2.0 * a);
        (2.0 * v - self.enter - leave) / a + (self.length - ramps).max(0.0) / v
    }
}

/// Legt das Tempo an allen Übergängen fest. Am Anfang und Ende steht die Düse.
fn join(blocks: &mut [Block], machine: &Machine) {
    for i in 1..blocks.len() {
        blocks[i].enter = blocks[i].corner(&blocks[i - 1], machine);
    }
    // Rückwärts: rechtzeitig bremsen. Vorwärts: nicht schneller, als das Anfahren erlaubt
    let mut leave = 0.0f64;
    for b in blocks.iter_mut().rev() {
        b.enter = b
            .enter
            .min((leave * leave + 2.0 * b.accel * b.length).sqrt());
        leave = b.enter;
    }
    for i in 1..blocks.len() {
        let b = &blocks[i - 1];
        let reach = (b.enter * b.enter + 2.0 * b.accel * b.length).sqrt();
        blocks[i].enter = blocks[i].enter.min(reach);
    }
}

fn durations(blocks: &[Block]) -> impl Iterator<Item = f64> {
    let leave = |n: usize| blocks.get(n + 1).map_or(0.0, |b| b.enter);
    blocks
        .iter()
        .enumerate()
        .map(move |(n, b)| b.seconds(leave(n)))
}

/// Trägt bei jeder Fahrt des Drucks die echte Dauer ein. Gibt die Summe zurück, ohne
/// die Abläufe davor und danach.
pub fn time(program: &mut Program, machine: &Machine) -> f64 {
    let moves = &mut program.moves[program.body.clone()];
    let mut places = Vec::with_capacity(moves.len());
    let mut blocks = Vec::with_capacity(moves.len());
    for (i, m) in moves.iter().enumerate() {
        let way = [0, 1, 2].map(|i| f64::from(m.to[i] - m.from[i]));
        let [e, speed, accel] = [m.extruded, m.speed, m.accel].map(f64::from);
        if let Some(mut b) = Block::new(way, e, speed, accel, machine) {
            b.smooth = i > 0 && moves[i - 1].line == m.line;
            places.push(i);
            blocks.push(b);
        }
    }
    join(&mut blocks, machine);
    for (i, s) in places.into_iter().zip(durations(&blocks)) {
        moves[i].seconds = s as f32;
    }
    // Den Wechsel selbst macht der Drucker, in der Datei steht dazu keine Bewegung
    for i in 1..moves.len() {
        if moves[i].tool != moves[i - 1].tool {
            moves[i].seconds += machine.change as f32;
        }
    }
    moves.iter().map(|m| f64::from(m.seconds)).sum()
}

/// Dauer von Bewegungen, die noch nicht geschrieben sind.
pub fn seconds(mut from: [f64; 3], acts: &[Act], machine: &Machine) -> f64 {
    let mut blocks: Vec<Block> = Vec::with_capacity(acts.len());
    for a in acts {
        let way = [0, 1, 2].map(|i| a.to[i] - from[i]);
        blocks.extend(Block::new(way, a.e, a.speed, a.accel, machine));
        from = a.to;
    }
    join(&mut blocks, machine);
    durations(&blocks).sum()
}

#[cfg(test)]
mod tests {
    use super::{Machine, time};
    use crate::read;

    const X1: Machine = Machine {
        speed: [500.0, 20.0, 30.0],
        accel: [20000.0, 500.0, 5000.0],
        jerk: [9.0, 3.0, 2.5],
        change: 57.0,
    };

    fn seconds(body: &str) -> f64 {
        let text = format!("G28\nM82\nG92 E0\n;LAYER:0\n{body}\n");
        time(&mut read(&text), &X1)
    }

    #[test]
    fn a_long_line_needs_its_ramps() {
        // 100 mm mit 100 mm/s und 1000 mm/s²: je 5 mm und 0,1 s an beiden Enden
        let s = seconds("M204 S1000\nG1 X100 E5 F6000");
        assert!((s - (90.0 / 100.0 + 0.2)).abs() < 1e-3, "{s}");
        // Zu kurz für volles Tempo
        let s = seconds("M204 S1000\nG1 X1 E0.05 F60000");
        assert!((s - 2.0 * (1.0f64 / 1000.0).sqrt()).abs() < 1e-3, "{s}");
    }

    #[test]
    fn straight_on_costs_nothing_but_a_corner_does() {
        let one = seconds("M204 S1000\nG1 X100 E5 F6000");
        let two = seconds("M204 S1000\nG1 X50 E2.5 F6000\nG1 X100 E5");
        let bent = seconds("M204 S1000\nG1 X50 E2.5 F6000\nG1 X50 Y50 E5");
        assert!((one - two).abs() < 1e-3);
        assert!(bent > one + 0.07, "{bent} {one}");
    }

    #[test]
    fn a_curve_is_no_row_of_corners() {
        // Halbkreis mit 10 mm Radius
        let s = seconds("G1 X20 E1 F6000\nM204 S10000\nG3 X0 Y0 I-10 J0 E2");
        assert!(s < 0.55, "{s}");
    }

    #[test]
    fn waiting_counts() {
        let s = seconds("G1 X10 E1 F600\nG4 P1500\nG1 X20 E2");
        assert!(s > 3.5 && s < 3.6, "{s}");
    }

    #[test]
    fn a_change_of_material_takes_its_time() {
        let s = seconds("G1 X10 E1 F600\nM620 S1A\nT1\nM621 S1A\nM400 S3\nG1 X20 E2");
        assert!(s > 62.0 && s < 62.1, "{s}");
    }

    #[test]
    fn height_and_filament_have_their_own_limits() {
        let up = seconds("G1 Z10 F60000\nG1 X1 E0.1");
        assert!(up > 0.5, "{up}");
        let pull = seconds("G1 E-0.8 F6000\nG1 X1 E0");
        assert!(pull > 0.8 / 30.0, "{pull}");
    }
}
