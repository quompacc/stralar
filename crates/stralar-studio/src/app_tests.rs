//! Bedient die Oberfläche ohne Fenster und prüft, was dabei herauskommt.

use super::*;
use crate::cutting::Hold;
use crate::state::{Way, Work};
use crate::theme::{DARK, LIGHT};
use std::path::Path;
use stralar_data::{Place, tabs};

const SIZE: [u32; 2] = [1360, 860];

pub struct Bench {
    pub app: App,
    pub gfx: Gfx,
    target: wgpu::Texture,
}

impl Bench {
    /// `None` auf Rechnern ganz ohne Grafik.
    pub fn new(theme: Theme) -> Option<Self> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let gfx = Gfx::new(&adapter, wgpu::TextureFormat::Rgba8Unorm).unwrap();
        let target = gfx.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: SIZE[0],
                height: SIZE[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Some(Self {
            app: App::new(theme),
            gfx,
            target,
        })
    }

    pub fn frame(&mut self) {
        let view = self.target.create_view(&Default::default());
        self.app
            .frame(&mut self.gfx, &view, SIZE, Some((14, 20)), &|| ());
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.app.ui.input.mouse = [x, y];
        self.app.ui.input.pressed = true;
        self.app.ui.input.down = true;
        self.frame();
        self.app.ui.input.released = true;
        self.app.ui.input.down = false;
        self.frame();
    }

    /// Klickt ein Werkzeug links oben an.
    pub fn tool(&mut self, name: &str) {
        let i = crate::view_tools::LIST.iter().position(|t| t.1 == name);
        self.click(80.0, 104.0 + 36.0 * i.expect("a tool") as f32);
    }

    pub fn write(&mut self, text: &str) {
        self.app.ui.input.typed.push_str(text);
        self.frame();
    }

    pub fn wait(&mut self) {
        while matches!(self.app.state.work, Work::Running { .. }) {
            self.app.state.collect();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Schreibt das Bild als PPM, wenn `STRALAR_BILDER` auf einen Ordner zeigt.
    pub fn picture(&mut self, name: &str) {
        self.app.ui.input.mouse = [-1.0; 2];
        self.frame();
        let Some(folder) = std::env::var_os("STRALAR_BILDER") else {
            return;
        };
        let row = (SIZE[0] * 4).next_multiple_of(256);
        let buffer = self.gfx.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIZE[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.gfx.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            self.target.size(),
        );
        self.gfx.queue.submit([e.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.gfx
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        let mut out = format!("P6 {} {} 255\n", SIZE[0], SIZE[1]).into_bytes();
        for line in data.chunks(row as usize) {
            out.extend(
                line[..SIZE[0] as usize * 4]
                    .chunks(4)
                    .flat_map(|p| [p[0], p[1], p[2]]),
            );
        }
        std::fs::write(Path::new(&folder).join(format!("{name}.ppm")), out).unwrap();
    }
}

/// Ein Tisch: vier Beine und eine Platte, braucht also Stützen.
pub fn table() -> Part {
    let mut mesh = Vec::new();
    let mut cuboid = |a: [f32; 3], b: [f32; 3]| {
        let p = |i: usize| -> [f32; 3] {
            std::array::from_fn(|k| if i >> k & 1 == 1 { b[k] } else { a[k] })
        };
        for q in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            mesh.push([p(q[0]), p(q[1]), p(q[2])]);
            mesh.push([p(q[0]), p(q[2]), p(q[3])]);
        }
    };
    for (x, y) in [(0.0, 0.0), (52.0, 0.0), (0.0, 32.0), (52.0, 32.0)] {
        cuboid([x, y, 0.0], [x + 8.0, y + 8.0, 24.5]);
    }
    cuboid([0.0, 0.0, 24.0], [60.0, 40.0, 30.0]);
    Part::new("Tisch".into(), mesh)
}

#[test]
fn the_voron_shows_only_what_it_can_do() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    let voron = crate::view_side::with_nozzle("Voron 350", 0.4).unwrap();
    b.app.state.set_printer(voron);
    b.app.state.add(table());
    b.app.state.look_at_parts();
    b.app.state.expert = true;
    b.app.state.tab = 1;
    b.picture("voron-profi");
    b.app.state.start(|| ());
    b.wait();
    let s = b.app.state.sliced.clone().expect("sliced");
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    b.app.state.page = Page::Preview;
    b.picture("voron-vorschau");
}

#[test]
fn every_page_draws_and_reacts() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.picture(&format!("{look}-leer"));
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.app.state.set(Place::Support, "enabled", true.into());
        b.picture(&format!("{look}-einfach"));
        b.click(1200.0, 130.0);
        assert!(b.app.ui.popup.is_some(), "the material list opens");
        b.picture(&format!("{look}-material"));
        b.click(300.0, 780.0);
        assert!(b.app.ui.popup.is_none(), "a click elsewhere closes it");
        // Oben rechts auf Profi
        b.click(1300.0, 32.0);
        assert!(b.app.state.expert);
        b.picture(&format!("{look}-profi"));
        b.app.state.tab = 1;
        b.picture(&format!("{look}-profi-reiter"));
        b.app.state.page = Page::Filament(1);
        b.app.state.candidate = Some(b.app.state.pick_of(1));
        b.picture(&format!("{look}-filament"));
        b.app.state.page = Page::Prepare;
        b.app.state.expert = false;
        b.app.state.start(|| ());
        while matches!(&b.app.state.work, Work::Running { progress, .. } if progress.percent() < 40)
        {
            std::thread::yield_now();
        }
        b.picture(&format!("{look}-rechnet"));
        b.wait();
        b.app.state.expert = true;
        let s = b.app.state.sliced.clone().expect("sliced");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(b.app.state.page, Page::Preview);
        b.picture(&format!("{look}-vorschau"));
        b.app.state.layer /= 2;
        b.picture(&format!("{look}-vorschau-halb"));
    }
}

#[test]
fn a_setting_can_be_typed_found_and_reset() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.expert = true;
    b.frame();
    b.click(1000.0, 348.0);
    b.write("Schichthöhe");
    assert_eq!(b.app.state.search, "Schichthöhe");
    let f = tabs()
        .iter()
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.fields)
        .find(|f| f.key == "layerHeight")
        .unwrap();
    // Erstes Treffer-Feld: rechts in der ersten Zeile unter der Überschrift
    b.click(1300.0, 454.0 + 10.0 + 44.0 + 22.0);
    b.write("0,16");
    b.app.ui.input.keys.push(Key::Enter);
    b.frame();
    assert_eq!(b.app.state.settings.number(f.place, &f.key), 0.16);
    assert!(b.app.state.settings.is_changed(f.place, &f.key));
    assert!(b.app.ui.edit.is_none());
}

#[test]
fn a_part_can_be_picked_moved_and_removed() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.add(table());
    b.app.state.selected = None;
    b.app.state.look_at_parts();
    b.frame();
    // Drehen geht erst mit einem ausgewählten Teil, der Knopf ist aber da
    b.tool("Drehen");
    assert!(b.app.state.message.take().is_some());
    b.frame();
    let middle = [470.0, 64.0 + 398.0];
    b.app.ui.input.mouse = middle;
    b.app.ui.input.pressed = true;
    b.app.ui.input.down = true;
    b.frame();
    assert_eq!(b.app.state.selected, Some(0));
    let before = b.app.state.parts[0].at;
    b.app.ui.input.mouse = [middle[0] + 80.0, middle[1]];
    b.frame();
    assert_ne!(b.app.state.parts[0].at, before);
    b.app.ui.input.down = false;
    b.app.ui.input.released = true;
    b.frame();
    let after = b.app.state.parts[0].at;
    b.app.ui.input.mouse = [middle[0] - 80.0, middle[1]];
    b.frame();
    assert_eq!(b.app.state.parts[0].at, after, "let go means let go");
    b.app.ui.input.keys.push(Key::Delete);
    b.frame();
    assert!(b.app.state.parts.is_empty());
}

/// Schneiden, Messen, Spiegeln und der Weg zurück, alles mit der Maus.
#[test]
fn the_tools_work_from_the_window() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.frame();
        let top = |b: &Bench, p: [f32; 3]| {
            let at = b.app.state.parts[0].at;
            let p = [at[0] + p[0], at[1] + p[1], p[2]];
            crate::mouse::on_screen(&b.app.state, b.app.area, p).unwrap()
        };
        b.tool("Schneiden");
        b.frame();
        assert_eq!(b.app.state.cut_place(0), 15.0, "the middle comes first");
        // Ein Klick auf die Vorderkante der Tischplatte legt den Schnitt dorthin
        let [x, y] = top(&b, [0.0, -20.0, 27.0]);
        b.click(x, y);
        assert!((b.app.state.cut_place(0) - 27.0).abs() < 0.5);
        b.app.state.cut_at = Some(12.0);
        b.picture(&format!("{look}-schneiden"));
        b.click(290.0, 194.0);
        assert_eq!(b.app.state.bond.hold, Hold::Pins);
        b.picture(&format!("{look}-stifte"));
        b.click(490.0, 150.0);
        assert_eq!(b.app.state.parts.len(), 3);
        assert_eq!(b.app.state.parts[0].size()[2].round(), 12.0);
        b.picture(&format!("{look}-geschnitten"));
        b.app.ui.input.keys.push(Key::Undo);
        b.frame();
        assert_eq!(b.app.state.parts.len(), 1);

        b.tool("Messen");
        for p in [[-30.0, -20.0, 30.0], [30.0, -20.0, 30.0]] {
            // Etwas daneben, aber noch auf der Platte: Der Punkt rastet an der Ecke ein
            let [x, y] = top(&b, [p[0] * 0.98, p[1] * 0.98, p[2]]);
            b.click(x, y);
        }
        let [p, q] = b.app.state.measured[..] else {
            panic!("two points");
        };
        assert!((p[0] - q[0]).abs() > 59.99 && (p[1] - q[1]).abs() < 0.01);
        b.picture(&format!("{look}-messen"));
        // Ziehen dreht nur den Blick, es setzt keinen Punkt
        b.app.ui.input.mouse = [470.0, 500.0];
        (b.app.ui.input.pressed, b.app.ui.input.down) = (true, true);
        b.frame();
        b.app.ui.input.mouse = [520.0, 500.0];
        b.frame();
        b.app.ui.input.down = false;
        b.frame();
        assert_eq!(b.app.state.measured, [p, q]);

        b.tool("Spiegeln");
        b.picture(&format!("{look}-spiegeln"));
        b.tool("Verdoppeln");
        b.tool("Verdoppeln");
        b.tool("Anordnen");
        assert!(b.app.state.parts.iter().all(|p| b.app.state.on_plate(p)));
        b.app.state.look_at_parts();
        b.picture(&format!("{look}-angeordnet"));
    }
}

/// Drucker, Material und die Ansicht bleiben beim Wechsel an ihrem Ort.
#[test]
fn everything_stays_in_its_place() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.add(table());
    b.frame();
    let area = b.app.area;
    assert_eq!(area.x, 0.0, "the sidebar is on the right");
    for expert in [false, true] {
        b.app.state.expert = expert;
        b.frame();
        assert_eq!(b.app.area, area);
        for (x, name) in [(1000.0, "printer"), (1200.0, "material")] {
            b.click(x, 130.0);
            assert_eq!(
                b.app.ui.popup.map(|p| p.0),
                Some(crate::widgets::ui_id(name))
            );
            b.click(500.0, 830.0);
            assert!(b.app.ui.popup.is_none());
        }
    }
    b.app.state.page = Page::Filament(0);
    b.frame();
    assert_eq!(b.app.area, area);
}

/// Stützen und Naht malen, in der Berechnung ankommen und wieder zurück.
#[test]
fn supports_and_seams_can_be_painted() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.frame();
        let at = |b: &Bench, p: [f32; 3]| {
            let c = b.app.state.parts[0].at;
            let p = [c[0] + p[0], c[1] + p[1], p[2]];
            crate::mouse::on_screen(&b.app.state, b.app.area, p).unwrap()
        };
        let is_painted = |b: &Bench, c| b.app.state.parts[0].is_painted(c);
        b.tool("Stützen malen");
        let [x, y] = at(&b, [0.0, 0.0, 30.0]);
        b.click(x, y);
        assert!(
            !is_painted(&b, Coat::Support),
            "nothing holds up a top side"
        );
        assert!(b.app.state.message.take().is_some());
        // Von unten geschaut und mit der Maus über die Unterseite gezogen
        b.app.state.camera.pitch = -0.5;
        b.app.state.brush_size = 12.0;
        b.app.ui.input.mouse = at(&b, [-18.0, 0.0, 24.0]);
        (b.app.ui.input.pressed, b.app.ui.input.down) = (true, true);
        b.frame();
        b.app.ui.input.mouse = at(&b, [18.0, 0.0, 24.0]);
        b.frame();
        b.app.ui.input.mouse = at(&b, [18.0, 4.0, 24.0]);
        b.frame();
        b.app.ui.input.down = false;
        b.frame();
        let held: f32 = b.app.state.parts[0]
            .painted(Coat::Support, Mark::Here)
            .map(|[a, b, c]| {
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
            })
            .sum();
        assert!(held > 400.0, "one stroke without gaps: {held}");
        b.picture(&format!("{look}-stuetzen-malen"));

        b.app.state.look_at_parts();
        b.tool("Naht malen");
        b.app.state.brush_way = Way::Face;
        let [x, y] = at(&b, [0.0, -20.0, 27.0]);
        b.click(x, y);
        assert!(is_painted(&b, Coat::Seam));
        b.app.state.brush_way = Way::Brush;
        b.app.state.brush = Some(Mark::Never);
        let [x, y] = at(&b, [10.0, -20.0, 27.0]);
        b.click(x, y);
        b.picture(&format!("{look}-naht-malen"));

        b.app.state.start(|| ());
        b.wait();
        let s = b.app.state.sliced.clone().expect("sliced");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        b.picture(&format!("{look}-bemalt-vorschau"));
        b.app.state.page = Page::Prepare;
        for _ in 0..3 {
            b.app.state.undo();
        }
        assert!(!is_painted(&b, Coat::Seam) && !is_painted(&b, Coat::Support));
    }
}

#[test]
fn the_simple_view_chooses_the_infill() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.frame();
    let now = |b: &Bench| {
        let v = b
            .app
            .state
            .settings
            .get(Place::Process, "sparseInfillPattern");
        v.as_str().unwrap().to_owned()
    };
    // Mittlere Kachel der unteren Reihe
    b.click(1150.0, 564.0);
    assert_eq!(now(&b), "gyroid");
    b.app.state.reset_or_bring_back();
    assert_ne!(now(&b), "gyroid");
}

#[test]
fn a_running_calculation_can_be_stopped_at_its_bar() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    b.app.state.add(table());
    b.app.state.start(|| ());
    b.frame();
    let r = crate::view_side::main_button(rect(940.0, 64.0, 420.0, SIZE[1] as f32 - 64.0));
    b.click(r.x + 40.0, r.y + 24.0);
    assert!(matches!(b.app.state.work, Work::Running { .. }));
    b.click(r.right() - 40.0, r.y + 24.0);
    assert!(matches!(b.app.state.work, Work::Idle));
}

#[test]
fn text_and_joining_work_from_the_window() {
    for (theme, look) in [(DARK, "dunkel"), (LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.add(table());
        b.app.state.look_at_parts();
        b.frame();
        let own = b.app.state.parts[0].triangles();
        let at = b.app.state.parts[0].at;
        let on =
            |b: &Bench, p: [f32; 3]| crate::mouse::on_screen(&b.app.state, b.app.area, p).unwrap();
        b.tool("Text");
        b.click(300.0, 106.0);
        b.write("Größe 8");
        assert_eq!(b.app.state.lettering.words, "Größe 8");
        let [x, y] = on(&b, [at[0], at[1], 30.0]);
        b.click(x, y);
        assert!(b.app.state.lettering.on.is_some());
        b.picture(&format!("{look}-text"));
        b.click(480.0, 241.0);
        assert!(b.app.state.parts[0].triangles() > own);
        assert!((b.app.state.parts[0].size()[2] - 31.0).abs() < 1e-3);
        b.picture(&format!("{look}-text-fertig"));
        // Kleiner und vertieft vorne in die Kante der Tischplatte
        (b.app.state.lettering.size, b.app.state.lettering.sunk) = (3.5, true);
        let [x, y] = on(&b, [at[0], at[1] - 20.0, 27.5]);
        b.click(x, y);
        b.picture(&format!("{look}-text-kante"));
        let before = b.app.state.parts[0].triangles();
        b.click(480.0, 241.0);
        assert!(b.app.state.parts[0].triangles() > before);
        assert_eq!(b.app.state.parts[0].size()[1].round(), 40.0);
        // Ein zweites Teil hinein, beide überlappen sich
        b.app.state.add(table());
        b.app.state.parts[1].at = [at[0] + 25.0, at[1] - 15.0];
        b.app.state.edit(1, |p| p.lift = 12.0);
        b.tool("Bewegen");
        b.picture(&format!("{look}-höhe"));
        assert!(b.app.state.job().obstacle().unwrap().contains("schwebt"));
        b.app.state.selected = Some(0);
        b.tool("Kombinieren");
        // Mittleres Feld: abziehen
        b.click(350.0, 152.0);
        b.picture(&format!("{look}-verrechnen"));
        b.click(480.0, 195.0);
        assert_eq!(b.app.state.parts.len(), 1);
        assert_eq!(b.app.state.message, None);
        b.picture(&format!("{look}-verrechnet"));
        b.app.state.start(|| ());
        b.wait();
        let s = b.app.state.sliced.clone().expect("sliced");
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        b.picture(&format!("{look}-text-vorschau"));
    }
}

#[test]
fn nothing_overlaps_in_the_smallest_window() {
    let Some(mut b) = Bench::new(DARK) else {
        return;
    };
    // Bei dieser Vergrößerung bleiben 1079 × 683 Punkte, das kleinste Fenster
    b.app.ui.scale = 1.26;
    for _ in 0..9 {
        b.app.state.add(table());
    }
    b.app.state.selected = Some(0);
    for (tool, look) in [(Tool::Move, "bewegen"), (Tool::Text, "text")] {
        b.app.state.tool = tool;
        b.picture(&format!("dunkel-klein-{look}"));
        let area = b.app.area;
        let edge = crate::view_tools::free_until(&b.app.state, area);
        let panel = edge + 8.0 + crate::view_tools::height(tool);
        assert!(panel <= area.bottom() - 60.0, "above the views");
        assert!(edge - area.y > 200.0, "room for some parts");
    }
}

#[test]
fn the_build_plate_is_chosen_at_the_top_of_both_views() {
    use stralar_data::Plate;
    for (expert, theme, look) in [(false, DARK, "dunkel"), (true, LIGHT, "hell")] {
        let Some(mut b) = Bench::new(theme) else {
            return;
        };
        b.app.state.expert = expert;
        b.app.state.add(table());
        b.frame();
        b.app.state.start(|| ());
        b.wait();
        let heat = |b: &Bench| {
            b.app
                .state
                .sliced
                .as_ref()
                .unwrap()
                .gcode
                .contains("G29.1 Z-0.04")
        };
        assert!(heat(&b), "the textured plate needs its own distance");
        b.app.state.page = Page::Prepare;
        b.app.state.device.out.cleared = true;
        b.click(1150.0, 196.0);
        b.picture(&format!("{look}-platte"));
        // Zweite Zeile der offenen Liste
        b.click(1150.0, 290.0);
        assert_eq!(b.app.state.plate, Plate::Hot);
        assert!(b.app.state.sliced.is_none() && !b.app.state.device.out.cleared);
        b.app.state.start(|| ());
        b.wait();
        assert!(!heat(&b));
    }
}
