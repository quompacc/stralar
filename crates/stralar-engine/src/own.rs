//! Rechnet einen Druck mit dem eigenen Kern, vom Modell bis zum G-Code.

use crate::Job;
use crate::cool::Cooling;
use crate::head::{Head, Layer};
use crate::job::tool_order;
use crate::params::packed;
use crate::run::{Cancel, Error, Sliced, finish, machine};
use crate::values::{Extent, values};
use stralar_core::{Sample, cut, heights, order, plan};
use stralar_data::Variant;
use stralar_gcode::{Kind, Writer, fill_in};
use stralar_mesh::Triangle;

/// Tempo der Fahrt zum ersten Punkt in mm/s.
const ARRIVAL: f64 = 300.0;

/// Rechnet einen Druck aus einem Material. Läuft im Hintergrund, darf also dauern.
///
/// Das Programm nutzt noch [`crate::slice`]. Was hier fehlt, steht in `docs/KERN.md`.
pub fn slice_own(job: &Job, cancel: &Cancel) -> Result<Sliced, Error> {
    if let Some(reason) = job.obstacle() {
        return Err(Error::Obstacle(reason));
    }
    if tool_order(job.model_slot, &job.settings, job.slots.len()).len() > 1 {
        return Err(Error::Obstacle(
            "Mehrere Materialien gehen noch nicht".into(),
        ));
    }
    let filament = job.slots[job.model_slot].filament();
    let f = filament
        .for_printer(&job.printer.id)
        .ok_or_else(|| Error::Obstacle("Filament passt nicht zum Drucker".into()))?;
    let mut head = Head::new(job, f);
    let layers = layers(job, f, &mut head, cancel)?;
    let raw = write(job, f, &filament.material, &head, &layers)?;
    Ok(finish(job, &raw))
}

/// Höhe über dem Bett und Bewegungen jeder Schicht, gekühlt.
fn layers(
    job: &Job,
    f: &Variant,
    head: &mut Head,
    cancel: &Cancel,
) -> Result<Vec<(f64, Layer)>, Error> {
    let stop = || cancel.is_cancelled();
    let triangles: Vec<Triangle> = job.parts.iter().flat_map(|p| p.placed()).collect();
    let p = packed(job.params(), f64::from(job.printer.nozzle_diameter));
    let top = triangles.iter().flatten().map(|p| p[2]).fold(0.0, f32::max);
    let heights = heights(f64::from(top), p.first_layer_height, p.layer_height);
    let cuts = cut(&triangles, &heights, Sample::Middle, &stop).ok_or(Error::Cancelled)?;
    let plans = plan(&cuts, &p, &stop).ok_or(Error::Cancelled)?;
    let steps = order(&plans, &p, &stop).ok_or(Error::Cancelled)?;
    let (cooling, machine) = (Cooling::new(job, f), machine(job));
    let mut out = Vec::with_capacity(steps.len());
    for (i, (l, steps)) in plans.iter().zip(&steps).enumerate() {
        if stop() {
            return Err(Error::Cancelled);
        }
        let mut layer = head.layer(i, l.z, l.height, steps);
        cooling.apply(i, layer.from, &mut layer.acts, &machine);
        out.push((l.z, layer));
    }
    if out.iter().all(|(_, l)| l.acts.is_empty()) {
        return Err(Error::Obstacle("Das Teil ist zu klein zum Drucken".into()));
    }
    Ok(out)
}

/// Kleinster und größter gedruckter Punkt einer Schicht.
fn extent(layer: &Layer) -> [[f64; 2]; 2] {
    let mut out = [[f64::MAX; 2], [f64::MIN; 2]];
    for a in layer.acts.iter().filter(|a| a.kind != Kind::Travel) {
        for i in 0..2 {
            out[0][i] = out[0][i].min(a.to[i]);
            out[1][i] = out[1][i].max(a.to[i]);
        }
    }
    out
}

fn write(
    job: &Job,
    f: &Variant,
    material: &str,
    head: &Head,
    layers: &[(f64, Layer)],
) -> Result<String, Error> {
    let p = job.printer;
    let bed = f
        .bed(job.plate)
        .ok_or_else(|| Error::Obstacle("Filament passt nicht zur Platte".into()))?;
    let extent = Extent {
        first: extent(&layers[0].1),
        top: layers.iter().map(|l| l.0).fold(0.0, f64::max),
    };
    let values = values(job, f, material, bed, &extent);
    let fill = |text: &str| fill_in(text, &values).map_err(Error::Engine);
    let (first, rest) = (f.nozzle_temperature_initial_layer, f.nozzle_temperature);
    let count = layers.len();
    let mut w = Writer::default();
    w.raw(&format!(
        "; HEADER_BLOCK_START\n; Stralar Studio {}\n; Printer preset: {}\n; Filament preset: {}\n; Process preset: {}\n; total layer number: {count}\n; max_z_height: {:.2}\n; HEADER_BLOCK_END\n; EXECUTABLE_BLOCK_START",
        env!("CARGO_PKG_VERSION"), p.name, f.name, job.process.name, extent.top
    ));
    w.raw("G90\nM83\nG21");
    w.raw(&fill(p.start_gcode())?);
    w.raw(&fill(f.start_gcode())?);
    // Was der Ablauf auch hinterlässt: Ab hier gilt das
    w.raw(&format!(
        "G90\nG21\nM83\nM140 S{}\nM104 S{first}\nM190 S{}\nM109 S{first}\nG92 E0",
        bed.0, bed.0
    ));
    let off = Cooling::new(job, f).off;
    let side = f.side_fan.filter(|v| p.side_fan && *v > 0.0);
    for (i, (_, layer)) in layers.iter().enumerate() {
        w.raw(&format!(
            ";LAYER:{i}\n; layer num/total_layer_count: {}/{count}\nM73 L{}\nM991 S0 P{i}",
            i + 1,
            i + 1
        ));
        if i == 0 {
            // Zurückziehen, erst hoch, dann zum Teil
            let ([x, y, z], (e, speed)) = (layer.from, head.retraction());
            w.raw(&format!(
                "G1 E{:.3} F{:.0}\nG1 Z{z:.3} F1200\nG1 X{x:.3} Y{y:.3} F{:.0}",
                -e,
                speed * 60.0,
                job.printer.motion.speed_xy.min(ARRIVAL) * 60.0
            ));
        }
        if i == 1 && first != rest {
            w.raw(&format!("M104 S{rest}"));
        }
        if i == 1 && bed.0 != bed.1 {
            w.raw(&format!("M140 S{}", bed.1));
        }
        if let Some(share) = side.filter(|_| i == off) {
            w.raw(&format!("M106 P2 S{:.0}", share * 255.0));
        }
        for a in &layer.acts {
            w.act(a);
        }
    }
    w.raw(&fill(f.end_gcode())?);
    w.raw(&fill(p.end_gcode())?);
    w.raw("M106 S0");
    if side.is_some() {
        w.raw("M106 P2 S0");
    }
    w.raw("M104 S0\nM140 S0\nM84\n; EXECUTABLE_BLOCK_END");
    Ok(w.finish())
}
