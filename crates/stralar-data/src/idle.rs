//! Welche Einstellung gerade nichts bewirkt, weil eine andere sie abschaltet.

use crate::settings::{Field, Place, Settings, field};
use Place::{Process, Support};

/// Woran eine Einstellung hängt.
enum Need {
    /// Ein Schalter ist an.
    On(Place, &'static str),
    /// Eine Auswahl steht auf diesem Wert.
    Is(Place, &'static str, &'static str),
    /// Eine Auswahl steht nicht auf diesem Wert.
    Not(Place, &'static str, &'static str),
    /// Eine Zahl ist größer als 0.
    Some(Place, &'static str),
    /// Es gibt Stützen, eingeschaltet oder aufgemalt.
    Supports,
}

/// Alles, was da sein muss. Das Wichtigste zuerst.
fn needs(f: &Field) -> Vec<Need> {
    let on = |key| vec![Need::On(Process, key)];
    let mut all = match f.key.as_str() {
        "seamSlopeStartHeight" | "seamSlopeMinLength" | "scarfAngleThreshold" => {
            vec![Need::Not(Process, "seamSlopeType", "none")]
        }
        "ironingFlow" | "ironingInset" | "ironingSpacing" | "ironingSpeed" => {
            vec![Need::Not(Process, "ironingType", "no_ironing")]
        }
        "fuzzySkinThickness" | "fuzzySkinPointDistance" => {
            vec![Need::Not(Process, "fuzzySkin", "none")]
        }
        "circleCompensationManualOffset" => on("enableCircleCompensation"),
        "arcFittingTolerance" => on("enableArcFitting"),
        "detectThinWall" => vec![Need::Is(Process, "wallGenerator", "classic")],
        "alternateInfillAngleStep" => on("alternateInfillAngles"),
        "maxTravelDetourDistance" => on("reduceCrossingWall"),
        "layerTimeSmoothingThreshold" => on("layerTimeSmoothing"),
        "slowdownStartHeight" | "slowdownEndHeight" | "slowdownStartSpeed" | "slowdownEndSpeed" => {
            on("enableHeightSlowdown")
        }
        "enableOverhangSpeed" => on("detectOverhangWall"),
        "overhang14Speed"
        | "overhang24Speed"
        | "overhang34Speed"
        | "overhang44Speed"
        | "overhangTotallySpeed" => vec![
            Need::On(Process, "enableOverhangSpeed"),
            Need::On(Process, "detectOverhangWall"),
        ],
        "infillLockDepth"
        | "lockedSkeletonInfillPattern"
        | "lockedSkinInfillPattern"
        | "skeletonInfillDensity"
        | "skinInfillDensity"
        | "skinInfillDepth"
        | "skeletonInfillLineWidth"
        | "skinInfillLineWidth" => vec![Need::Is(Process, "sparseInfillPattern", "locked-zag")],
        "brimType" | "brimObjectGap" => vec![Need::Some(Process, "brimWidth")],
        "brimEarsMaxAngle" | "brimEarsDetectionLength" => vec![
            Need::Is(Process, "brimType", "ears"),
            Need::Some(Process, "brimWidth"),
        ],
        "supportInterfaceContactOnly" => {
            vec![
                Need::Some(Process, "supportInterfaceFilament"),
                Need::Supports,
            ]
        }
        "supportLineWidth" | "supportFilament" | "supportInterfaceFilament" => vec![Need::Supports],
        k if k.starts_with("primeTower") => on("enablePrimeTower"),
        k if k.starts_with("treeSupport") => vec![Need::Is(Support, "type", "tree")],
        _ => Vec::new(),
    };
    if f.place == Support && f.key != "enabled" {
        all.push(Need::Supports);
    }
    all
}

impl Settings {
    /// Name der Einstellung, ohne die diese hier nichts bewirkt, bei einer Auswahl mit dem
    /// nötigen Wert. `painted` heißt: Es sind Stützen
    /// aufgemalt, die gelten auch bei ausgeschalteten.
    pub fn waits_for(&self, f: &Field, painted: bool) -> Option<String> {
        let missing = needs(f).into_iter().find_map(|n| {
            let (place, key, met) = match n {
                Need::On(p, k) => (p, k, self.is_on(p, k)),
                Need::Is(p, k, v) => (p, k, self.get(p, k) == v),
                Need::Not(p, k, v) => (p, k, self.get(p, k) != v),
                Need::Some(p, k) => (p, k, self.number(p, k) > 0.0),
                Need::Supports => {
                    let on = painted || self.is_on(Support, "enabled");
                    (Support, "enabled", on)
                }
            };
            let value = match n {
                Need::Is(_, _, v) => Some(v),
                _ => None,
            };
            (!met).then_some((place, key, value))
        });
        let (place, key, value) = missing?;
        let parent = field(place, key)?;
        let option = value.and_then(|v| parent.options.iter().find(|o| o.0 == v));
        Some(match option {
            Some((_, name)) => format!("{}: {name}", parent.name),
            None => parent.name.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{processes, tabs};
    use serde_json::json;

    #[test]
    fn every_need_is_a_real_setting() {
        let all = tabs().iter().flat_map(|t| &t.groups);
        for f in all.flat_map(|g| &g.fields) {
            for n in needs(f) {
                let (p, k) = match n {
                    Need::On(p, k) | Need::Some(p, k) => (p, k),
                    Need::Is(p, k, v) | Need::Not(p, k, v) => {
                        let parent = field(p, k).unwrap();
                        assert!(parent.options.iter().any(|o| o.0 == v), "{k} {v}");
                        (p, k)
                    }
                    Need::Supports => (Support, "enabled"),
                };
                assert!(field(p, k).is_some(), "{k}");
                assert_ne!((p, k), f.id());
            }
        }
    }

    #[test]
    fn a_setting_wakes_with_its_switch() {
        let mut s = Settings::new(&processes()[0]);
        let angle = field(Support, "treeSupportBranchAngle").unwrap();
        s.set(Support, "enabled", json!(false));
        s.set(Support, "type", json!("normal"));
        assert_eq!(s.waits_for(angle, false).unwrap(), "Art: Baum");
        s.set(Support, "type", json!("tree"));
        assert_eq!(s.waits_for(angle, false).unwrap(), "Stützen");
        assert!(s.waits_for(angle, true).is_none());
        s.set(Support, "enabled", json!(true));
        assert!(s.waits_for(angle, false).is_none());
    }
}
