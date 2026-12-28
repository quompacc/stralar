use crate::job::Job;
use crate::values::variant;
use stralar_core::{
    Adhesion, Brim, Fill, Fuzzy, Iron, IronAt, Params, Pattern, Region, Scarf, Seam, SeamAt,
    Support, SupportKind, Tools, Tower, Zone, Zones, fill,
};
use stralar_data::Place::{self, Process};

/// Luft zwischen zwei gespannten Bahnen. Sie sind rund und sollen einander nicht verdrängen.
const THREAD_GAP: f64 = 0.05;

/// Bis zu so vielen Bahnen nebeneinander lohnt sich das Füllen längs.
const NARROW: f64 = 8.0;

/// Reinigungsturm: Material je Wechsel in mm³ ohne eigene Angabe, schmalste Seite und Rand
/// in mm, Breite der Bahnen in Düsenbreiten.
const TOWER_PRIME: f64 = 45.0;
const TOWER_LEAST: f64 = 15.0;
const TOWER_BRIM: f64 = 3.0;
const TOWER_LINE: f64 = 1.25;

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
    for z in p.zones.iter_mut().flat_map(|z| [&mut z.skin, &mut z.core]) {
        z.width = (z.width - less).max(z.width / 2.0);
    }
    p.first_layer_width = p.first_layer_width.map(|w| (w - first).max(w / 2.0));
    p.inner_bridge = nozzle + THREAD_GAP;
    p.narrow = NARROW * p.solid_width;
    if let Some(t) = &mut p.tower {
        t.line -= less;
    }
    p.outline -= less / 2.0;
    p.holes += less / 2.0;
    p
}

/// Ein Muster der Füllung zum Zeigen: Bahnen in einem Quadrat mit `side` mm Kante.
pub fn pattern_lines(name: &str, side: f64) -> Vec<Vec<[f64; 2]>> {
    let square = Region::new([vec![[0.0, 0.0], [side, 0.0], [side, side], [0.0, side]]]);
    let pattern = sparse_pattern(name);
    let how = Fill {
        // Drei Richtungen teilen sich die Menge, mit wenig davon sähe man kein Dreieck
        density: if pattern == Pattern::Triangles {
            0.3
        } else {
            0.15
        },
        // In dieser Höhe wechselt das Wechselgitter gerade die Richtung
        z: 5.0,
        ..Fill::full(pattern, 0.45, 45.0)
    };
    fill(&square, &how)
}

fn sparse_pattern(name: &str) -> Pattern {
    match name {
        "line" | "zigzag" | "rectilinear" => Pattern::Lines,
        "triangle" | "triangles" => Pattern::Triangles,
        "honeycomb" => Pattern::Honeycomb,
        "gyroid" => Pattern::Gyroid,
        "crosshatch" => Pattern::Crosshatch,
        _ => Pattern::Grid,
    }
}

impl Job {
    /// Die Einstellungen in der Form, die der Kern versteht.
    pub(crate) fn params(&self) -> Params {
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
        // Eine Vase ist nur Boden und Wand
        let shaped = |on: bool| on && !vase;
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
            adaptive_walls: shaped(text("wallGenerator") == "arachne"),
            thin_walls: s.is_on(Process, "detectThinWall"),
            one_wall_on_top: shaped(s.is_on(Process, "onlyOneWallTop")),
            vase,
            fuzzy: self.fuzzy(),
            bottom_layers: layers("bottomSolidLayers", "bottomShellThickness"),
            top_layers: if vase {
                0
            } else {
                layers("topSolidLayers", "topShellThickness")
            },
            top_pattern: surface("topSurfacePattern"),
            bottom_pattern: surface("bottomSurfacePattern"),
            iron: self.iron().filter(|_| !vase),
            density: if vase { 0.0 } else { number("infillDensity") },
            pattern: sparse_pattern(text("sparseInfillPattern")),
            zones: self.zones(line_width).filter(|_| !vase),
            combine: if shaped(s.is_on(Process, "infillCombination")) {
                f64::from(self.printer.nozzle_diameter)
            } else {
                0.0
            },
            angle: number("infillAngle"),
            solid_angle: number("solidInfillAngle"),
            alternate: if s.is_on(Process, "alternateInfillAngles") {
                number("alternateInfillAngleStep")
            } else {
                0.0
            },
            mirror: s.is_on(Process, "symmetricInfillYAxis"),
            turn: number("infillRotateStep"),
            shift: number("infillShiftStep"),
            overlap: number("infillWallOverlap"),
            smallest_sparse: number("minimumSparseInfillArea"),
            longest_bridge: number("maxBridgeLength"),
            outline: number("xyContourCompensation"),
            holes: number("xyHoleCompensation"),
            round_holes: if s.is_on(Process, "enableCircleCompensation") {
                number("circleCompensationManualOffset")
            } else {
                0.0
            },
            elephant_foot: number("elefantFootCompensation"),
            resolution: number("resolution"),
            support: self.support().filter(|_| !vase),
            adhesion: self.adhesion(),
            seam: self.seam(),
            tools: self.tools(),
            tower: self.tower().filter(|_| !vase),
            infill_first: text("wallInfillOrder").starts_with("infill"),
            avoid_walls: s.is_on(Process, "reduceCrossingWall"),
            longest_detour: number("maxTravelDetourDistance"),
            ..Params::default()
        }
    }

    fn fuzzy(&self) -> Option<Fuzzy> {
        let s = &self.settings;
        let all = match s.get(Process, "fuzzySkin").as_str() {
            Some("external") => false,
            Some("all_walls") => true,
            _ => return None,
        };
        Some(Fuzzy {
            all,
            depth: s.number(Process, "fuzzySkinThickness"),
            spacing: s.number(Process, "fuzzySkinPointDistance"),
        })
    }

    fn iron(&self) -> Option<Iron> {
        let s = &self.settings;
        let at = match s.get(Process, "ironingType").as_str() {
            Some("top_surfaces") => IronAt::Top,
            Some("topmost_surface") => IronAt::Highest,
            Some("all_solid_layer") => IronAt::Solid,
            _ => return None,
        };
        Some(Iron {
            at,
            flow: s.number(Process, "ironingFlow"),
            inset: s.number(Process, "ironingInset"),
            spacing: s.number(Process, "ironingSpacing"),
        })
    }

    /// Eigene Füllung außen und im Kern. `line_width` gilt, wo keine Breite steht.
    fn zones(&self, line_width: f64) -> Option<Zones> {
        let s = &self.settings;
        let text = |key: &str| s.get(Process, key).as_str().unwrap_or("");
        let number = |key: &str| s.number(Process, key);
        let zone = |pattern: &str, density: &str, width: &str| Zone {
            pattern: sparse_pattern(text(pattern)),
            density: number(density),
            width: match number(width) {
                w if w > 0.0 => w,
                _ => line_width,
            },
        };
        (text("sparseInfillPattern") == "locked-zag").then(|| Zones {
            depth: number("skinInfillDepth"),
            lock: number("infillLockDepth"),
            skin: zone(
                "lockedSkinInfillPattern",
                "skinInfillDensity",
                "skinInfillLineWidth",
            ),
            core: zone(
                "lockedSkeletonInfillPattern",
                "skeletonInfillDensity",
                "skeletonInfillLineWidth",
            ),
        })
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

    fn tools(&self) -> Tools {
        let slot = |key: &str| {
            let n = self.settings.number(Process, key) as usize;
            let swaps = self.printer.swaps();
            n.checked_sub(1).filter(|n| swaps && *n < self.slots.len())
        };
        Tools {
            model: self.main_slot(),
            support: slot("supportFilament"),
            interface: slot("supportInterfaceFilament"),
            contact_only: self.settings.is_on(Process, "supportInterfaceContactOnly"),
            save_changes: self.settings.get(Process, "toolBatching").as_str() != Some("disabled"),
        }
    }

    /// Je Platz eine Nummer, gleiche haften aneinander.
    fn families(&self) -> Vec<usize> {
        let apart = |s: usize| variant(self, s).for_support;
        let mut first: Vec<usize> = Vec::new();
        let of = |s: usize| {
            let own = &self.slots[s];
            let same = |f: &usize| apart(*f) == apart(s) && own.sticks_to(&self.slots[*f]);
            first.iter().position(same).unwrap_or_else(|| {
                first.push(s);
                first.len() - 1
            })
        };
        (0..self.slots.len()).map(of).collect()
    }

    fn tower(&self) -> Option<Tower> {
        let s = &self.settings;
        if !self.wants_tower() {
            return None;
        }
        let bed = &self.printer.bed_size;
        let prime = |slot| variant(self, slot).prime.unwrap_or(TOWER_PRIME);
        let corner = self.printer.bed_exclude_area.iter();
        Some(Tower {
            width: s.number(Process, "primeTowerWidth").max(TOWER_LEAST),
            // Unter 0 heißt: selbst wählen
            brim: match s.number(Process, "primeTowerBrimWidth") {
                w if w < 0.0 => TOWER_BRIM,
                w => w,
            },
            line: f64::from(self.printer.nozzle_diameter) * TOWER_LINE,
            prime: (0..self.slots.len()).map(prime).collect(),
            family: self.families(),
            ribs: s.is_on(Process, "primeTowerEnableFramework"),
            iron: s.is_on(Process, "primeTowerFlatIroning"),
            bed: [bed.x, bed.y].map(f64::from),
            excluded: corner.map(|p| p.map(f64::from)).collect(),
            at: self.tower_at.map(|p| p.map(f64::from)),
        })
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

    /// Die Trennschicht ist aus einem Material, das an keinem der Teile haftet.
    fn parts_easily(&self) -> bool {
        let t = self.tools();
        let Some(interface) = t.interface.or(t.support) else {
            return false;
        };
        let own = &self.slots[interface];
        self.colors().into_iter().all(|slot| {
            interface != slot
                && (variant(self, interface).for_support || !own.sticks_to(&self.slots[slot]))
        })
    }

    fn support(&self) -> Option<Support> {
        let s = &self.settings;
        let number = |key: &str| s.number(Place::Support, key);
        let everywhere = s.is_on(Place::Support, "enabled");
        (everywhere || crate::paints_support(&self.parts)).then(|| Support {
            everywhere,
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
            // Fremdes Material löst sich auch ohne Luft, und die Unterseite wird glatt
            gap: if self.parts_easily() {
                0.0
            } else {
                Support::default().gap
            },
            ..Support::default()
        })
    }
}
