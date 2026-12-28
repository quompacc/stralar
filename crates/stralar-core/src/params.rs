use crate::adhesion::Adhesion;
use crate::fuzzy::Fuzzy;
use crate::iron::Iron;
use crate::marks::Marks;
use crate::order::Kind;
use crate::seam::Seam;
use crate::sparse::Zones;
use crate::support::Support;
use crate::tint::Tint;
use crate::tools::Tools;
use crate::tower::Tower;
use crate::walls::Shell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    /// Linien in beliebiger Reihenfolge.
    Lines,
    /// Linien, jede erst nach allen davor, am Rand verbunden.
    Monotonic,
    /// Wie `Monotonic`, aber jede Linie für sich.
    Strokes,
    Grid,
    Triangles,
    Honeycomb,
    Gyroid,
    /// Linien, die nach einigen Schichten fließend die Richtung wechseln.
    Crosshatch,
    Concentric,
}

/// Maße und Vorgaben für die Bahnen. Längen in Millimetern, Winkel in Grad.
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    /// Höhe einer normalen Schicht.
    pub layer_height: f64,
    pub first_layer_height: f64,
    /// Grundbreite, gilt für alles ohne eigene Angabe.
    pub line_width: f64,
    pub outer_wall_width: f64,
    pub inner_wall_width: f64,
    pub sparse_width: f64,
    pub solid_width: f64,
    pub top_width: f64,
    /// Breite der Stützen, auch für das Floß.
    pub support_width: f64,
    /// Ersetzt in der ersten Schicht alle Breiten.
    pub first_layer_width: Option<f64>,

    pub walls: usize,
    /// Wände passen ihre Breite an schmale Stellen an.
    pub adaptive_walls: bool,
    /// Auch Lücken behalten, die schmaler sind als eine Bahn.
    pub thin_walls: bool,
    /// Wo die Oberseite frei liegt, steht nur die Außenwand.
    pub one_wall_on_top: bool,
    /// Eine einzige Wand, die wie eine Schraube steigt. Braucht `walls` 1, keine Füllung,
    /// keine Decke und feste Wandbreite.
    pub vase: bool,
    pub fuzzy: Option<Fuzzy>,
    pub bottom_layers: usize,
    pub top_layers: usize,
    pub top_pattern: Pattern,
    pub bottom_pattern: Pattern,
    pub iron: Option<Iron>,

    /// Anteil der gefüllten Fläche, 0 bis 1.
    pub density: f64,
    pub pattern: Pattern,
    /// Ersetzt `density`, `pattern` und `sparse_width`.
    pub zones: Option<Zones>,
    /// Füllung mehrerer Schichten auf einmal, zusammen höchstens so hoch. 0 nie.
    pub combine: f64,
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
    /// Abstand der dicken Bahnen, die über Füllung gespannt werden, 0 ohne.
    pub inner_bridge: f64,
    /// Bis zu dieser Breite werden volle Flächen längs gefüllt, 0 nie.
    pub narrow: f64,
    /// Längere Brücken gelten als normale Fläche, 0 ohne Grenze.
    pub longest_bridge: f64,

    pub outline: f64,
    pub holes: f64,
    /// Zugabe zum Radius runder Löcher.
    pub round_holes: f64,
    /// Einzug der ersten Schicht.
    pub elephant_foot: f64,
    /// Kleinstes Detail der Umrisse.
    pub resolution: f64,
    /// Nachbarn in der Füllung werden an der Wand verbunden, wenn der Weg höchstens so
    /// viele Linienabstände lang ist.
    pub link: f64,
    pub support: Option<Support>,
    /// Bemalung je Schicht, leer ohne.
    pub marks: Vec<Marks>,
    /// Materialien der Außenflächen je Schicht, leer bei nur einem.
    pub tints: Vec<Tint>,
    pub adhesion: Adhesion,
    pub seam: Seam,
    pub tools: Tools,
    /// Reinigungsturm, wenn das Material wechselt.
    pub tower: Option<Tower>,
    /// Füllung vor den Wänden.
    pub infill_first: bool,
    /// Leerfahrten bleiben im Teil, wenn das geht.
    pub avoid_walls: bool,
    /// Längster Umweg dafür, 0 ohne Grenze.
    pub longest_detour: f64,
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
            support_width: 0.4,
            first_layer_width: None,
            walls: 2,
            adaptive_walls: true,
            thin_walls: false,
            one_wall_on_top: false,
            vase: false,
            fuzzy: None,
            bottom_layers: 4,
            top_layers: 4,
            top_pattern: Pattern::Monotonic,
            bottom_pattern: Pattern::Monotonic,
            iron: None,
            density: 0.2,
            pattern: Pattern::Grid,
            zones: None,
            combine: 0.0,
            angle: 45.0,
            solid_angle: 45.0,
            alternate: 90.0,
            mirror: false,
            turn: 0.0,
            shift: 0.0,
            overlap: 0.15,
            smallest_sparse: 0.0,
            inner_bridge: 0.0,
            narrow: 0.0,
            longest_bridge: 0.0,
            outline: 0.0,
            holes: 0.0,
            round_holes: 0.0,
            elephant_foot: 0.0,
            resolution: 0.0,
            link: 2.5,
            support: None,
            marks: Vec::new(),
            tints: Vec::new(),
            adhesion: Adhesion::default(),
            seam: Seam::default(),
            tools: Tools::default(),
            tower: None,
            infill_first: false,
            avoid_walls: false,
            longest_detour: 0.0,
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

    /// Breite einer Bahn. `layer` zählt vom Druckbett, mit Floß.
    pub fn width(&self, kind: Kind, layer: usize) -> f64 {
        let own = kind != Kind::Ironing;
        if let Some(w) = self.first_layer_width.filter(|_| own && layer == 0) {
            return w;
        }
        match kind {
            Kind::OuterWall => self.outer_wall_width,
            Kind::InnerWall => self.inner_wall_width,
            Kind::Sparse => self.sparse_width,
            Kind::Solid => self.solid_width,
            Kind::Top => self.top_width,
            Kind::Support | Kind::Interface => self.support_width,
            Kind::Ironing => self.iron.as_ref().map_or(self.top_width, |i| i.spacing),
            Kind::InnerBridge => self.inner_bridge,
            Kind::Bridge
            | Kind::Gap
            | Kind::Skirt
            | Kind::Brim
            | Kind::Tower
            | Kind::LooseTower => self.line_width,
        }
    }

    /// Maße der Wände. In der ersten Schicht können sie breiter sein.
    pub fn shell(&self, layer: usize) -> Shell {
        Shell {
            count: self.walls,
            outer: self.width(Kind::OuterWall, layer),
            inner: self.width(Kind::InnerWall, layer),
            overlap: self.line_width * self.overlap,
        }
    }
}
