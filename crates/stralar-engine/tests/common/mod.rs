//! Teile und Aufträge für die Tests.

use stralar_data::{FilamentLibrary, Plate, Printer, Settings, printers, processes};
use stralar_engine::{Job, Slot};
use stralar_mesh::{Part, Triangle};

pub fn boxed(min: [f32; 3], max: [f32; 3]) -> Vec<Triangle> {
    let p = |i: usize| -> [f32; 3] {
        std::array::from_fn(|a| if i >> a & 1 == 1 { max[a] } else { min[a] })
    };
    [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ]
    .iter()
    .flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]])
    .collect()
}

/// Ein Tisch auf einem Bein, die Platte hängt über.
fn table() -> Part {
    let mut t = boxed([-5.0, -5.0, 0.0], [5.0, 5.0, 12.0]);
    t.extend(boxed([-20.0, -10.0, 12.0], [20.0, 10.0, 15.0]));
    let mut part = Part::new("Tisch".into(), t);
    part.at = [120.0, 130.0];
    part
}

pub fn job(printer: &'static Printer) -> Job {
    let process = processes()
        .iter()
        .find(|p| {
            Some(&p.id) == printer.default_process_id.as_ref() && p.printers.contains(&printer.id)
        })
        .or_else(|| {
            processes()
                .iter()
                .find(|p| p.printers.contains(&printer.id))
        })
        .unwrap();
    let lib = FilamentLibrary::get();
    let find = |name: &str| Slot {
        filament: lib.find("Generic", name).unwrap(),
        own: None,
        color: [40, 90, 200],
    };
    let mut part = table();
    part.at = [printer.bed_size.x / 2.0, printer.bed_size.y / 2.0];
    Job {
        printer,
        plate: Plate::Textured,
        process,
        settings: Settings::new(process),
        slots: vec![find("PETG"), find("PLA")],
        model_slot: 0,
        parts: vec![part],
        tower_at: None,
    }
}

pub fn printer(id: &str) -> &'static Printer {
    printers().iter().find(|p| p.id == id).unwrap()
}
