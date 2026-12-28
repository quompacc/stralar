use crate::clear::collisions;
use crate::read::Program;

/// Was der Drucker darf.
#[derive(Debug, Clone)]
pub struct Limits {
    pub printer: String,
    pub bed: [f32; 3],
    /// Fläche, in die nicht gedruckt werden darf (Ecken).
    pub excluded: Vec<[f32; 2]>,
    /// Platz um die Düse und Höhe der Führungsstangen über ihr.
    pub head: [f32; 2],
    /// Der Startablauf muss den Drucker referenzieren.
    pub needs_home: bool,
    /// Höchste Temperatur von Düse und Bett.
    pub hottest: [f32; 2],
    /// Der Drucker läuft mit Klipper. Dann sind nur Befehle erlaubt, die er kennt.
    pub klipper: bool,
}

/// Ein Grund, nicht zu drucken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    /// Zeile im G-Code, ab 1.
    pub line: Option<u32>,
}

/// Heißer darf es nirgends werden, Düse und Bett.
pub const HOTTEST: [f32; 2] = [350.0, 130.0];
/// Was Klipper versteht. Unbekanntes überginge es: Ein Bogen fehlte dann einfach, und `M106 P3`
/// stellte statt des Gehäuselüfters den am Bauteil.
const KLIPPER: [&str; 24] = [
    "G0",
    "G1",
    "G4",
    "G21",
    "G28",
    "G90",
    "G91",
    "G92",
    "M73",
    "M82",
    "M83",
    "M84",
    "M104",
    "M106",
    "M107",
    "M109",
    "M140",
    "M190",
    "M204",
    "M220",
    "M221",
    "M400",
    "PRINT_START",
    "PRINT_END",
];
/// Kälter fördert keine Düse.
const COLD: f32 = 160.0;
/// Tiefer darf die Düse im gesperrten Bereich nicht halten.
const SAFE: f32 = 2.0;
/// Größter Querschnitt einer Bahn in mm². Mehr heißt: Die Zählweise für
/// Filament ist verstellt (M82/M83), und die Düse zieht Klumpen.
const THICKEST: f32 = 3.0;
/// So hoch fährt ein Materialwechsel mindestens über das Gedruckte.
const CLEAR: f32 = 1.0;
/// Fläche von 1,75-mm-Filament.
const FILAMENT_AREA: f32 = 2.405;

/// Prüft ein fertiges Programm gegen den Drucker. Leer heißt in Ordnung.
pub fn check(text: &str, program: &Program, limits: &Limits) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut add = |text: String, line: Option<u32>| {
        if out.len() < 20 && !out.iter().any(|p: &Problem| p.text == text) {
            out.push(Problem {
                text,
                line: line.map(|l| l + 1),
            });
        }
    };
    match text
        .lines()
        .find_map(|l| l.strip_prefix("; Printer preset: "))
    {
        Some(name) if name.trim() == limits.printer => {}
        Some(name) => add(
            format!(
                "Die Datei ist für {}, nicht für {}",
                name.trim(),
                limits.printer
            ),
            None,
        ),
        None => add("In der Datei steht kein Drucker".into(), None),
    }
    for (n, line) in text.lines().enumerate() {
        let code = line.split(';').next().unwrap_or("").trim();
        if code.starts_with(['G', 'M', 'T', '{', '[']) && code.contains(['{', '}', '[', ']']) {
            add("Ein Platzhalter wurde nicht ersetzt".into(), Some(n as u32));
        }
        if !whole_arc(code) {
            add("Ein Bogen ist unvollständig".into(), Some(n as u32));
        }
        if limits.klipper
            && let Some(c) = stranger(code)
        {
            add(format!("Klipper kennt {c} nicht"), Some(n as u32));
        }
    }
    if program.layers.is_empty() || program.body.is_empty() {
        add("Die Datei druckt nichts".into(), None);
        return out;
    }
    let first_line = program.moves[program.body.start].line;
    if limits.needs_home && !program.homes.iter().any(|l| *l < first_line) {
        add(
            "Der Startablauf fährt den Drucker nicht auf seinen Nullpunkt".into(),
            None,
        );
    }
    for (line, bed, t) in &program.heats {
        if *t > limits.hottest[usize::from(*bed)] {
            add(
                format!(
                    "{} auf {t:.0} °C ist zu heiß",
                    if *bed { "Bett" } else { "Düse" }
                ),
                Some(*line),
            );
        }
    }
    let mut nozzle = 0.0;
    let mut heats = program.heats.iter().filter(|h| !h.1).peekable();
    let [bx, by, bz] = limits.bed;
    let corner = |p: [f32; 3]| inside(&limits.excluded, p);
    for m in &program.moves[program.body.clone()] {
        while let Some((_, _, t)) = heats.next_if(|h| h.0 <= m.line) {
            nozzle = *t;
        }
        let [x, y, z] = m.to;
        if !(-0.01..=bx + 0.01).contains(&x) || !(-0.01..=by + 0.01).contains(&y) {
            // Leerfahrten zum Materialwechsel dürfen neben das Bett
            if m.prints() {
                add("Eine Bahn liegt neben dem Druckbett".into(), Some(m.line));
            } else if !(-60.0..=bx + 60.0).contains(&x) || !(-60.0..=by + 60.0).contains(&y) {
                add("Eine Fahrt verlässt den Bauraum".into(), Some(m.line));
            }
        }
        if z > bz + 0.01 {
            add(
                format!("Eine Fahrt geht über {bz:.0} mm Höhe hinaus"),
                Some(m.line),
            );
        }
        // Dort steht das Messer. Ein Materialwechsel fährt neben dem Bett daran vorbei
        if !m.prints() && m.length_xy() > 0.1 && z < SAFE && corner(m.to) {
            add(
                "Eine Fahrt endet im gesperrten Bereich".into(),
                Some(m.line),
            );
        }
        if m.prints() {
            if z <= 0.0 {
                add("Eine Bahn liegt im Druckbett".into(), Some(m.line));
            }
            if nozzle < COLD {
                add(
                    format!("Die Düse ist beim Drucken nur auf {nozzle:.0} °C"),
                    Some(m.line),
                );
            }
            if corner(m.to) {
                add("Eine Bahn liegt im gesperrten Bereich".into(), Some(m.line));
            }
            let length = m.length_xy();
            if length > 0.5 && m.extruded * FILAMENT_AREA / length > THICKEST {
                add(
                    "Es wird viel zu viel Filament gefördert".into(),
                    Some(m.line),
                );
            }
        }
    }
    changes(program, &mut add);
    collisions(program, limits.head, &mut add);
    // Nach dem Druck: nicht ins Teil und nicht über den Endanschlag
    let top = program.layers.iter().map(|l| l.z).fold(0.0, f32::max);
    for m in &program.moves[program.body.end..] {
        if m.to[2] > bz + 0.01 {
            add(
                format!("Der Endablauf fährt über {bz:.0} mm Höhe hinaus"),
                Some(m.line),
            );
        }
        if m.length_xy() > 1.0 && m.to[2] < top - 0.01 && over_bed(m.to, bx, by) {
            add(
                "Der Endablauf fährt durch das fertige Teil".into(),
                Some(m.line),
            );
        }
    }
    out
}

/// Der Befehl, wenn Klipper ihn nicht kennt oder anders versteht.
fn stranger(code: &str) -> Option<&str> {
    let command = code.split_whitespace().next()?;
    let known = KLIPPER.contains(&command) || command == "SET_PRINT_STATS_INFO";
    let other_fan = command == "M106" && code.contains(" P");
    (!known || other_fan).then_some(if other_fan { code } else { command })
}

/// Ein Bogen nennt immer beide Maße seiner Mitte, auch eine 0. Fehlt eins, fährt der
/// Drucker etwas anderes, als die Vorschau zeigt. Auch die Hersteller lassen nie eins weg.
fn whole_arc(code: &str) -> bool {
    let mut words = code.split_whitespace();
    if !matches!(words.next(), Some("G2" | "G3")) {
        return true;
    }
    let has = |letter| words.clone().any(|w| w.starts_with(letter));
    has('I') && has('J')
}

/// Jeder Wechsel im Druck braucht den Ablauf des Druckers und genug Höhe über dem Teil.
fn changes(program: &Program, add: &mut impl FnMut(String, Option<u32>)) {
    let body = &program.moves[program.body.clone()];
    let (Some(first), Some(last)) = (body.first(), body.last()) else {
        return;
    };
    let mut top = 0.0f32;
    let mut moves = body.iter().peekable();
    for c in &program.changes {
        if c.line < first.line || c.line > last.line {
            continue;
        }
        let Some((from, to)) = c.frame else {
            add(
                "Der Materialwechsel hat keinen Ablauf für diesen Drucker".into(),
                Some(c.line),
            );
            continue;
        };
        while let Some(m) = moves.next_if(|m| m.line <= to) {
            if m.line < from {
                if m.prints() {
                    top = top.max(m.to[2]);
                }
            } else if m.length_xy() > 1.0 && m.to[2] < top + CLEAR {
                add(
                    "Der Materialwechsel fährt zu dicht über das Teil".into(),
                    Some(m.line),
                );
            }
        }
    }
}

fn over_bed(p: [f32; 3], bx: f32, by: f32) -> bool {
    (0.0..=bx).contains(&p[0]) && (0.0..=by).contains(&p[1])
}

fn inside(area: &[[f32; 2]], p: [f32; 3]) -> bool {
    if area.len() < 3 {
        return false;
    }
    let mut hit = false;
    let mut j = area.len() - 1;
    for i in 0..area.len() {
        let (a, b) = (area[i], area[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            hit = !hit;
        }
        j = i;
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read;

    fn limits() -> Limits {
        Limits {
            printer: "Bambu Lab X1 Carbon 0.4 nozzle".into(),
            bed: [256.0, 256.0, 250.0],
            excluded: vec![[0.0, 0.0], [18.0, 0.0], [18.0, 28.0], [0.0, 28.0]],
            head: [68.0, 34.0],
            needs_home: true,
            hottest: HOTTEST,
            klipper: false,
        }
    }

    fn program(start: &str, body: &str, end: &str) -> String {
        format!(
            "; Printer preset: Bambu Lab X1 Carbon 0.4 nozzle\nM104 S220\nG28\n{start}\nM82\nG92 E0\n;LAYER:0\nG1 Z0.2 F600\n;TYPE:WALL_OUTER\nG0 X100 Y100\nG1 X120 Y100 E1\n{body}\nG1 X120 Y120 E2\n{end}\n"
        )
    }

    fn found(text: &str) -> Vec<String> {
        check(text, &read(text), &limits())
            .into_iter()
            .map(|p| p.text)
            .collect()
    }

    #[test]
    fn a_clean_print_passes() {
        assert_eq!(
            found(&program("", "", "G91\nG1 Z10\nG90\nG0 X20 Y250")),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_file_for_another_printer_is_refused() {
        let text = program("", "", "").replace("X1 Carbon", "A1 mini");
        assert!(found(&text)[0].contains("A1 mini"));
        assert!(
            found(&program("", "", "").replace("; Printer preset", "; x"))[0]
                .contains("kein Drucker")
        );
    }

    #[test]
    fn a_shortened_arc_is_refused() {
        // So stand quer durch ein Loch eine Wand
        for (arc, good) in [
            ("G2 Y125.29 J-2.71 E0.2", false),
            ("G3 X20 Y20 I5 E0.2", false),
            ("G3 X20 Y10 I5 J0 E0.2", true),
            ("G2 I0.5 J0 F300", true),
            ("G2 I1 J0 X20", true),
        ] {
            let bad = found(&program("", arc, ""));
            assert_eq!(!bad.iter().any(|p| p.contains("Bogen")), good, "{arc}");
        }
    }

    #[test]
    fn a_missing_home_is_refused() {
        let text = program("", "", "").replace("G28\n", "");
        assert!(found(&text)[0].contains("Nullpunkt"));
    }

    #[test]
    fn leaving_the_build_volume_is_refused() {
        assert!(found(&program("", "G1 X300 Y100 E1.5", ""))[0].contains("neben dem Druckbett"));
        assert!(found(&program("", "G0 X900 Y100", ""))[0].contains("Bauraum"));
        assert!(found(&program("", "G1 X10 Y10 E3", ""))[0].contains("gesperrten Bereich"));
        assert!(found(&program("", "G0 X5 Y5 Z0.6", ""))[0].contains("gesperrten Bereich"));
        assert!(found(&program("", "", "G1 Z350"))[0].contains("250 mm"));
    }

    #[test]
    fn a_relative_lift_in_the_end_part_counts_too() {
        assert!(found(&program("", "", "G91\nG1 Z260\nG90"))[0].contains("Endablauf"));
    }

    #[test]
    fn driving_through_the_part_at_the_end_is_refused() {
        let text = program("", ";LAYER:1\nG1 Z40", "G1 Z0.6\nG0 X100 Y100");
        assert!(found(&text).iter().any(|p| p.contains("fertige Teil")));
    }

    /// Ein Quadrat von `x` an, `size` breit, bis zur Höhe `top`.
    fn block(x: f32, size: f32, top: f32) -> String {
        let mut out = String::new();
        let mut z = 0.2;
        while z < top + 0.01 {
            let (a, b) = (x + size, 120.0 + size);
            out += &format!(
                ";LAYER:1\nG1 Z{z:.2}\nG0 X{x} Y120\nM83\nG1 X{a} Y120 E0.5\nG1 Y{b} E0.5\nG1 X{x} E0.5\nG1 Y120 E0.5\nM82\n"
            );
            z += 0.2;
        }
        out
    }

    #[test]
    fn the_head_never_meets_a_finished_part() {
        let hits = |body: &str| {
            let all = found(&program("", body, "G91\nG1 Z60\nG90"));
            all.iter().filter(|p| p.contains("fertiges Teil")).count()
        };
        let pair = |top: f32, x: f32, over: f32| {
            let way = format!("G1 Z{over}\nG0 X{x} Y120\n");
            block(100.0, 20.0, top) + &way + &block(x, 20.0, 20.0)
        };
        // Der Abstand zählt von Rand zu Rand, 68 mm müssen frei sein
        assert_eq!(hits(&pair(10.0, 189.0, 15.0)), 0);
        assert_eq!(hits(&pair(10.0, 180.0, 15.0)), 1);
        // Auf dem Weg hinüber zu tief
        assert_eq!(hits(&pair(10.0, 189.0, 5.0)), 1);
        // Weit genug weg, aber so hoch, dass die Stangen anstoßen
        assert_eq!(hits(&pair(36.0, 189.0, 40.0)), 1);
        assert_eq!(hits(&pair(33.0, 189.0, 40.0)), 0);
    }

    #[test]
    fn a_wrong_filament_mode_is_refused() {
        // M83 bliebe stehen: Aus Summen würden riesige Einzelmengen
        assert!(
            found(&program("", "M83\nG1 X121 Y100 E900\nM82", ""))[0].contains("zu viel Filament")
        );
    }

    #[test]
    fn leftovers_of_the_template_are_refused() {
        assert!(found(&program("M140 S[bed_temperature]", "", ""))[0].contains("Platzhalter"));
        assert!(found(&program("{endif}", "", ""))[0].contains("Platzhalter"));
    }

    #[test]
    fn heat_is_checked_both_ways() {
        assert!(found(&program("M109 S500", "", ""))[0].contains("zu heiß"));
        assert!(found(&program("M104 S0", "", ""))[0].contains("nur auf 0"));
    }

    #[test]
    fn a_bare_change_of_material_is_refused() {
        assert!(found(&program("", "T1", ""))[0].contains("keinen Ablauf"));
        let whole = "M620 S1A\nG1 Z5\nG1 X60 Y60\nT1\nM621 S1A\nG1 X120 Y100\nG1 Z0.2";
        assert_eq!(found(&program("", whole, "")), Vec::<String>::new());
        let low = whole.replace("G1 Z5\n", "");
        assert!(found(&program("", &low, ""))[0].contains("zu dicht"));
        let other = whole.replace("M621 S1A", "M621 S2A");
        assert!(found(&program("", &other, ""))[0].contains("keinen Ablauf"));
    }

    #[test]
    fn klipper_gets_only_what_it_knows() {
        let klipper = Limits {
            klipper: true,
            hottest: [300.0, 120.0],
            ..limits()
        };
        let found = |start: &str, body: &str| {
            let text = program(start, body, "PRINT_END");
            let all = check(&text, &read(&text), &klipper);
            all.into_iter().map(|p| p.text).collect::<Vec<_>>()
        };
        assert_eq!(
            found("PRINT_START BED=60", "M106 S128"),
            Vec::<String>::new()
        );
        assert_eq!(
            found("", "M106 P3 S200"),
            ["Klipper kennt M106 P3 S200 nicht"]
        );
        assert_eq!(found("", "M991 S0 P1"), ["Klipper kennt M991 nicht"]);
        assert_eq!(
            found("", "G2 X120 Y110 I1 J1 E1")[0],
            "Klipper kennt G2 nicht"
        );
        assert_eq!(found("M104 S310", ""), ["Düse auf 310 °C ist zu heiß"]);
    }
}
