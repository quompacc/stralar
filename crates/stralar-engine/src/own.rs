//! Rechnet einen Druck, vom Modell bis zum G-Code.

use crate::Job;
use crate::change::{Change, change};
use crate::cool::Cooling;
use crate::head::{Head, Section};
use crate::params::packed;
use crate::run::{Error, Progress, Sliced, finish, machine};
use crate::turns::turns;
use crate::values::{Extent, values, variant};
use stralar_core::{
    Faces, Halt, Painted, Watch, cut, fine_heights, heights, marks, order, plan, tints, vase_fits,
};
use stralar_data::Place::Process;
use stralar_gcode::{Kind, Values, Writer, arcs, fill_in, seconds};
use stralar_mesh::{Coat, Mark, Triangle};

/// Wie weit die Rechnung nach jedem Schritt etwa ist, ohne und mit Stützen. Gemessen an
/// echten Teilen: Das Schreiben und Prüfen dauert fast so lange wie das Rechnen.
const CUT: f64 = 0.01;
const PLANNED: [f64; 2] = [0.30, 0.50];
const ORDERED: [f64; 2] = [0.40, 0.57];
const COOLED: [f64; 2] = [0.48, 0.63];
const WRITTEN: [f64; 2] = [0.62, 0.72];

/// So viel Luft bleibt über fertigen Teilen auf dem Weg zum nächsten.
const OVER: f64 = 5.0;
/// Tempo der Fahrt zum ersten Punkt in mm/s.
const ARRIVAL: f64 = 300.0;

/// Rechnet einen Druck. Läuft im Hintergrund, darf also dauern.
pub fn slice(job: &Job, progress: &Progress) -> Result<Sliced, Error> {
    if let Some(reason) = job.obstacle() {
        return Err(Error::Obstacle(reason));
    }
    let several = job.tool_order().len() > 1;
    if several && !job.printer.swaps() {
        return Err(Error::Obstacle(
            "Dieser Drucker druckt nur aus einem Material".into(),
        ));
    }
    if several && job.printer.nozzles > 1 {
        return Err(Error::Obstacle(
            "Mehrere Materialien gehen auf diesem Drucker noch nicht".into(),
        ));
    }
    let held = usize::from(job.params().support.is_some());
    let jobs = turns(job);
    let mut turns = Vec::with_capacity(jobs.len());
    for (i, own) in jobs.iter().enumerate() {
        // Jeder Abschnitt zählt für sich bis `COOLED`
        let before = i as f64 * COOLED[held];
        let tell = |share| progress.tell((before + share) / jobs.len() as f64);
        turns.push(layers(own, progress, &tell)?);
    }
    let raw = write(job, &turns)?;
    progress.tell(WRITTEN[held]);
    let slots: Vec<usize> = (0..job.slots.len()).collect();
    let tell = |share| progress.tell(WRITTEN[held] + (1.0 - WRITTEN[held]) * share);
    let mut out = finish(job, &raw, &slots, &tell);
    out.turns = turns.len();
    progress.tell(1.0);
    Ok(out)
}

struct Layer {
    /// Höhe über dem Bett.
    z: f64,
    sections: Vec<Section>,
}

/// Die Bemalung aller Teile.
fn painted(job: &Job) -> Painted {
    let all = |coat, mark| -> Vec<Triangle> {
        let parts = job.parts.iter();
        parts.flat_map(|p| p.painted(coat, mark)).collect()
    };
    Painted {
        held: all(Coat::Support, Mark::Here),
        bare: all(Coat::Support, Mark::Never),
        seam: all(Coat::Seam, Mark::Here),
        no_seam: all(Coat::Seam, Mark::Never),
    }
}

/// Die Außenflächen aller Teile nach Material, leer bei nur einem.
fn faces(job: &Job) -> Faces {
    let slots = job.colors();
    if slots.len() < 2 {
        return Faces::new();
    }
    let mut out: Faces = slots.into_iter().map(|s| (s, Vec::new())).collect();
    for (color, t) in job.parts.iter().flat_map(|p| p.colored()) {
        let slot = job.slot_of(color);
        if let Some(f) = out.iter_mut().find(|f| f.0 == slot) {
            f.1.push(t);
        }
    }
    out
}

/// Bewegungen jeder Schicht, gekühlt.
fn layers(
    job: &Job,
    progress: &Progress,
    tell: &(dyn Fn(f64) + Sync),
) -> Result<Vec<Layer>, Error> {
    let stop = || progress.is_cancelled();
    let watch = Watch::new(&stop, tell);
    let triangles: Vec<Triangle> = job.parts.iter().flat_map(|p| p.placed()).collect();
    let mut p = packed(job.params(), f64::from(job.printer.nozzle_diameter));
    let held = usize::from(p.support.is_some());
    let top = triangles.iter().flatten().map(|p| p[2]).fold(0.0, f32::max);
    let (top, first, height) = (f64::from(top), p.first_layer_height, p.layer_height);
    let heights = if job.settings.is_on(Process, "adaptiveLayerHeight") {
        fine_heights(&triangles, top, first, height)
    } else {
        heights(top, first, height)
    };
    p.marks = marks(&painted(job), &heights);
    p.tints = tints(&faces(job), &heights, watch.part(0.0, 0.0)).ok_or(Error::Cancelled)?;
    let cuts = cut(&triangles, &heights, watch.part(0.0, CUT)).ok_or(Error::Cancelled)?;
    if p.vase && !vase_fits(cuts.iter().map(|c| &c.region)) {
        return Err(Error::Obstacle(
            "Vase geht nur mit einem Teil, das überall aus einem Stück ist".into(),
        ));
    }
    let plans = plan(&cuts, &p, watch.part(CUT, PLANNED[held])).ok_or(Error::Cancelled)?;
    let steps =
        order(&plans, &p, watch.part(PLANNED[held], ORDERED[held])).map_err(|h| match h {
            Halt::Cancelled => Error::Cancelled,
            Halt::NoRoom => {
                Error::Obstacle("Der Reinigungsturm passt nicht mehr auf die Platte".into())
            }
        })?;
    let machine = machine(job);
    let slots = 0..job.slots.len();
    let cooling: Vec<_> = slots.map(|s| Cooling::new(job, variant(job, s))).collect();
    let first = steps.iter().flatten().next();
    let mut head = Head::new(job, first.map_or(job.main_slot(), |s| s.tool));
    let mut out = Vec::with_capacity(steps.len());
    for (i, (l, steps)) in plans.iter().zip(&steps).enumerate() {
        if stop() {
            return Err(Error::Cancelled);
        }
        let share = i as f64 / plans.len() as f64;
        watch.part(ORDERED[held], COOLED[held]).done(share);
        let mut sections = head.layer(i, l.z, l.height, steps);
        let times: Vec<f64> = sections
            .iter()
            .map(|s| {
                seconds(s.from, &s.acts, &machine) + f64::from(u8::from(s.change)) * machine.change
            })
            .collect();
        let all: f64 = times.iter().sum();
        for (s, own) in sections.iter_mut().zip(times) {
            let rest = if s.change {
                all - own + machine.change
            } else {
                all - own
            };
            cooling[s.tool].apply(i, rest, s.from, &mut s.acts, &machine);
        }
        out.push(Layer { z: l.z, sections });
    }
    if out
        .iter()
        .flat_map(|l| &l.sections)
        .all(|s| s.acts.is_empty())
    {
        return Err(Error::Obstacle("Das Teil ist zu klein zum Drucken".into()));
    }
    Ok(out)
}

/// Kleinster und größter gedruckter Punkt auf dem Bett.
fn extent(turns: &[Vec<Layer>]) -> [[f64; 2]; 2] {
    let mut out = [[f64::MAX; 2], [f64::MIN; 2]];
    let first = turns.iter().filter_map(|t| t.first());
    let acts = first.flat_map(|l| &l.sections).flat_map(|s| &s.acts);
    for a in acts.filter(|a| a.kind != Kind::Travel) {
        for i in 0..2 {
            out[0][i] = out[0][i].min(a.to[i]);
            out[1][i] = out[1][i].max(a.to[i]);
        }
    }
    out
}

/// Stellt den Lüfter an der Seite, wenn Drucker und Material einen brauchen.
fn side_fan(w: &mut Writer, job: &Job, tool: usize) {
    let share = variant(job, tool).side_fan.unwrap_or(0.0);
    if job.printer.side_fan {
        w.raw(&format!("M106 P2 S{:.0}", share * 255.0));
    }
}

fn side_fan_off(w: &mut Writer, job: &Job) {
    if job.printer.side_fan {
        w.raw("M106 P2 S0");
    }
}

/// Der Weg zum nächsten Teil: zurückziehen, über alles Fertige steigen, hinüber und erst dort
/// wieder hinunter. `done` ist die größte Höhe bisher.
fn next_turn(w: &mut Writer, job: &Job, [x, y, z]: [f64; 3], done: f64, speed: f64) {
    let (e, back) = Head::new(job, job.main_slot()).retraction();
    let over = (done + OVER).min(f64::from(job.printer.bed_size.z)).max(z);
    w.raw(&format!(
        "G1 E{:.3} F{:.0}\nG1 Z{over:.3} F1200\nG1 X{x:.3} Y{y:.3} F{speed:.0}\nG1 Z{z:.3} F1200",
        -e,
        back * 60.0,
    ));
    w.forget();
}

/// `turns` sind die Schichten jedes Abschnitts. Schicht für Schicht gibt es nur einen.
fn write(job: &Job, turns: &[Vec<Layer>]) -> Result<String, Error> {
    let p = job.printer;
    let start = turns[0][0].sections[0].tool;
    let mut f = variant(job, start);
    // Das Teil steht auf dem Bett, also gilt seine Temperatur
    let bed = variant(job, job.main_slot())
        .bed(job.plate)
        .ok_or_else(|| Error::Obstacle("Filament passt nicht zur Platte".into()))?;
    let extent = Extent {
        first: extent(turns),
        top: turns.iter().flatten().map(|l| l.z).fold(0.0, f64::max),
    };
    let mut values = values(job, start, bed, &extent);
    let fill = |text: &str, values: &Values| fill_in(text, values).map_err(Error::Engine);
    let first = f.nozzle_temperature_initial_layer;
    let count: usize = turns.iter().map(Vec::len).sum();
    let speed = job.printer.motion.speed_xy.min(ARRIVAL) * 60.0;
    let bend = job.settings.is_on(Process, "enableArcFitting") && p.offers("enableArcFitting");
    // Die Abläufe der Filamente stellen nur Lüfter von Bambu Lab
    let own = |text: &'static str| if p.klipper { "" } else { text };
    let tolerance = job.settings.number(Process, "arcFittingTolerance");
    let mut w = Writer::default();
    w.raw(&format!(
        "; HEADER_BLOCK_START\n; Stralar Studio {}\n; Printer preset: {}\n; Filament preset: {}\n; Process preset: {}\n; total layer number: {count}\n; max_z_height: {:.2}\n; HEADER_BLOCK_END\n; EXECUTABLE_BLOCK_START",
        env!("CARGO_PKG_VERSION"), p.name, f.name, job.process.name, extent.top
    ));
    w.raw("G90\nM83\nG21");
    w.raw(&fill(p.start_gcode(), &values)?);
    w.raw(&fill(own(f.start_gcode()), &values)?);
    // Was der Ablauf auch hinterlässt: Ab hier gilt das
    w.raw(&format!(
        "G90\nG21\nM83\nM140 S{}\nM104 S{first}\nM190 S{}\nM109 S{first}\nG92 E0",
        bed.0, bed.0
    ));
    let (mut tool, mut changes) = (start, 0);
    let numbered = turns.iter().enumerate();
    let numbered = numbered.flat_map(|(n, t)| t.iter().enumerate().map(move |(i, l)| (n, i, l)));
    let mut done = 0.0f64;
    for (number, (turn, i, layer)) in numbered.enumerate() {
        let now = number + 1;
        // Daraus zeigt der Drucker, bei welcher Schicht er ist
        let tell = if p.klipper {
            format!("SET_PRINT_STATS_INFO TOTAL_LAYER={count} CURRENT_LAYER={now}")
        } else {
            format!("M73 L{now}\nM991 S0 P{number}")
        };
        w.raw(&format!(
            ";LAYER:{number}\n; layer num/total_layer_count: {now}/{count}\n{tell}"
        ));
        if i == 0 && turn > 0 {
            next_turn(&mut w, job, layer.sections[0].from, done, speed);
            if first != f.nozzle_temperature {
                w.raw(&format!("M104 S{first}"));
            }
            side_fan_off(&mut w, job);
        } else if i == 0 {
            // Zurückziehen, erst hoch, dann zum Teil
            let ([x, y, z], (e, back)) =
                (layer.sections[0].from, Head::new(job, start).retraction());
            w.raw(&format!(
                "G1 E{:.3} F{:.0}\nG1 Z{z:.3} F1200\nG1 X{x:.3} Y{y:.3} F{speed:.0}",
                -e,
                back * 60.0,
            ));
        }
        if i == 1 && first != f.nozzle_temperature {
            w.raw(&format!("M104 S{}", f.nozzle_temperature));
        }
        // Unter fertigen Teilen bliebe das Bett sonst für das nächste zu kalt
        if i == 1 && turn + 1 == turns.len() && bed.0 != bed.1 {
            w.raw(&format!("M140 S{}", bed.1));
        }
        if i == Cooling::new(job, f).off && f.side_fan.is_some_and(|v| v > 0.0) {
            side_fan(&mut w, job, tool);
        }
        for s in &layer.sections {
            if s.change {
                changes += 1;
                let [x, y, _] = s.from;
                let c = Change {
                    from: tool,
                    to: s.tool,
                    count: changes,
                    layer: i,
                    z: layer.z,
                    next: [x, y],
                };
                w.raw(&change(job, &values, &c).map_err(Error::Engine)?);
                w.forget();
                w.raw(&format!("G1 X{x:.3} Y{y:.3} F{speed:.0}"));
                tool = s.tool;
                f = variant(job, tool);
                if i >= Cooling::new(job, f).off {
                    side_fan(&mut w, job, tool);
                }
            }
            if bend {
                for piece in arcs(s.from, &s.acts, tolerance) {
                    w.piece(&piece);
                }
            } else {
                for a in &s.acts {
                    w.act(a);
                }
            }
        }
        done = done.max(layer.z);
    }
    for key in ["current_extruder", "current_filament_id"] {
        values.insert(key, (tool as f64).into());
    }
    w.raw(&fill(own(f.end_gcode()), &values)?);
    w.raw(&fill(p.end_gcode(), &values)?);
    w.raw("M106 S0");
    side_fan_off(&mut w, job);
    w.raw("M104 S0\nM140 S0\nM84\n; EXECUTABLE_BLOCK_END");
    Ok(w.finish())
}
