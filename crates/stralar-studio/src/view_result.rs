//! Wofür das Material draufgeht und was die Wechsel kosten, neben der Vorschau.

use crate::font::Weight::{Medium, Regular};
use crate::icons::Icon;
use crate::ui::{Ui, rect};
use crate::view_preview::{duration, grams, kind_color};
use stralar_engine::{Purpose, Sliced};
use stralar_gcode::Kind;

const LINE: f32 = 30.0;
const HINT: f32 = 44.0;
/// Ab so vielen Wechseln und diesem Anteil der Druckzeit lohnt sich ein Hinweis.
const MANY: usize = 20;
const LONG: f64 = 1.0 / 3.0;

/// Ob die Wechsel einen großen Teil der Zeit brauchen.
pub fn costly(s: &Sliced) -> bool {
    s.swaps.count >= MANY && s.swaps.seconds > LONG * s.seconds
}

/// Alles nur ins Teil und kein Wechsel: Dann gibt es nichts aufzuteilen.
fn rows(s: &Sliced) -> Vec<(&'static str, Option<Kind>, String)> {
    if s.purposes.len() < 2 && s.swaps.count == 0 {
        return Vec::new();
    }
    let of = |(p, g): &(Purpose, f64)| {
        let (name, kind) = match p {
            Purpose::Part => ("Teil", Some(Kind::OuterWall)),
            Purpose::Support => ("Stützen", Some(Kind::Support)),
            Purpose::Tower => ("Reinigungsturm", Some(Kind::Tower)),
            Purpose::Flushed => ("Gespült", None),
        };
        (name, kind, grams(*g))
    };
    let mut out: Vec<_> = s.purposes.iter().map(of).collect();
    // Sind es viele, steht es schon im Hinweis darüber
    if s.swaps.count > 0 && !costly(s) {
        let text = format!("{} in {}", s.swaps.count, duration(s.swaps.seconds));
        out.push(("Materialwechsel", None, text));
    }
    out
}

pub fn height(s: &Sliced) -> f32 {
    let n = rows(s).len();
    let list = if n > 0 { n as f32 * LINE + 26.0 } else { 0.0 };
    list + if costly(s) { HINT } else { 0.0 }
}

/// Zeichnet ab `y` und sagt, wie es darunter weitergeht.
pub fn draw(ui: &mut Ui, s: &Sliced, [x, mut y]: [f32; 2], w: f32) -> f32 {
    let t = ui.theme;
    if costly(s) {
        let text = format!(
            "{} Materialwechsel brauchen {} der Druckzeit.",
            s.swaps.count,
            duration(s.swaps.seconds)
        );
        ui.icon(Icon::Warning, x, y + 2.0, 18.0, t.warning);
        ui.paragraph(x + 28.0, y, w - 28.0, 13.5, Regular, t.text, &text);
        y += HINT;
    }
    let rows = rows(s);
    if rows.is_empty() {
        return y;
    }
    let c = rect(x, y, w, rows.len() as f32 * LINE + 14.0);
    ui.panel(c, 14.0, t.raised, t.border);
    for (i, (name, kind, text)) in rows.iter().enumerate() {
        let cy = c.y + 22.0 + i as f32 * LINE;
        if let Some(k) = kind {
            ui.fill(rect(c.x + 16.0, cy - 7.0, 14.0, 14.0), 4.0, kind_color(*k));
        }
        ui.text(c.x + 42.0, cy, 14.0, Medium, t.text, name);
        let tw = ui.width(text, 13.0, Regular);
        ui.text(c.right() - 14.0 - tw, cy, 13.0, Regular, t.dim, text);
    }
    c.bottom() + 12.0
}
