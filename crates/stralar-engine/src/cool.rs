//! Kühlung: kleine Schichten langsamer, Lüfter nach Schichtzeit.

use crate::Job;
use stralar_data::{Place::Process, Variant};
use stralar_gcode::{Act, Kind, Machine, seconds};

/// So oft wird das passende Tempo halbiert gesucht. Das trifft die Zeit auf 1 %.
const TRIES: usize = 12;

#[derive(Debug, Clone)]
pub struct Cooling {
    /// Kürzer soll keine Schicht dauern, in Sekunden.
    shortest: f64,
    /// Langsamer wird dafür nicht gedruckt.
    slowest: f64,
    /// So viele Schichten bleibt der Lüfter aus, damit der Druck haftet.
    pub off: usize,
    /// Schichtzeit und Lüfter: davor höchste Stufe, danach niedrigste.
    fast: (f64, f64),
    slow: (f64, f64),
}

impl Cooling {
    pub fn new(job: &Job, f: &Variant) -> Self {
        let s = &job.settings;
        let least = f.slow_down_layer_time.unwrap_or(0.0);
        let wish = if s.is_on(Process, "layerTimeSmoothing") {
            s.number(Process, "layerTimeSmoothingThreshold")
        } else {
            0.0
        };
        let (max, min) = (
            f.fan_max_speed.unwrap_or(1.0),
            f.fan_min_speed.unwrap_or(0.0),
        );
        Self {
            shortest: least.max(wish),
            slowest: f.slow_down_min_speed.unwrap_or(10.0).max(1.0),
            off: f.fan_disable_first_layers.max(0) as usize,
            fast: (least, max),
            slow: (
                f.fan_max_layer_time.unwrap_or(least).max(least),
                if f.fan_stays { min } else { 0.0 },
            ),
        }
    }

    /// Bremst eine zu kurze Schicht und stellt den Lüfter. `from` ist der Ort davor, `rest`
    /// die Zeit, die in derselben Schicht sonst noch vergeht.
    ///
    /// Gebremst wird von oben: Das Schnellste zuerst, die ohnehin langsame Außenwand
    /// zuletzt. So bleibt ihre Oberfläche von Schicht zu Schicht gleich.
    pub fn apply(
        &self,
        layer: usize,
        rest: f64,
        from: [f64; 3],
        acts: &mut [Act],
        machine: &Machine,
    ) {
        let mut time = rest + seconds(from, acts, machine);
        if time < self.shortest {
            let top = acts.iter().filter(|a| prints(a)).map(|a| a.speed);
            let (mut low, mut high) = (self.slowest, top.fold(self.slowest, f64::max));
            let at = |cap: f64| -> Vec<Act> {
                let slower = |a: &Act| Act {
                    speed: if prints(a) { a.speed.min(cap) } else { a.speed },
                    ..*a
                };
                acts.iter().map(slower).collect()
            };
            // `low` dauert lang genug oder ist das Langsamste, was erlaubt ist
            for _ in 0..TRIES {
                let middle = (low + high) / 2.0;
                if rest + seconds(from, &at(middle), machine) < self.shortest {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            let slowed = at(low);
            acts.copy_from_slice(&slowed);
            time = rest + seconds(from, acts, machine);
        }
        let share = self.fan(time);
        let mut now = share;
        for a in acts {
            // Bei Leerfahrten bleibt der Lüfter, wie er ist
            if a.kind != Kind::Travel {
                now = share.max(a.fan);
            }
            a.fan = if layer < self.off { 0.0 } else { now };
        }
    }

    fn fan(&self, time: f64) -> f64 {
        let ((t0, max), (t1, min)) = (self.fast, self.slow);
        if time <= t0 {
            max
        } else if time >= t1 {
            min
        } else {
            max + (min - max) * (time - t0) / (t1 - t0)
        }
    }
}

fn prints(a: &Act) -> bool {
    a.kind != Kind::Travel
}
