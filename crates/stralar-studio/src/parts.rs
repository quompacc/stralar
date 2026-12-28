//! Alles, was mit den Teilen auf der Platte geschieht, und der Weg zurück.

use crate::arrange::{Area, GAP, arrange, overlap};
use crate::state::{Page, State, Way};
use std::path::PathBuf;
use stralar_data::Place;
use stralar_mesh::{Brush, Coat, Hit, Mark, Part, Point, load_3mf, load_stl};

/// Wie viele Schritte sich zurücknehmen lassen.
const STEPS: usize = 50;

/// Die Teile vor einer Änderung. Die Netze selbst werden dabei nicht kopiert.
type Before = (Vec<Part>, Option<usize>);

/// Was sich zurücknehmen und wiederholen lässt.
#[derive(Default)]
pub struct History {
    past: Vec<Before>,
    future: Vec<Before>,
    /// Laufende Eingabe: Jede Ziffer in einem Feld gehört zum selben Schritt.
    going: Option<(&'static str, usize)>,
}

impl History {
    pub fn can(&self) -> [bool; 2] {
        [!self.past.is_empty(), !self.future.is_empty()]
    }

    /// Die nächste Änderung ist wieder ein eigener Schritt.
    pub fn settle(&mut self) {
        self.going = None;
    }
}

/// Welche Hälfte nach dem Schneiden bleibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Both,
    Low,
    High,
}

impl State {
    pub fn remember(&mut self) {
        let h = &mut self.history;
        h.past.push((self.parts.clone(), self.selected));
        if h.past.len() > STEPS {
            h.past.remove(0);
        }
        h.future.clear();
        h.going = None;
    }

    /// Wie `remember`, aber aufeinanderfolgende Änderungen derselben Art zählen als eine.
    pub fn remember_once(&mut self, what: &'static str, i: usize) {
        if self.history.going != Some((what, i)) {
            self.remember();
            self.history.going = Some((what, i));
        }
    }

    pub fn undo(&mut self) {
        if let Some(old) = self.history.past.pop() {
            let now = self.bring_back(old);
            self.history.future.push(now);
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.future.pop() {
            let now = self.bring_back(next);
            self.history.past.push(now);
        }
    }

    fn bring_back(&mut self, (parts, selected): Before) -> Before {
        let now = (std::mem::replace(&mut self.parts, parts), self.selected);
        self.selected = selected;
        self.partner = None;
        self.history.going = None;
        self.parts_changed();
        now
    }

    pub fn load(&mut self, path: PathBuf) {
        let name = path
            .file_stem()
            .map_or_else(|| "Teil".into(), |s| s.to_string_lossy().into_owned());
        let read = std::fs::read(&path).map_err(|e| e.to_string());
        if let Err(e) = read.and_then(|b| self.open(&name, &b)) {
            self.message = Some(format!("{name}: {e}"));
        }
    }

    /// Nimmt den Inhalt einer Datei auf. Was es ist, sagt der Inhalt, nicht die Endung.
    fn open(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if !bytes.starts_with(b"PK") {
            let mesh = load_stl(bytes).map_err(|e| e.to_string())?;
            self.add(Part::new(name.into(), mesh));
            return Ok(());
        }
        let mut found = load_3mf(bytes).map_err(|e| e.to_string())?;
        let alone = found.parts.len() == 1;
        for p in &mut found.parts {
            if alone || p.name.is_empty() {
                p.name = name.into();
            }
        }
        self.add_all(found.parts);
        let lost = match (found.paint_lost, found.helpers_lost) {
            (true, true) => Some("Bemalung und Hilfskörper"),
            (true, false) => Some("Bemalung"),
            (false, true) => Some("Hilfskörper"),
            _ => None,
        };
        if let (Some(what), None) = (lost, &self.message) {
            self.message = Some(format!("{what} aus der Datei nicht übernommen"));
        }
        Ok(())
    }

    pub fn add(&mut self, part: Part) {
        self.add_all(vec![part]);
    }

    /// Legt mehrere Teile in einem Schritt dazu.
    fn add_all(&mut self, parts: Vec<Part>) {
        self.remember();
        let first = self.parts.is_empty();
        let mut fits = true;
        for p in parts {
            fits &= self.put(p);
        }
        self.page = Page::Prepare;
        if first {
            self.look_at_parts();
        }
        self.parts_changed();
        self.tell_room(fits);
    }

    fn tell_room(&mut self, fits: bool) {
        if !fits {
            self.message = Some("Kein Platz mehr auf der Platte".into());
        }
    }

    /// Legt ein Teil dazu und wählt es aus. `false`, wenn es neben der Platte liegt.
    fn put(&mut self, mut part: Part) -> bool {
        let place = self.free_place(part.size());
        part.at = place.unwrap_or_else(|| self.beside(part.size()));
        self.parts.push(part);
        self.selected = Some(self.parts.len() - 1);
        place.is_some()
    }

    /// Rechtecke der Platte, auf denen nichts liegen darf.
    fn blocked(&self) -> Vec<Area> {
        let corner = &self.printer.bed_exclude_area;
        let edge = |i: usize, f: fn(f32, f32) -> f32| corner.iter().map(|p| p[i]).reduce(f);
        match (
            edge(0, f32::min),
            edge(1, f32::min),
            edge(0, f32::max),
            edge(1, f32::max),
        ) {
            (Some(a), Some(b), Some(c), Some(d)) => vec![[a, b, c, d]],
            _ => Vec::new(),
        }
    }

    /// Abstand zwischen Teilen. Teil für Teil muss der Druckkopf dazwischenpassen.
    fn gap(&self) -> f32 {
        if self.settings.get(Place::Process, "printSequence") == "by object" {
            self.printer.clearance.radius + 1.0
        } else {
            GAP
        }
    }

    /// Ein freier Platz, möglichst nah an der Mitte.
    fn free_place(&self, size: [f32; 3]) -> Option<[f32; 2]> {
        let bed = [self.printer.bed_size.x, self.printer.bed_size.y];
        let mid = bed.map(|b| b / 2.0);
        let half = [size[0] / 2.0, size[1] / 2.0];
        let (taken, blocked) = (
            self.parts.iter().map(area).collect::<Vec<_>>(),
            self.blocked(),
        );
        let gap = self.gap();
        let free = |at: [f32; 2]| {
            let a = [
                at[0] - half[0],
                at[1] - half[1],
                at[0] + half[0],
                at[1] + half[1],
            ];
            !taken.iter().any(|b| overlap(&a, b, gap))
                && !blocked.iter().any(|b| overlap(&a, b, 0.0))
        };
        // Etwas zu Großes darf in die Mitte: Dort sieht man, was übersteht
        if free(mid) || self.parts.is_empty() {
            return Some(mid);
        }
        let mut best: Option<([f32; 2], f32)> = None;
        let mut y = half[1] + 4.0;
        while y <= bed[1] - half[1] - 4.0 {
            let mut x = half[0] + 4.0;
            while x <= bed[0] - half[0] - 4.0 {
                let d = (x - mid[0]).hypot(y - mid[1]);
                if best.is_none_or(|b| d < b.1) && free([x, y]) {
                    best = Some(([x, y], d));
                }
                x += 5.0;
            }
            y += 5.0;
        }
        best.map(|b| b.0)
    }

    /// Rechts neben der Platte, hinter allem, was dort schon liegt.
    fn beside(&self, size: [f32; 3]) -> [f32; 2] {
        let bed = &self.printer.bed_size;
        let edge = self
            .parts
            .iter()
            .map(|p| p.bounds().max[0])
            .fold(bed.x, f32::max);
        [edge + 10.0 + size[0] / 2.0, bed.y / 2.0]
    }

    pub fn arrange(&mut self) {
        self.remember();
        let sizes: Vec<_> = self
            .parts
            .iter()
            .map(|p| [p.size()[0], p.size()[1]])
            .collect();
        let bed = [self.printer.bed_size.x, self.printer.bed_size.y];
        let places = arrange(&sizes, bed, &self.blocked(), self.gap());
        let mut edge = bed[0];
        let mut left = 0;
        for ((p, at), size) in self.parts.iter_mut().zip(places).zip(sizes) {
            p.at = at.unwrap_or_else(|| {
                left += 1;
                edge += 10.0 + size[0];
                [edge - size[0] / 2.0, bed[1] / 2.0]
            });
        }
        self.parts_changed();
        if left > 0 {
            let what = if left == 1 {
                "Teil passt"
            } else {
                "Teile passen"
            };
            self.message = Some(format!("{left} {what} nicht mehr auf die Platte"));
        }
    }

    pub fn remove(&mut self, i: usize) {
        self.remember();
        self.parts.remove(i);
        self.partner = None;
        self.selected = None;
        self.parts_changed();
    }

    pub fn copy(&mut self, i: usize) {
        let part = self.parts[i].clone();
        self.add(part);
    }

    /// Ändert ein Teil in einem Schritt.
    pub fn edit(&mut self, i: usize, f: impl FnOnce(&mut Part)) {
        self.remember();
        f(&mut self.parts[i]);
        self.parts_changed();
    }

    /// Ändert ein Teil aus einem Eingabefeld heraus.
    pub fn edit_typed(&mut self, field: &'static str, i: usize, f: impl FnOnce(&mut Part)) {
        self.remember_once(field, i);
        f(&mut self.parts[i]);
        self.parts_changed();
    }

    /// Stelle des Schnitts, gemessen ab der unteren, linken oder vorderen Kante des Teils.
    pub fn cut_place(&self, i: usize) -> f32 {
        let most = self.parts[i].size()[self.cut_axis];
        self.cut_at.unwrap_or(most / 2.0).clamp(0.0, most)
    }

    pub fn cut(&mut self, i: usize) {
        let part = &self.parts[i];
        let at = part.bounds().min[self.cut_axis] + self.cut_place(i);
        let halves = match part.split(self.cut_axis, at) {
            Ok(h) => h,
            Err(e) => return self.message = Some(e.to_string()),
        };
        self.remember();
        let [mut low, mut high] = halves;
        let mut fits = true;
        if self.cut_keep == Keep::Both {
            let names = CUT_SIDES[self.cut_axis];
            low.name = format!("{} {}", low.name, names[0].to_lowercase());
            high.name = format!("{} {}", high.name, names[1].to_lowercase());
        }
        match self.cut_keep {
            Keep::High => self.parts[i] = high,
            Keep::Low => self.parts[i] = low,
            Keep::Both => {
                self.parts[i] = low;
                // Aneinander gedruckt wären die Hälften wieder eins
                fits = self.put(high);
            }
        }
        self.selected = Some(i);
        self.cut_at = None;
        if self.cut_keep == Keep::Both {
            self.look_at_parts();
        }
        self.parts_changed();
        self.tell_room(fits);
    }

    /// Malt auf Teil `i` an der getroffenen Stelle, von `look` aus gesehen.
    pub fn paint(&mut self, coat: Coat, i: usize, at: Point, look: Point, hit: &Hit) {
        if !self.parts[i].can_paint(coat, hit.index) {
            return;
        }
        let mark = match coat {
            Coat::Color => self.ink.map(Mark::Color),
            _ => self.brush,
        };
        let radius = self.brush_size / 2.0;
        self.remember_once("paint", i);
        match self.brush_way {
            Way::Part if coat == Coat::Color => self.parts[i].color = self.ink,
            Way::Brush => {
                if !self.parts[i].dab(coat, at, look, Brush { radius, mark }) {
                    return;
                }
            }
            _ => self.parts[i].flood(coat, hit.index, mark),
        }
        self.paint_version += 1;
        let on = self.settings.is_on(Place::Support, "enabled");
        if coat == Coat::Support && !on && !self.settings.is_changed(Place::Support, "type") {
            // Wie beim Einschalten: Bäume lassen sich am leichtesten lösen
            self.settings.set(Place::Support, "type", "tree".into());
        }
        self.changed();
        if let (Coat::Color, Some(k)) = (coat, self.ink) {
            let [ink, own] = [usize::from(k), self.slot_of(&self.parts[i])];
            let [ink, own] = [ink, own].map(|k| &self.slots[k]);
            if !ink.sticks_to(own) {
                let [a, b] = [ink, own].map(|s| &s.filament().material);
                self.message = Some(format!("{a} hält nicht auf {b}"));
            }
        }
        if coat == Coat::Support && !on && mark == Some(Mark::Never) {
            self.message = Some("Wirkt erst mit eingeschalteten Stützen".into());
        }
    }

    /// Nimmt die Bemalung von allen Teilen, bei Farben auch das eigene Material.
    pub fn wipe(&mut self, coat: Coat) {
        let own = |p: &Part| coat == Coat::Color && p.color.is_some();
        if self.parts.iter().any(|p| p.is_painted(coat) || own(p)) {
            self.remember();
            for p in &mut self.parts {
                p.wipe(coat);
                if coat == Coat::Color {
                    p.color = None;
                }
            }
            self.paint_version += 1;
            self.changed();
        }
    }

    pub fn on_plate(&self, p: &Part) -> bool {
        let (b, bed) = (p.bounds(), &self.printer.bed_size);
        b.min[0] >= 0.0
            && b.min[1] >= 0.0
            && b.max[0] <= bed.x
            && b.max[1] <= bed.y
            && b.max[2] <= bed.z
    }
}

/// Namen der beiden Hälften je Achse, die kleinere Seite zuerst.
pub const CUT_SIDES: [[&str; 2]; 3] = [["Links", "Rechts"], ["Vorne", "Hinten"], ["Unten", "Oben"]];

fn area(p: &Part) -> Area {
    let b = p.bounds();
    [b.min[0], b.min[1], b.max[0], b.max[1]]
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Ein Klotz aus zwölf Dreiecken.
    pub fn block(size: [f32; 3]) -> Part {
        let p = |i: usize| -> [f32; 3] {
            std::array::from_fn(|k| if i >> k & 1 == 1 { size[k] } else { 0.0 })
        };
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let mesh = quads.iter().flat_map(|q| {
            let q = q.map(p);
            [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
        });
        Part::new("Klotz".into(), mesh.collect())
    }

    fn places(s: &State) -> Vec<[f32; 2]> {
        s.parts.iter().map(|p| p.at).collect()
    }

    #[test]
    fn every_step_can_be_taken_back_and_repeated() {
        let mut s = State::new();
        s.add(block([30.0, 20.0, 10.0]));
        s.copy(0);
        s.edit(1, |p| p.turn(0, 90.0));
        for x in ["1", "12", "123"] {
            s.edit_typed("x", 1, |p| p.at[0] = x.parse().unwrap());
        }
        s.arrange();
        s.remove(0);
        let end = places(&s);
        let mut seen = Vec::new();
        while s.history.can()[0] {
            s.undo();
            seen.push(places(&s));
        }
        assert_eq!(seen.len(), 6, "typing a number is one step");
        assert!(s.parts.is_empty());
        while s.history.can()[1] {
            s.redo();
        }
        assert_eq!(places(&s), end);
        s.undo();
        s.copy(0);
        assert_eq!(s.history.can(), [true, false]);
    }

    #[test]
    fn several_parts_from_one_file_are_one_step() {
        let mut s = State::new();
        s.add_all(vec![block([30.0, 20.0, 10.0]), block([20.0, 20.0, 5.0])]);
        assert_eq!((s.parts.len(), s.message.take()), (2, None));
        assert!(!overlap(&area(&s.parts[0]), &area(&s.parts[1]), 1.0));
        s.undo();
        assert!(s.parts.is_empty());
        // Der Inhalt entscheidet, und ein Fehler lässt die Platte, wie sie ist
        assert!(s.open("Teil", b"PK\x03\x04 kein Archiv").is_err());
        assert!(s.open("Teil", b"irgendwas").is_err());
        assert!(s.parts.is_empty());
    }

    #[test]
    fn cutting_keeps_what_was_asked_for() {
        for (keep, heights) in [
            (Keep::Both, vec![4.0, 6.0]),
            (Keep::Low, vec![4.0]),
            (Keep::High, vec![6.0]),
        ] {
            let mut s = State::new();
            s.add(block([30.0, 20.0, 10.0]));
            (s.cut_keep, s.cut_at) = (keep, Some(4.0));
            s.cut(0);
            let got: Vec<f32> = s.parts.iter().map(|p| p.size()[2].round()).collect();
            assert_eq!(got, heights);
            assert!(s.parts.iter().all(|p| s.on_plate(p)));
            if keep == Keep::Both {
                assert!(!overlap(&area(&s.parts[0]), &area(&s.parts[1]), 1.0));
                assert_eq!(s.parts[1].name, "Klotz oben");
            }
            s.undo();
            assert_eq!(s.parts.len(), 1);
            assert_eq!(s.parts[0].size()[2].round(), 10.0);
        }
    }

    #[test]
    fn what_has_no_room_lies_beside_the_plate() {
        let mut s = State::new();
        for _ in 0..3 {
            s.add(block([150.0, 120.0, 10.0]));
        }
        s.arrange();
        assert!(s.message.is_some());
        let good = s.parts.iter().filter(|p| s.on_plate(p)).count();
        assert_eq!(good, 2);
        assert!(s.job().obstacle().is_some());
    }

    #[test]
    fn one_by_one_leaves_room_for_the_head() {
        let mut s = State::new();
        let by_object = serde_json::json!("by object");
        s.set(Place::Process, "printSequence", by_object);
        for _ in 0..3 {
            s.add(block([20.0, 20.0, 10.0]));
        }
        assert_eq!(s.job().obstacle(), None);
        s.parts[0].at = s.parts[1].at.map(|v| v + 30.0);
        assert!(s.job().obstacle().unwrap().contains("Abstand"));
        s.arrange();
        assert_eq!(s.job().obstacle(), None);
    }
}
