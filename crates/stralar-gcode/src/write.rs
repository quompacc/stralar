//! Schreibt Bewegungen als G-Code. Filament wird immer als Einzelmenge angegeben (M83).

use crate::arcs::Piece;
use crate::read::Kind;
use std::fmt::Write;

/// Eine Bewegung, wie sie der Drucker bekommt. Längen in Millimetern, Tempo in mm/s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Act {
    pub to: [f64; 3],
    /// Filament, negativ beim Zurückziehen.
    pub e: f64,
    pub speed: f64,
    /// Beschleunigung in mm/s².
    pub accel: f64,
    pub kind: Kind,
    /// Bauteillüfter, 0 bis 1.
    pub fan: f64,
}

/// Merkt sich, was der Drucker schon weiß, und schreibt nur, was sich ändert.
#[derive(Debug, Default)]
pub struct Writer {
    text: String,
    at: Option<[f64; 3]>,
    feed: f64,
    accel: f64,
    fan: Option<u8>,
    kind: Option<Kind>,
    /// Beim Runden verlorenes Filament. Kommt bei der nächsten Bahn dazu.
    owed: f64,
}

impl Writer {
    /// Übernimmt Zeilen unverändert.
    pub fn raw(&mut self, text: &str) {
        self.text.push_str(text);
        if !text.is_empty() && !text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    /// Nach einem fremden Ablauf ist unbekannt, wo die Düse steht und was eingestellt ist.
    pub fn forget(&mut self) {
        *self = Self {
            text: std::mem::take(&mut self.text),
            ..Self::default()
        };
    }

    pub fn piece(&mut self, p: &Piece) {
        match p {
            Piece::Line(a) => self.act(a),
            Piece::Arc {
                act,
                centre,
                clockwise,
            } => self.write(act, Some((*centre, *clockwise))),
        }
    }

    pub fn act(&mut self, a: &Act) {
        self.write(a, None);
    }

    fn write(&mut self, a: &Act, arc: Option<([f64; 2], bool)>) {
        let fan = (a.fan.clamp(0.0, 1.0) * 255.0).round() as u8;
        if self.fan != Some(fan) {
            self.fan = Some(fan);
            self.raw(&format!("M106 S{fan}"));
        }
        // Ohne P oder T: Diese Form verstehen alle Bambu-Drucker
        if a.accel > 0.0 && (a.accel - self.accel).abs() > 0.5 {
            self.accel = a.accel;
            self.raw(&format!("M204 S{:.0}", a.accel));
        }
        if a.kind != Kind::Travel && self.kind != Some(a.kind) {
            self.kind = Some(a.kind);
            self.raw(&format!(";TYPE:{}", a.kind.label()));
        }
        let to = a.to.map(|v| (v * 1000.0).round() / 1000.0);
        let e = ((a.e + self.owed) * 1e5).round() / 1e5;
        self.owed += a.e - e;
        let mut line = String::from(match arc {
            None => "G1",
            Some((_, true)) => "G2",
            Some((_, false)) => "G3",
        });
        for (i, letter) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            // Ein Bogen braucht X und Y, auch wenn sich eins davon nicht ändert
            let always = arc.is_some() && i < 2;
            if always || self.at.is_none_or(|at| at[i] != to[i]) {
                let _ = write!(line, " {letter}{}", short(to[i], 3));
            }
        }
        if let Some((centre, _)) = arc {
            for (i, letter) in ['I', 'J'].into_iter().enumerate() {
                // Ohne I oder J fährt der X1 Carbon statt des Bogens gerade durch
                let _ = write!(line, " {letter}{}", short(centre[i], 3));
            }
        }
        if e != 0.0 {
            let _ = write!(line, " E{}", short(e, 5));
        }
        if line.len() == 2 {
            return;
        }
        let feed = (a.speed * 60.0).round();
        if feed != self.feed {
            self.feed = feed;
            let _ = write!(line, " F{feed}");
        }
        self.at = Some(to);
        self.raw(&line);
    }

    pub fn finish(self) -> String {
        self.text
    }
}

/// Eine Zahl ohne überflüssige Nullen.
fn short(v: f64, digits: usize) -> String {
    let text = format!("{v:.digits$}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(to: [f64; 3], e: f64) -> Act {
        Act {
            to,
            e,
            speed: 50.0,
            accel: 5000.0,
            kind: Kind::OuterWall,
            fan: 0.5,
        }
    }

    #[test]
    fn only_changes_are_written() {
        let mut w = Writer::default();
        w.act(&act([1.0, 2.0, 0.2], 0.0));
        w.act(&act([1.5, 2.0, 0.2], 0.1));
        w.act(&act([1.5, 2.0, 0.2], 0.0));
        w.act(&act([1.5, 0.0, 0.2], 0.25));
        assert_eq!(
            w.finish(),
            "M106 S128\nM204 S5000\n;TYPE:WALL_OUTER\nG1 X1 Y2 Z0.2 F3000\nG1 X1.5 E0.1\nG1 Y0 E0.25\n"
        );
    }

    #[test]
    fn rounding_loses_no_filament() {
        let mut w = Writer::default();
        for i in 0..3000 {
            w.act(&act([f64::from(i), 0.0, 0.2], 0.000_004));
        }
        let sum: f64 = w
            .finish()
            .lines()
            .filter_map(|l| l.split(" E").nth(1)?.split(' ').next()?.parse::<f64>().ok())
            .sum();
        assert!((sum - 0.012).abs() < 2e-5, "{sum}");
    }
}
