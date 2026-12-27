//! Mehrere Materialien: wer was druckt, und in welcher Folge je Schicht.

use crate::plan::LayerPlan;

/// Welches Material was druckt. Die Nummern vergibt der Aufrufer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tools {
    pub model: usize,
    pub support: usize,
    pub interface: usize,
    /// Nur die Lage direkt am Teil ist aus dem Material der Trennschicht.
    pub contact_only: bool,
    /// Eine Schicht mit dem Material anfangen, mit dem die vorige aufhört, und die
    /// Trennschicht nur so dick machen, wie es ohne weitere Wechsel geht.
    pub save_changes: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            model: 0,
            support: 0,
            interface: 0,
            contact_only: false,
            save_changes: true,
        }
    }
}

impl Tools {
    /// Material der Trennschicht in dieser Schicht.
    ///
    /// Eine Lage kostet zwei Wechsel, zwei Lagen auch: Die eine hört damit auf, die nächste
    /// fängt damit an. Eine dritte kostet zwei weitere und nützt nichts, sie berührt das
    /// Teil nicht.
    pub(crate) fn interface_in(&self, l: &LayerPlan) -> usize {
        let last = match (self.contact_only, self.save_changes) {
            (true, _) => 0,
            (_, true) => 1,
            _ => usize::MAX,
        };
        if l.support.level.is_some_and(|n| n <= last) {
            self.interface
        } else {
            self.support
        }
    }

    /// Die Materialien einer Schicht: erst Stützen, dann Trennschicht, dann das Teil.
    fn used(&self, l: &LayerPlan) -> Vec<usize> {
        let s = &l.support;
        let own = !(l.outline.is_empty() && l.skirt.is_empty() && l.brim.is_empty());
        let mut out = Vec::new();
        for (needed, tool) in [
            (!(s.walls.is_empty() && s.lines.is_empty()), self.support),
            (
                !(s.dense_walls.is_empty() && s.dense_lines.is_empty()),
                self.interface_in(l),
            ),
            (own, self.model),
        ] {
            if needed && !out.contains(&tool) {
                out.push(tool);
            }
        }
        out
    }

    /// Die Folge der Materialien in jeder Schicht, mit so wenigen Wechseln wie möglich.
    pub(crate) fn turns(&self, plans: &[LayerPlan]) -> Vec<Vec<usize>> {
        let used: Vec<_> = plans.iter().map(|l| self.used(l)).collect();
        if self.save_changes {
            shortest(&used)
        } else {
            used
        }
    }
}

/// Sucht von oben nach unten, welches Material eine Schicht am besten beendet.
fn shortest(used: &[Vec<usize>]) -> Vec<Vec<usize>> {
    // Je Schicht und Anfangsmaterial: Wechsel bis ganz oben und das Ende dieser Schicht
    let mut costs: Vec<Vec<(usize, usize)>> = vec![Vec::new(); used.len()];
    let after = |costs: &[Vec<(usize, usize)>], i: usize, last: usize| {
        let next = (i + 1..used.len()).find(|n| !used[*n].is_empty());
        next.map_or(0, |n| {
            let start = |(k, c): (usize, &(usize, usize))| c.0 + usize::from(used[n][k] != last);
            costs[n].iter().enumerate().map(start).min().unwrap_or(0)
        })
    };
    for i in (0..used.len()).rev() {
        costs[i] = (0..used[i].len())
            .map(|first| {
                let ends = (0..used[i].len()).filter(|e| *e != first || used[i].len() == 1);
                ends.map(|e| (after(&costs, i, used[i][e]) + used[i].len() - 1, e))
                    .min()
                    .unwrap_or_default()
            })
            .collect();
    }
    let mut now = None;
    let mut out = Vec::with_capacity(used.len());
    for (u, c) in used.iter().zip(&costs) {
        let change = |k: usize| usize::from(now.is_some_and(|t| t != u[k]));
        let Some(first) = (0..u.len()).min_by_key(|k| c[*k].0 + change(*k)) else {
            out.push(Vec::new());
            continue;
        };
        let last = c[first].1;
        let middle = (0..u.len()).filter(|k| *k != first && *k != last);
        let mut turn: Vec<usize> = std::iter::once(first).chain(middle).collect();
        if last != first {
            turn.push(last);
        }
        let turn: Vec<usize> = turn.into_iter().map(|k| u[k]).collect();
        now = turn.last().copied();
        out.push(turn);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::shortest;

    fn changes(turns: &[Vec<usize>]) -> usize {
        let all: Vec<usize> = turns.iter().flatten().copied().collect();
        all.windows(2).filter(|w| w[0] != w[1]).count()
    }

    #[test]
    fn neighbouring_layers_share_a_material() {
        // Trennschicht in zwei Schichten: einmal hin, einmal zurück
        let t = shortest(&[vec![0], vec![1, 0], vec![1, 0], vec![0]]);
        assert_eq!(t, [vec![0], vec![0, 1], vec![1, 0], vec![0]]);
        // Vier Schichten brauchen je einen Wechsel dazwischen
        let four = [vec![0], vec![1, 0], vec![1, 0], vec![1, 0], vec![1, 0]];
        assert_eq!(changes(&shortest(&four)), 4);
    }

    #[test]
    fn three_materials_keep_everything_and_skip_empty_layers() {
        let used = [vec![2, 1, 0], vec![], vec![1, 0], vec![2, 0]];
        let t = shortest(&used);
        for (a, b) in used.iter().zip(&t) {
            let (mut a, mut b) = (a.clone(), b.clone());
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(a, b);
        }
        assert_eq!(changes(&t), 4, "{t:?}");
    }
}
