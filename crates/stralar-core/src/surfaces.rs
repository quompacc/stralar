//! Teilt das Innere jeder Schicht auf: Decke, Boden, voll, Füllung, Brücke.

use crate::Watch;
use crate::params::Params;
use crate::region::Region;

/// Die Flächen überdecken sich nicht und ergeben zusammen das ganze Innere.
#[derive(Debug, Clone, Default)]
pub struct Surfaces {
    pub top: Region,
    pub bottom: Region,
    /// Voll, aber nicht sichtbar.
    pub solid: Region,
    pub sparse: Region,
    /// Hängt frei über einer Lücke.
    pub bridge: Region,
    /// Unterste volle Schicht über Füllung. Sie liegt nur auf deren Linien auf.
    pub inner: Region,
}

impl Surfaces {
    pub fn parts(&self) -> [&Region; 6] {
        [
            &self.top,
            &self.bottom,
            &self.solid,
            &self.sparse,
            &self.bridge,
            &self.inner,
        ]
    }

    /// Was ganz gefüllt wird, also alles außer `sparse`.
    pub(crate) fn full(&self) -> [&Region; 5] {
        [
            &self.top,
            &self.bottom,
            &self.solid,
            &self.bridge,
            &self.inner,
        ]
    }

    pub(crate) fn parts_mut(&mut self) -> [&mut Region; 6] {
        [
            &mut self.top,
            &mut self.bottom,
            &mut self.solid,
            &mut self.sparse,
            &mut self.bridge,
            &mut self.inner,
        ]
    }
}

/// So weit reicht volle Fläche an Absätzen unter das Teil darüber, in Bahnbreiten. Schmalere
/// Stufen gehören zu einer Schräge, dort tragen die Wände.
const FOUNDATION: f64 = 3.0;
/// Schmalere Streifen von Decke und Boden bleiben Füllung, in Bahnbreiten.
const SHELL: f64 = 3.0;
/// Schmalere Überhänge sind Absätze, keine Brücken, in Bahnbreiten.
const BRIDGE: f64 = 3.0;

/// Schmalere Unterschiede zwischen zwei Schichten sind keine Stufe, in Bahnbreiten. Sonst
/// machte das Rauschen der Umrisse aus einer senkrechten Wand lauter Böden und Decken.
const STEP: f64 = 0.05;

/// `count` Schichten ab `from`, und weitere, bis sie so dick sind wie `count` normale. An
/// Schrägen können sie dünner sein.
fn reach(from: impl Iterator<Item = usize>, heights: &[f64], count: usize, height: f64) -> usize {
    let (mut n, mut thick) = (0, 0.0);
    for i in from {
        if n >= count && thick >= count as f64 * height - 1e-6 {
            break;
        }
        n += 1;
        thick += heights[i];
    }
    n
}

/// `outlines` sind die Umrisse der Schichten, `inside` ihr Inneres ohne Wände, `heights`
/// ihre Höhen.
pub fn surfaces(
    outlines: &[Region],
    inside: &[Region],
    heights: &[f64],
    p: &Params,
    watch: Watch,
) -> Option<Vec<Surfaces>> {
    let n = outlines.len();
    let w = p.line_width;
    let free = |i: usize, other: Option<usize>| match other.and_then(|o| inside.get(o)) {
        Some(o) => {
            let all = inside[i].minus(o);
            let wide = all.without_narrow(STEP * w);
            // Was bleibt, behält seinen genauen Rand
            wide.grown(STEP * w).within(&all)
        }
        None => inside[i].clone(),
    };
    let below = crate::parallel(n, watch.part(0.0, 0.3), |i| free(i, i.checked_sub(1)))?;
    let above = crate::parallel(n, watch.part(0.3, 0.6), |i| free(i, Some(i + 1)))?;
    let mut all = crate::parallel(n, watch.part(0.6, 1.0), |i| {
        let mine = &inside[i];
        let down = reach((0..=i).rev(), heights, p.bottom_layers, p.layer_height);
        let up = reach(i..n, heights, p.top_layers, p.layer_height);
        let shell = Region::all(below[i + 1 - down..=i].iter().chain(&above[i..i + up]));
        let shell = shell.within(mine);
        // An steilen Flächen ist die Schale schmal und liegt ganz unter den Wänden. Voll bleibt
        // sie dort nur, wo über oder unter dieser Schicht gar nichts vom Teil ist
        let none = Region::default();
        let bare = |k: Option<usize>| shell.minus(k.and_then(|k| outlines.get(k)).unwrap_or(&none));
        let open = bare(i.checked_sub(1)).plus(&bare(Some(i + 1)));
        let wide = shell.without_narrow(SHELL * w).within(&shell);
        let shell = wide.plus(&open);
        let rest = mine.minus(&shell);
        let step = if p.top_layers + p.bottom_layers > 0 {
            {
                let ledge = above[i].without_narrow(FOUNDATION * w);
                // Eine Wand kann ihn teilen, dann gehört auch das schmale Stück dahinter dazu
                let ledge = above[i].within(&ledge.grown(FOUNDATION * w));
                rest.within(&ledge.grown(FOUNDATION * w))
            }
        } else {
            Region::default()
        };
        let sparse = rest.minus(&step);
        let mut solid = shell.plus(&step);
        let mut bridge = Region::default();
        if p.bottom_layers > 0 && i > 0 {
            // Auf der Wand darunter liegt nichts frei. Die Brücke darf sie aber
            // mitnehmen, dort findet sie Halt
            let open = inside[i].minus(&outlines[i - 1]);
            let wide = open.without_narrow(BRIDGE * w);
            if !wide.is_empty() {
                bridge = short(below[i].within(&wide.grown(BRIDGE * w)), p.longest_bridge);
                solid = solid.minus(&bridge);
            }
        }
        // An Schrägen bleiben Sicheln, schmaler als eine Bahn. Für sich gefüllt gäben sie nur
        // Krümel, deshalb gehen sie mit der Fläche daneben
        let open = |free: &Region| {
            let all = solid.within(free);
            all.without_narrow(w).grown(STEP * w).within(&all)
        };
        let top = open(&above[i]);
        let bottom = open(&below[i]).minus(&top);
        Surfaces {
            solid: solid.minus(&top).minus(&bottom),
            top,
            bottom,
            sparse,
            bridge,
            inner: Region::default(),
        }
    })?;
    small_to_solid(&mut all, p);
    inner_bridges(&mut all, p);
    Some(all)
}

fn short(bridge: Region, longest: f64) -> Region {
    if longest <= 0.0 {
        return bridge;
    }
    let keep: Vec<Region> = bridge
        .islands()
        .into_iter()
        .filter(|r| {
            r.bounds()
                .is_some_and(|(a, b)| (b[0] - a[0]).max(b[1] - a[1]) <= longest)
        })
        .collect();
    Region::all(&keep)
}

/// Trennt ab, was über Füllung gespannt wird.
fn inner_bridges(all: &mut [Surfaces], p: &Params) {
    if p.inner_bridge <= 0.0 {
        return;
    }
    // Schmale Streifen halten sich an ihren Nachbarn
    let least = BRIDGE * p.inner_bridge;
    for i in 1..all.len() {
        let over = all[i].solid.within(&all[i - 1].sparse);
        let over = over.without_narrow(least).within(&over);
        all[i].solid = all[i].solid.minus(&over);
        all[i].inner = over;
    }
}

fn small_to_solid(all: &mut [Surfaces], p: &Params) {
    if p.smallest_sparse <= 0.0 {
        return;
    }
    for s in all {
        let (big, small): (Vec<_>, Vec<_>) = s
            .sparse
            .islands()
            .into_iter()
            .partition(|r| r.area() >= p.smallest_sparse);
        if !small.is_empty() {
            s.sparse = Region::all(&big);
            s.solid = s.solid.plus(&Region::all(&small));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::square;
    use crate::walls::fixed;

    fn inside(outlines: &[Region], p: &Params) -> Vec<Region> {
        let shell = p.shell(1);
        outlines.iter().map(|o| fixed(o, &shell).inside).collect()
    }

    fn run(outlines: &[Region], p: &Params) -> Vec<Surfaces> {
        surfaces(
            outlines,
            &inside(outlines, p),
            &vec![0.2; outlines.len()],
            p,
            Watch::idle(),
        )
        .unwrap()
    }

    #[test]
    fn slivers_go_with_what_lies_beside() {
        // Jede Schicht ist ringsum um `by` kleiner als die darunter
        let slope = |by: f64| {
            let all = (0..12).map(|i| square(0.0, 0.0, 40.0).grown(-by * f64::from(i)));
            let all: Vec<Region> = all.collect();
            run(&all, &Params::default())[5].top.area()
        };
        assert!(slope(0.3) < 1e-6);
        assert!(slope(0.6) > 1.0);
    }

    #[test]
    fn a_steep_slope_stays_filling_but_a_ledge_is_solid() {
        // Je Schicht um `by` kleiner, zuletzt gemessen in der Mitte des Stapels
        let solid = |outlines: Vec<Region>| {
            let s = &run(&outlines, &Params::default())[7];
            Region::all(s.full()).area() / s.sparse.area()
        };
        let slope = (0..16).map(|i| square(0.0, 0.0, 40.0).grown(-0.1 * f64::from(i)));
        let steep = solid(slope.collect());
        assert!(steep < 0.02, "{steep}");
        let ledge = (0..16).map(|i| square(0.0, 0.0, if i < 8 { 40.0 } else { 30.0 }));
        assert!(solid(ledge.collect()) > 0.5);
    }

    #[test]
    fn noise_on_a_wall_is_no_step() {
        let p = Params::default();
        let make =
            |i: usize| square(0.0, 0.0, 20.0).grown(if i.is_multiple_of(2) { 0.0 } else { 0.01 });
        let outlines: Vec<Region> = (0..20).map(make).collect();
        let inside: Vec<Region> = outlines.iter().map(|o| o.grown(-0.8)).collect();
        let s = surfaces(&outlines, &inside, &[0.2; 20], &p, Watch::idle()).unwrap();
        assert!(s[10].solid.is_empty() && s[10].top.is_empty() && s[10].bottom.is_empty());
    }

    #[test]
    fn a_block_has_floor_filling_and_ceiling() {
        let s = run(&vec![square(0.0, 0.0, 20.0); 20], &Params::default());
        let full = |r: &Region| r.area() > 300.0;
        assert!(full(&s[0].top.plus(&s[0].bottom)) && full(&s[19].top));
        for (i, s) in s.iter().enumerate() {
            assert_eq!(full(&s.sparse), (4..16).contains(&i), "layer {i}");
            assert!(s.bridge.is_empty());
        }
    }

    #[test]
    fn the_first_ceiling_over_filling_is_a_bridge() {
        let p = Params {
            inner_bridge: 0.45,
            ..Params::default()
        };
        let s = run(&vec![square(0.0, 0.0, 20.0); 20], &p);
        for (i, s) in s.iter().enumerate() {
            assert_eq!(s.inner.area() > 300.0, i == 16, "layer {i}");
        }
    }

    #[test]
    fn the_kinds_cover_the_inside_exactly_once() {
        // Sockel, Hals und eine überhängende Platte
        let mut o = vec![square(0.0, 0.0, 30.0); 10];
        o.extend(vec![square(10.0, 10.0, 10.0); 10]);
        o.extend(vec![square(5.0, 5.0, 20.0); 10]);
        let p = Params {
            inner_bridge: 0.45,
            smallest_sparse: 15.0,
            ..Params::default()
        };
        let insides = inside(&o, &p);
        for (i, s) in run(&o, &p).iter().enumerate() {
            let sum: f64 = s.parts().iter().map(|r| r.area()).sum();
            let once = Region::all(s.parts()).area();
            let inside = insides[i].area();
            assert!((sum - inside).abs() < 0.05, "layer {i}: {sum} {inside}");
            assert!((once - inside).abs() < 0.05, "layer {i}: {once} {inside}");
            assert_eq!(!s.bridge.is_empty(), i == 20, "layer {i}");
        }
    }

    #[test]
    fn long_bridges_can_be_ruled_out_and_no_shell_means_no_shell() {
        let mut o = vec![square(10.0, 10.0, 10.0); 5];
        o.extend(vec![square(0.0, 0.0, 30.0); 5]);
        let p = Params {
            longest_bridge: 5.0,
            ..Params::default()
        };
        assert!(run(&o, &p)[5].bridge.is_empty());
        let p = Params {
            top_layers: 0,
            bottom_layers: 0,
            ..Params::default()
        };
        assert!(
            run(&o, &p)
                .iter()
                .all(|s| s.solid.is_empty() && s.top.is_empty())
        );
    }
}
