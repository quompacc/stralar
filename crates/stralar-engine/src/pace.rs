//! Tempo und Beschleunigung jeder Bahn.

use crate::Job;
use stralar_core::Kind;
use stralar_data::{
    Place::{self, Process},
    Variant,
};

/// Höchstes Tempo im Turm, wo das Material auf einem fremden liegt, in mm/s. Bambu Studio nimmt
/// denselben Wert.
const LOOSE: f64 = 20.0;

/// Was für eine Bahn neben ihrer Art zählt.
#[derive(Debug, Clone, Copy, Default)]
pub struct Where {
    /// Liegt auf dem Druckbett.
    pub first: bool,
    pub z: f64,
    /// Überhang wie in [`stralar_core::Bead`].
    pub over: u8,
    /// Umfang eines geschlossenen Rings, sonst 0.
    pub around: f64,
    /// In dieser Schicht liegen auch volle Flächen.
    pub covered: bool,
}

/// Alle Werte für Tempo in mm/s und Beschleunigung in mm/s².
#[derive(Debug, Clone)]
pub struct Pace {
    /// Je Art Tempo und Beschleunigung, in der Reihenfolge von [`Kind`].
    kinds: [(f64, f64); 15],
    first: f64,
    first_fill: f64,
    first_accel: f64,
    overhang: Option<[f64; 5]>,
    small: Option<(f64, f64)>,
    beside_full: Option<f64>,
    /// Höhe und Tempo am Anfang und Ende des Langsamerwerdens.
    high: Option<[(f64, f64); 2]>,
    /// Höchste Menge Filament in mm³/s.
    flow: f64,
    pub travel: f64,
    pub travel_z: f64,
    travel_accel: [f64; 2],
}

impl Pace {
    pub fn new(job: &Job, filament: &Variant) -> Self {
        let s = &job.settings;
        let m = &job.printer.motion;
        let number = |key: &str| s.number(Process, key);
        // 0 heißt überall „wie sonst“
        let or = |key: &str, other: f64| match number(key) {
            v if v > 0.0 => v,
            _ => other,
        };
        let support = s.number(Place::Support, "speed").max(1.0);
        let interface = s.number(Place::Support, "interfaceSpeed");
        let interface = if interface > 0.0 { interface } else { support };
        let (outer, inner) = (number("outerWallSpeed"), number("innerWallSpeed"));
        let (solid, bridge) = (number("solidInfillSpeed"), number("bridgeSpeed"));
        let normal = or("defaultAcceleration", m.accel_xy.min(10000.0));
        let tower = or("primeTowerMaxSpeed", inner);
        let kinds = [
            (outer, normal), // Umrandung
            (outer, normal), // Rand
            (outer, or("outerWallAcceleration", normal)),
            (inner, or("innerWallAcceleration", normal)),
            (or("gapInfillSpeed", solid), normal),
            (
                number("sparseInfillSpeed"),
                or("sparseInfillAcceleration", normal),
            ),
            (solid, normal),
            (bridge, normal),
            (bridge, normal), // über Füllung
            (
                or("topSurfaceSpeed", solid),
                or("topSurfaceAcceleration", normal),
            ),
            (number("ironingSpeed"), or("topSurfaceAcceleration", normal)),
            (support, normal),
            (interface, normal),
            (tower, normal),
            (tower.min(LOOSE), normal), // auf Fremdem
        ];
        let first = number("firstLayerSpeed");
        let first_accel = or("initialLayerAcceleration", normal);
        let travel_accel = or("travelAcceleration", normal);
        let measured = s.is_on(Process, "detectOverhangWall");
        let overhangs = [
            number("overhang14Speed"),
            number("overhang24Speed"),
            number("overhang34Speed"),
            number("overhang44Speed"),
            or("overhangTotallySpeed", bridge),
        ];
        let small = (
            std::f64::consts::TAU * number("smallPerimeterThreshold"),
            number("smallPerimeterSpeed"),
        );
        // Klipper übernähme auch mehr, als der Drucker verträgt
        let most = m.accel_xy;
        let kinds = kinds.map(|(v, a)| (v, a.min(most)));
        let (first_accel, travel_accel) = (first_accel.min(most), travel_accel.min(most));
        Self {
            kinds,
            first,
            first_fill: or("initialLayerInfillSpeed", first),
            first_accel,
            overhang: (measured && s.is_on(Process, "enableOverhangSpeed")).then_some(overhangs),
            small: (small.0 > 0.0 && small.1 > 0.0).then_some(small),
            beside_full: Some(number("verticalShellSpeed")).filter(|v| *v > 0.0),
            high: s.is_on(Process, "enableHeightSlowdown").then(|| {
                ["Start", "End"].map(|at| {
                    (
                        number(&format!("slowdown{at}Height")),
                        number(&format!("slowdown{at}Speed")),
                    )
                })
            }),
            flow: filament.max_volumetric_speed,
            travel: or("travelSpeed", m.speed_xy).min(m.speed_xy),
            travel_z: or("travelSpeedZ", m.speed_z).min(m.speed_z),
            travel_accel: [
                or("initialLayerTravelAcceleration", travel_accel).min(most),
                travel_accel,
            ],
        }
    }

    /// Tempo einer Bahn mit dem Querschnitt `area` in mm².
    pub fn speed(&self, kind: Kind, at: &Where, area: f64) -> f64 {
        let mut v = self.kinds[kind as usize].0;
        let wall = matches!(kind, Kind::OuterWall | Kind::InnerWall);
        if at.first {
            v = match kind {
                Kind::Sparse | Kind::Solid | Kind::Top | Kind::Gap => self.first_fill,
                _ => self.first,
            };
        } else if wall {
            if let Some(full) = self
                .beside_full
                .filter(|_| at.covered && kind == Kind::InnerWall)
            {
                v = full;
            }
            if let Some((_, slow)) = self.small.filter(|s| at.around > 0.0 && at.around <= s.0) {
                v = v.min(slow);
            }
            let over = self.overhang.zip(usize::from(at.over).checked_sub(1));
            if let Some(slow) = over.map(|(o, i)| o[i]).filter(|s| *s > 0.0) {
                v = v.min(slow);
            }
        }
        if let Some([(low, a), (high, b)]) = self.high
            && at.z >= low
            && high > low
            && a.min(b) > 0.0
        {
            let share = ((at.z - low) / (high - low)).min(1.0);
            v = v.min(a + (b - a) * share);
        }
        if self.flow > 0.0 && area > 0.0 {
            v = v.min(self.flow / area);
        }
        v.max(1.0)
    }

    pub fn accel(&self, kind: Kind, first: bool) -> f64 {
        if first {
            self.first_accel
        } else {
            self.kinds[kind as usize].1
        }
    }

    pub fn travel_accel(&self, first: bool) -> f64 {
        self.travel_accel[usize::from(!first)]
    }
}
