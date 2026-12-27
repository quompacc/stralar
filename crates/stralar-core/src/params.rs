use crate::support::Support;
use crate::walls::Shell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Lines,
    Grid,
    Triangles,
    Honeycomb,
    Gyroid,
    Concentric,
}

/// Maße und Vorgaben für die Bahnen. Längen in Millimetern, Winkel in Grad.
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    pub layer_height: f64,
    pub first_layer_height: f64,
    /// Grundbreite, gilt für alles ohne eigene Angabe.
    pub line_width: f64,
    pub outer_wall_width: f64,
    pub inner_wall_width: f64,
    pub sparse_width: f64,
    pub solid_width: f64,
    pub top_width: f64,
    /// Ersetzt in der ersten Schicht alle Breiten.
    pub first_layer_width: Option<f64>,

    pub walls: usize,
    /// Wände passen ihre Breite an schmale Stellen an.
    pub adaptive_walls: bool,
    /// Auch Lücken behalten, die schmaler sind als eine Bahn.
    pub thin_walls: bool,
    pub bottom_layers: usize,
    pub top_layers: usize,
    pub top_pattern: Pattern,
    pub bottom_pattern: Pattern,

    /// Anteil der gefüllten Fläche, 0 bis 1.
    pub density: f64,
    pub pattern: Pattern,
    pub angle: f64,
    pub solid_angle: f64,
    /// Drehung jeder zweiten Schicht.
    pub alternate: f64,
    /// Jede zweite Schicht spiegeln statt drehen.
    pub mirror: bool,
    /// Zusätzliche Drehung je Schicht.
    pub turn: f64,
    /// Versatz je Schicht, in Bahnbreiten.
    pub shift: f64,
    /// So weit reicht die Füllung in die Wand, in Bahnbreiten.
    pub overlap: f64,
    /// Kleinere Füllflächen werden voll gedruckt, in mm².
    pub smallest_sparse: f64,
    /// Volle Schichten unter Decken, die auf Füllung liegen.
    pub under_ceiling: f64,
    /// Längere Brücken gelten als normale Fläche, 0 ohne Grenze.
    pub longest_bridge: f64,

    pub outline: f64,
    pub holes: f64,
    /// Einzug der ersten Schicht.
    pub elephant_foot: f64,
    /// Kleinstes Detail der Umrisse.
    pub resolution: f64,
    pub support: Option<Support>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            layer_height: 0.2,
            first_layer_height: 0.2,
            line_width: 0.4,
            outer_wall_width: 0.4,
            inner_wall_width: 0.4,
            sparse_width: 0.4,
            solid_width: 0.4,
            top_width: 0.4,
            first_layer_width: None,
            walls: 2,
            adaptive_walls: true,
            thin_walls: false,
            bottom_layers: 4,
            top_layers: 4,
            top_pattern: Pattern::Lines,
            bottom_pattern: Pattern::Lines,
            density: 0.2,
            pattern: Pattern::Grid,
            angle: 45.0,
            solid_angle: 45.0,
            alternate: 90.0,
            mirror: false,
            turn: 0.0,
            shift: 0.0,
            overlap: 0.15,
            smallest_sparse: 0.0,
            under_ceiling: 0.0,
            longest_bridge: 0.0,
            outline: 0.0,
            holes: 0.0,
            elephant_foot: 0.0,
            resolution: 0.0,
            support: None,
        }
    }
}

impl Params {
    /// Winkel der Füllung in dieser Schicht, 0 bis 180.
    pub fn angle_in(&self, base: f64, layer: usize) -> f64 {
        let odd = layer % 2 == 1;
        let a = match (odd, self.mirror) {
            (true, true) => -base,
            (true, false) => base + self.alternate,
            _ => base,
        };
        (a + self.turn * layer as f64).rem_euclid(180.0)
    }

    /// Maße der Wände. In der ersten Schicht können sie breiter sein.
    pub fn shell(&self, first: bool) -> Shell {
        let width = |w: f64| self.first_layer_width.filter(|_| first).unwrap_or(w);
        Shell {
            count: self.walls,
            outer: width(self.outer_wall_width),
            inner: width(self.inner_wall_width),
            overlap: self.line_width * self.overlap,
        }
    }
}
