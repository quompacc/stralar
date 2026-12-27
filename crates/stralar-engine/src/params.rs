use crate::job::Job;
use stralar_core::{Adhesion, Brim, Params, Pattern, Scarf, Seam, SeamAt, Support, SupportKind};
use stralar_data::Place::{self, Process};

/// Luft zwischen zwei gespannten Bahnen. Sie sind rund und sollen einander nicht verdrängen.
const THREAD_GAP: f64 = 0.05;

/// Bis zu so vielen Bahnen nebeneinander lohnt sich das Füllen längs.
const NARROW: f64 = 8.0;

/// Rechnet Bahnbreiten in Bahnabstände um.
///
/// Eine Bahn hat runde Seiten und füllt ihr Rechteck nicht aus. Damit zwischen zwei Bahnen
/// nichts frei bleibt, liegen sie enger, als sie breit sind. Der äußere Rand rückt so
/// weit nach innen, dass die Außenwand genau am Maß des Teils endet.
///
/// Volle Schichten über Füllung werden gespannt, so dick wie die Düse. Zusätzliche volle
/// Schichten darunter braucht es dann nicht.
pub(crate) fn packed(mut p: Params, nozzle: f64) -> Params {
    let round = 1.0 - std::f64::consts::FRAC_PI_4;
    let (less, first) = (round * p.layer_height, round * p.first_layer_height);
    for w in [
        &mut p.line_width,
        &mut p.outer_wall_width,
        &mut p.inner_wall_width,
        &mut p.sparse_width,
        &mut p.solid_width,
        &mut p.top_width,
        &mut p.support_width,
    ] {
        *w = (*w - less).max(*w / 2.0);
    }
    p.first_layer_width = p.first_layer_width.map(|w| (w - first).max(w / 2.0));
    p.inner_bridge = nozzle + THREAD_GAP;
    p.narrow = NARROW * p.solid_width;
    p.under_ceiling = 0.0;
    p.outline -= less / 2.0;
    p.holes += less / 2.0;
    p
}

impl Job {
    /// Die Einstellungen in der Form, die der neue Kern versteht.
    ///
    /// Was er noch nicht kann, steht in `docs/KERN.md`.
    pub fn params(&self) -> Params {
        let s = &self.settings;
        let number = |key: &str| s.number(Process, key);
        let line_width = number("lineWidth");
        let width = |key: &str| match number(key) {
            w if w > 0.0 => w,
            _ => line_width,
        };
        let layer_height = number("layerHeight");
        // Eine Mindestdicke zählt mehr als die Zahl der Schichten
        let layers = |count: &str, thick: &str| {
            let by_thickness = (number(thick) / layer_height - 1e-9).ceil().max(0.0);
            number(count).max(by_thickness) as usize
        };
        let solid_width = width("internalSolidInfillLineWidth");
        let text = |key: &str| s.get(Process, key).as_str().unwrap_or("");
        let surface = |key: &str| match text(key) {
            "concentric" => Pattern::Concentric,
            "rectilinear" => Pattern::Lines,
            "monotonicline" => Pattern::Strokes,
            _ => Pattern::Monotonic,
        };
        let vase = s.is_on(Process, "spiralMode");
        let mirror = s.is_on(Process, "symmetricInfillYAxis");
        Params {
            layer_height,
            first_layer_height: number("firstLayerHeight"),
            line_width,
            outer_wall_width: width("outerWallLineWidth"),
            inner_wall_width: width("innerWallLineWidth"),
            sparse_width: width("sparseInfillLineWidth"),
            solid_width,
            top_width: match number("topSurfaceLineWidth") {
                w if w > 0.0 => w,
                _ => solid_width,
            },
            support_width: width("supportLineWidth"),
            first_layer_width: Some(number("initialLayerLineWidth")).filter(|w| *w > 0.0),
            walls: if vase {
                1
            } else {
                number("wallCount") as usize
            },
            adaptive_walls: text("wallGenerator") == "arachne",
            thin_walls: s.is_on(Process, "detectThinWall"),
            bottom_layers: if vase {
                0
            } else {
                layers("bottomSolidLayers", "bottomShellThickness")
            },
            top_layers: if vase {
                0
            } else {
                layers("topSolidLayers", "topShellThickness")
            },
            top_pattern: surface("topSurfacePattern"),
            bottom_pattern: surface("bottomSurfacePattern"),
            density: if vase { 0.0 } else { number("infillDensity") },
            pattern: match text("sparseInfillPattern") {
                "line" | "zigzag" | "rectilinear" => Pattern::Lines,
                "triangle" | "triangles" => Pattern::Triangles,
                "honeycomb" => Pattern::Honeycomb,
                "gyroid" => Pattern::Gyroid,
                _ => Pattern::Grid,
            },
            angle: number("infillAngle"),
            solid_angle: number("solidInfillAngle"),
            alternate: if s.is_on(Process, "alternateInfillAngles") {
                number("alternateInfillAngleStep")
            } else {
                0.0
            },
            mirror,
            turn: number("infillRotateStep"),
            shift: number("infillShiftStep"),
            overlap: number("infillWallOverlap"),
            smallest_sparse: number("minimumSparseInfillArea"),
            under_ceiling: if vase {
                0.0
            } else {
                number("internalBridgeSupportThickness")
            },
            longest_bridge: number("maxBridgeLength"),
            outline: number("xyContourCompensation"),
            holes: number("xyHoleCompensation"),
            elephant_foot: number("elefantFootCompensation"),
            resolution: number("resolution"),
            support: self.support(),
            adhesion: self.adhesion(),
            seam: self.seam(),
            infill_first: text("wallInfillOrder").starts_with("infill"),
            avoid_walls: s.is_on(Process, "reduceCrossingWall"),
            longest_detour: number("maxTravelDetourDistance"),
            ..Params::default()
        }
    }

    fn adhesion(&self) -> Adhesion {
        let s = &self.settings;
        let number = |key: &str| s.number(Process, key);
        let count = |key: &str| number(key) as usize;
        let shield = s.get(Process, "draftShield").as_str().unwrap_or("");
        Adhesion {
            brim: match s.get(Process, "brimType").as_str() {
                Some("ears") => Brim::Ears,
                Some("outer_only") => Brim::Outside,
                _ => Brim::Both,
            },
            brim_width: number("brimWidth"),
            brim_gap: number("brimObjectGap"),
            ear_angle: number("brimEarsMaxAngle"),
            ear_reach: number("brimEarsDetectionLength").max(0.1),
            // Ein Windschutz ist eine Umrandung, die mindestens eine Linie hat
            skirt_loops: match shield {
                "limited" | "enabled" => count("skirtLoops").max(1),
                _ => count("skirtLoops"),
            },
            skirt_layers: match shield {
                "enabled" => usize::MAX,
                _ => count("skirtHeight"),
            },
            skirt_gap: number("skirtDistance"),
            raft: count("raftLayers"),
        }
    }

    fn seam(&self) -> Seam {
        let s = &self.settings;
        let number = |key: &str| s.number(Process, key);
        let slope = s.get(Process, "seamSlopeType").as_str().unwrap_or("none");
        Seam {
            at: match s.get(Process, "seamPosition").as_str() {
                Some("nearest") => SeamAt::Nearest,
                Some("sharpest") => SeamAt::Sharpest,
                Some("back") => SeamAt::Back,
                Some("random") => SeamAt::Random,
                _ => SeamAt::Aligned,
            },
            off_overhangs: s.is_on(Process, "seamPlacementAwayFromOverhangs"),
            scarf: (slope != "none").then(|| Scarf {
                outer_only: slope == "external",
                from: number("seamSlopeStartHeight").clamp(0.0, 1.0),
                length: number("seamSlopeMinLength"),
                angle: number("scarfAngleThreshold"),
            }),
        }
    }

    fn support(&self) -> Option<Support> {
        let s = &self.settings;
        let number = |key: &str| s.number(Place::Support, key);
        s.is_on(Place::Support, "enabled").then(|| Support {
            kind: match s.get(Place::Support, "type").as_str() {
                Some("tree") => SupportKind::Tree,
                _ => SupportKind::Column,
            },
            from_angle: number("thresholdAngle"),
            plate_only: s.is_on(Place::Support, "supportOnBuildPlateOnly"),
            skip_bridges: s.is_on(Place::Support, "bridgeNoSupport"),
            longest_bridge: s.number(Process, "maxBridgeLength"),
            grow: number("expansion"),
            density: number("density"),
            roof: number("interfaceTopLayers") as usize,
            floor: number("interfaceBottomLayers") as usize,
            roof_spacing: number("interfaceSpacing"),
            branch_angle: number("treeSupportBranchAngle"),
            branch: number("treeSupportBranchDiameter"),
            walls: number("treeSupportWallCount") as usize,
            ..Support::default()
        })
    }
}
