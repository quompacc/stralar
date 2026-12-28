//! Wohin das Material geht und was die Wechsel kosten.

use crate::change::{flush_length, flushes_itself};
use crate::job::Job;
use crate::run::Usage;
use stralar_gcode::{Kind, Program};

/// Wofür Material gebraucht wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Part,
    Support,
    Tower,
    /// Beim Wechsel aus der Düse gespült.
    Flushed,
}

impl Purpose {
    pub const ALL: [Self; 4] = [Self::Part, Self::Support, Self::Tower, Self::Flushed];

    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Support | Kind::Interface => Self::Support,
            Kind::Tower => Self::Tower,
            _ => Self::Part,
        }
    }
}

/// Die Materialwechsel eines Drucks.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Swaps {
    pub count: usize,
    /// So viel der Druckzeit brauchen sie zusammen.
    pub seconds: f64,
}

/// Zu jeder Fahrt des Drucks, ob sie zu einem Wechsel gehört.
fn in_swaps(p: &Program) -> impl Iterator<Item = (&stralar_gcode::Move, bool)> {
    let mut frames = p.changes.iter().filter_map(|c| c.frame).peekable();
    p.moves[p.body.clone()].iter().map(move |m| {
        while frames.next_if(|f| f.1 < m.line).is_some() {}
        (m, frames.peek().is_some_and(|f| f.0 <= m.line))
    })
}

pub(crate) fn swaps(job: &Job, p: &Program) -> Swaps {
    let mut out = Swaps::default();
    let mut before = None;
    for (m, swap) in in_swaps(p) {
        let new = before.replace(m.tool).is_some_and(|t| t != m.tool);
        out.count += usize::from(new);
        // Die Pause des Druckers zählt zur ersten Fahrt danach, auch wenn die schon druckt
        out.seconds += match (swap, new) {
            (true, _) => f64::from(m.seconds),
            (false, true) => job.printer.exchange.seconds,
            _ => 0.0,
        };
    }
    out
}

/// Wo der Reinigungsturm steht, aus den gedruckten Bahnen.
pub(crate) fn tower(p: &Program) -> Option<[[f32; 3]; 2]> {
    let prints = in_swaps(p).filter(|(m, swap)| !swap && m.kind == Kind::Tower && m.prints());
    let spots = prints.flat_map(|(m, _)| [m.from, m.to]);
    spots.fold(None, |all, s| {
        let [a, b] = all.unwrap_or([s, s]);
        Some([
            std::array::from_fn(|i| a[i].min(s[i])),
            std::array::from_fn(|i| b[i].max(s[i])),
        ])
    })
}

/// Verbrauch je Platz und Gewicht je Zweck.
pub(crate) fn usage(job: &Job, p: &Program, tools: &[usize]) -> (Vec<Usage>, Vec<(Purpose, f64)>) {
    let mut used = vec![[0.0f64; Purpose::ALL.len()]; tools.len()];
    for (m, swap) in in_swaps(p) {
        let what = if swap {
            Purpose::Flushed
        } else {
            Purpose::of(m.kind)
        };
        if let Some(u) = used.get_mut(usize::from(m.tool)) {
            u[what as usize] += f64::from(m.extruded);
        }
    }
    if flushes_itself(job.printer) {
        let body = &p.moves[p.body.clone()];
        for w in body.windows(2).filter(|w| w[0].tool != w[1].tool) {
            let [from, to] = [0, 1].map(|i| usize::from(w[i].tool));
            if let (Some(a), Some(b)) = (tools.get(from), tools.get(to)) {
                used[to][Purpose::Flushed as usize] += flush_length(job, *a, *b);
            }
        }
    }
    let mut weights = Some([0.0f64; Purpose::ALL.len()]);
    let mut usage = Vec::new();
    for (slot, by) in tools.iter().zip(used) {
        let mm = by.iter().sum::<f64>();
        if mm <= 0.0 {
            continue;
        }
        let v = job.slots[*slot].filament().for_printer(&job.printer.id);
        let area = v.map_or(2.405, |v| {
            v.filament_diameter.powi(2) * std::f64::consts::FRAC_PI_4
        });
        let density = v.and_then(|v| v.density).filter(|d| *d > 0.0);
        let per_mm = density.map(|d| area * d / 1000.0);
        weights = weights.zip(per_mm).map(|(mut all, g)| {
            all.iter_mut().zip(by).for_each(|(w, mm)| *w += mm * g);
            all
        });
        let grams = per_mm.map(|g| mm * g);
        let price = grams
            .zip(v.and_then(|v| v.price).filter(|p| *p > 0.0))
            .map(|(g, p)| g * p / 1000.0);
        usage.push(Usage {
            slot: *slot,
            millimetres: mm,
            grams,
            price,
        });
    }
    let shares = Purpose::ALL.into_iter().zip(weights.unwrap_or_default());
    (usage, shares.filter(|(_, g)| *g > 0.005).collect())
}
