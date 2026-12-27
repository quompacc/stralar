use crate::read::Program;

/// Ersetzt die Fortschrittsangaben (`M73 P… R…`) durch solche nach Zeit.
///
/// Der alte Kern zählte Schichten und meldete 100 %, bevor die letzte
/// Schicht begonnen hatte. Hier kommt 100 % erst nach der letzten Bahn.
/// `program` gehört zu `text`, `total` ist die erwartete Druckzeit in Sekunden.
pub fn rewrite_progress(text: &str, program: &Program, total: f64) -> String {
    let body = &program.moves[program.body.clone()];
    let sum: f64 = body.iter().map(|m| f64::from(m.seconds)).sum();
    let mut out = String::with_capacity(text.len() + 4096);
    let last_line = body.last().map(|m| m.line);
    let scale = if sum > 0.0 { total.max(0.0) / sum } else { 0.0 };
    let (mut next, mut done, mut shown) = (0, 0.0, None);
    for (n, line) in text.lines().enumerate() {
        let n = n as u32;
        if line.starts_with("M73 P") {
            continue;
        }
        if next < body.len() && body[next].line == n {
            let percent = if sum > 0.0 {
                (done / sum * 100.0).floor().min(99.0) as u32
            } else {
                0
            };
            let minutes = ((sum - done) * scale / 60.0).ceil() as u32;
            if shown != Some((percent, minutes)) {
                shown = Some((percent, minutes));
                out.push_str(&format!("M73 P{percent} R{minutes}\n"));
            }
            while next < body.len() && body[next].line == n {
                done += f64::from(body[next].seconds);
                next += 1;
            }
        }
        out.push_str(line);
        out.push('\n');
        if last_line == Some(n) {
            out.push_str("M73 P100 R0\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read;

    #[test]
    fn a_hundred_percent_comes_only_after_the_last_line() {
        let mut text = String::from("M82\nG92 E0\n");
        for i in 0..600 {
            text += &format!(
                ";LAYER:{i}\nM73 L{}\nM73 P{} R0\nG1 Z{} F600\n;TYPE:INFILL\n",
                i + 1,
                (i + 1) * 100 / 600,
                0.1 * (i + 1) as f32
            );
            text += &format!(
                "G1 X{} Y5 E{} F1200\n",
                if i % 2 == 0 { 50 } else { 0 },
                i + 1
            );
        }
        text += "M107\nM104 S0\n";
        let new = rewrite_progress(&text, &read(&text), 3600.0);
        let lines: Vec<_> = new.lines().collect();
        let hundred: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("M73 P100"))
            .map(|(i, _)| i)
            .collect();
        let last_print = lines.iter().rposition(|l| l.starts_with("G1 X")).unwrap();
        assert_eq!(hundred, [last_print + 1]);
        // Halbe Zeit, halber Fortschritt
        let half = lines.iter().position(|l| *l == ";LAYER:300").unwrap();
        let before = lines[..half]
            .iter()
            .rev()
            .find(|l| l.starts_with("M73 P"))
            .unwrap();
        assert!(
            before.starts_with("M73 P49") || before.starts_with("M73 P50"),
            "{before}"
        );
        // Die Schichtzahl bleibt, wie sie ist, und alle Fahrten auch
        assert_eq!(new.matches("M73 L").count(), 600);
        assert_eq!(
            new.lines().filter(|l| l.starts_with('G')).count(),
            text.lines().filter(|l| l.starts_with('G')).count()
        );
        assert!(new.starts_with("M82\nG92 E0\n;LAYER:0\nM73 L1\nM73 P0 R60\n"));
    }
}
