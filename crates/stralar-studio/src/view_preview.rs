//! Die Vorschau: was genau gedruckt würde, gelesen aus dem fertigen G-Code.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::gfx::Bead;
use crate::icons::Icon;
use crate::state::{Ask, Page, State};
use crate::theme::{Color, rgb};
use crate::ui::{Rect, Ui, rect};
use crate::view_result;
use crate::view_side::{self, PAD, color, slot_name};
use crate::widgets::ui_id;
use stralar_engine::{Sliced, Slot};
use stralar_gcode::Kind;
use stralar_printer::can_send;

pub fn kind_color(k: Kind) -> Color {
    rgb(match k {
        Kind::OuterWall => 0xa9bde0,
        Kind::InnerWall => 0x7f93b8,
        Kind::Infill => 0x5b7fc0,
        Kind::Solid => 0x8a7fd0,
        Kind::Bridge => 0x5cc4e0,
        Kind::Support => 0x4dbd99,
        Kind::Interface => 0xfba942,
        Kind::Skirt => 0xc9cf6a,
        Kind::Tower => 0xd58ac0,
        Kind::Travel => 0xd9dee8,
    })
}

/// Bahnen für die Grafikkarte und, je Schicht, wo sie dort beginnen.
pub struct Paths {
    pub beads: Vec<Bead>,
    pub starts: Vec<u32>,
}

/// `slots` färbt nach Material statt nach Art.
pub fn paths(s: &Sliced, hidden: &[Kind], slots: Option<&[Slot]>) -> Paths {
    let p = &s.program;
    let bearing = bearing(s);
    let mut out = Paths {
        beads: Vec::new(),
        starts: Vec::with_capacity(p.layers.len() + 1),
    };
    for (i, layer) in p.layers.iter().enumerate() {
        out.starts.push(out.beads.len() as u32);
        for m in &p.moves[p.layer_moves(i)] {
            let prints = m.prints();
            let kind = match m.kind {
                Kind::Interface if bearing.contains(&m.tool) => Kind::Support,
                kind => kind,
            };
            if (!prints && kind != Kind::Travel) || hidden.contains(&kind) || m.length() < 1e-3 {
                continue;
            }
            let own = slots.filter(|_| prints);
            let own = own.and_then(|s| s.get(usize::from(m.tool)));
            let c = own.map_or(kind_color(kind), |s| color(s.color));
            let c = c.map(|v| (v * 255.0) as u8);
            let size = if prints {
                // Breite aus der geförderten Menge, so breit liegt die Bahn wirklich
                let h = layer.height.clamp(0.04, 1.0);
                [(m.extruded * 2.405 / (m.length() * h)).clamp(0.1, 1.6), h]
            } else {
                [0.08, 0.08]
            };
            out.beads.push(Bead {
                a: m.from,
                b: m.to,
                size,
                color: c,
            });
        }
    }
    out.starts.push(out.beads.len() as u32);
    out
}

/// Materialien, deren dichte Lagen nur tragen. Trennt ein anderes Material, zählen sie in der
/// Anzeige zu den Stützen, sonst sähe es aus, als wäre die ganze Trennschicht daraus.
fn bearing(s: &Sliced) -> Vec<u8> {
    let tools = |kind: Kind| {
        let mut all: Vec<u8> = s.program.moves[s.program.body.clone()]
            .iter()
            .filter(|m| m.kind == kind && m.prints())
            .map(|m| m.tool)
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let holds = tools(Kind::Support);
    if tools(Kind::Interface).iter().all(|t| holds.contains(t)) {
        return Vec::new();
    }
    holds
}

pub fn duration(seconds: f64) -> String {
    let m = (seconds / 60.0).ceil() as u64;
    if m >= 60 {
        format!("{} h {:02}", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

pub fn grams(g: f64) -> String {
    if g >= 10.0 {
        format!("{g:.0} g")
    } else {
        format!("{g:.1} g").replace('.', ",")
    }
}

pub fn legend(ui: &mut Ui, s: &mut State, area: Rect) {
    let Some(sliced) = s.sliced.clone() else {
        return;
    };
    let t = ui.theme;
    let used = |k: Kind| {
        sliced.program.moves[sliced.program.body.clone()]
            .iter()
            .any(|m| m.kind == k)
    };
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| used(*k)).collect();
    let several = sliced.usage.len() > 1;
    let head = if several { 44.0 } else { 0.0 };
    let rows = if several && s.by_material {
        sliced.usage.len()
    } else {
        kinds.len()
    };
    let height = head + rows as f32 * 36.0 + 12.0;
    let r = rect(area.x + 16.0, area.y + 16.0, 214.0, height);
    ui.panel(r, 14.0, t.surface, t.border);
    if several {
        let row = rect(r.x + 7.0, r.y + 7.0, r.w - 14.0, 38.0);
        let now = Some(usize::from(s.by_material));
        if let Some(i) = ui.segments(row, &["Art", "Material"], now) {
            s.by_material = i == 1;
        }
    }
    let list = r.y + 6.0 + head;
    if several && s.by_material {
        for (i, u) in sliced.usage.iter().enumerate() {
            let y = list + i as f32 * 36.0 + 18.0;
            let dot = rect(r.x + 16.0, y - 7.0, 14.0, 14.0);
            ui.panel(dot, 4.0, color(s.slots[u.slot].color), t.border);
            let name = slot_name(s, u.slot);
            ui.text_in(r.x + 40.0, y, r.w - 52.0, 14.0, Regular, t.text, &name);
        }
        return ui.block(r);
    }
    for (i, k) in kinds.into_iter().enumerate() {
        let c = rect(r.x + 6.0, list + i as f32 * 36.0, r.w - 12.0, 36.0);
        let off = s.hidden.contains(&k);
        if ui.hovers(c) {
            ui.fill(c, 9.0, t.raised);
        }
        let mut dot = kind_color(k);
        if off {
            dot[3] = 0.25;
        }
        ui.fill(rect(c.x + 10.0, c.y + 11.0, 14.0, 14.0), 4.0, dot);
        ui.text(
            c.x + 34.0,
            c.y + 18.0,
            14.0,
            Regular,
            if off { t.dim } else { t.text },
            k.name(),
        );
        ui.icon(
            if off { Icon::EyeOff } else { Icon::Eye },
            c.right() - 28.0,
            c.y + 9.0,
            18.0,
            t.dim,
        );
        if ui.pressed(c) {
            if off {
                s.hidden.retain(|h| *h != k)
            } else {
                s.hidden.push(k)
            }
        }
    }
    ui.block(r);
}

pub fn sliders(ui: &mut Ui, s: &mut State, area: Rect) {
    let Some(sliced) = s.sliced.clone() else {
        return;
    };
    let t = ui.theme;
    let n = sliced.program.layers.len();
    let last = n.saturating_sub(1).max(1) as f32;
    let x = area.right() - 44.0;
    let track = rect(x, area.y + 60.0, 12.0, area.h - 176.0);
    if let Some(v) = ui.slider(ui_id("layer"), track, s.layer as f32 / last, true) {
        s.layer = ((v * last).round() as usize).min(n - 1);
    }
    let step = |k: &crate::ui::Key| match k {
        crate::ui::Key::Up => 1i64,
        crate::ui::Key::Down => -1,
        _ => 0,
    };
    let by: i64 = ui.input.keys.iter().map(step).sum();
    s.layer = (s.layer as i64 + by).clamp(0, n as i64 - 1) as usize;
    let z = sliced.program.layers[s.layer].z;
    let top = rect(x - 34.0, area.y + 18.0, 80.0, 24.0);
    ui.centered(top, 14.0, Bold, t.text, &format!("{} / {n}", s.layer + 1));
    ui.centered(
        rect(x - 34.0, track.bottom() + 10.0, 80.0, 24.0),
        12.5,
        Regular,
        t.dim,
        &format!("{z:.2} mm").replace('.', ","),
    );
    let bar = rect(area.x + 336.0, area.bottom() - 60.0, area.w - 356.0, 44.0);
    if bar.w > 200.0 {
        ui.panel(bar, 12.0, t.surface, t.border);
        ui.text(
            bar.x + 16.0,
            bar.y + 22.0,
            13.0,
            Medium,
            t.text,
            "In der Schicht",
        );
        let track = rect(bar.x + 128.0, bar.y + 16.0, bar.w - 156.0, 12.0);
        if let Some(v) = ui.slider(ui_id("within"), track, s.within, false) {
            s.within = v;
        }
        ui.block(bar);
    }
}

pub fn panel(ui: &mut Ui, s: &mut State, r: Rect, now: Option<(u32, u32)>) {
    let Some(sliced) = s.sliced.clone() else {
        return;
    };
    let t = ui.theme;
    let good = sliced.problems.is_empty();
    let body = view_side::frame(ui, r);
    let body = view_side::setup(ui, s, body);
    let check = if good {
        76.0
    } else {
        28.0 + sliced.problems.len().min(5) as f32 * 64.0
    };
    let height = 186.0 + sliced.usage.len() as f32 * 34.0 + view_result::height(&sliced) + check;
    let up = ui.scroll(ui_id("result"), body, height);
    ui.push_clip(body);
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let mut y = body.y + 10.0 - up;
    let total: Option<f64> = sliced.usage.iter().map(|u| u.grams).sum();
    let done = now.map(|(h, m)| {
        let end = u64::from(h * 60 + m) + (sliced.seconds / 60.0).ceil() as u64;
        format!("{:02}:{:02}", end / 60 % 24, end % 60)
    });
    let facts = [
        ("Dauer", Some(duration(sliced.seconds))),
        ("Gewicht", total.map(grams)),
        ("Schichten", Some(sliced.program.layers.len().to_string())),
        ("Fertig um", done),
    ];
    for (i, (name, value)) in facts.into_iter().enumerate() {
        let fx = x + (i % 2) as f32 * w / 2.0;
        let fy = y + (i / 2) as f32 * 68.0;
        ui.text(
            fx,
            fy + 16.0,
            26.0,
            Bold,
            t.text,
            value.as_deref().unwrap_or("–"),
        );
        ui.text(fx, fy + 42.0, 13.0, Regular, t.dim, name);
    }
    y += 144.0;
    let card = rect(x, y, w, sliced.usage.len() as f32 * 34.0 + 16.0);
    ui.panel(card, 14.0, t.raised, t.border);
    for (i, u) in sliced.usage.iter().enumerate() {
        let cy = card.y + 25.0 + i as f32 * 34.0;
        ui.panel(
            rect(card.x + 14.0, cy - 9.0, 18.0, 18.0),
            9.0,
            color(s.slots[u.slot].color),
            t.border,
        );
        let amount = u
            .grams
            .map_or_else(|| format!("{:.1} m", u.millimetres / 1000.0), grams);
        let aw = ui.width(&amount, 13.0, Regular);
        let name = slot_name(s, u.slot);
        ui.text_in(
            card.x + 42.0,
            cy,
            card.w - 70.0 - aw,
            14.0,
            Medium,
            t.text,
            &name,
        );
        ui.text(card.right() - 14.0 - aw, cy, 13.0, Regular, t.dim, &amount);
    }
    y = view_result::draw(ui, &sliced, [x, card.bottom() + 12.0], w) + 4.0;
    if good {
        let c = rect(x, y, w, 76.0);
        ui.panel(c, 14.0, t.raised, t.border);
        for (i, text) in [
            format!("Passt zum {}", s.printer.model),
            "Alle Wege im Bauraum".into(),
        ]
        .iter()
        .enumerate()
        {
            let cy = c.y + 23.0 + i as f32 * 30.0;
            ui.icon(Icon::Check, c.x + 14.0, cy - 9.0, 18.0, t.success);
            ui.text_in(c.x + 42.0, cy, c.w - 56.0, 14.0, Bold, t.text, text);
        }
    } else {
        ui.text(x, y + 10.0, 15.0, Bold, t.error, "Gesperrt");
        y += 28.0;
        for p in sliced.problems.iter().take(5) {
            let text = p
                .line
                .map_or_else(|| p.text.clone(), |l| format!("{} (Zeile {l})", p.text));
            ui.icon(Icon::Warning, x, y, 18.0, t.error);
            y += ui.paragraph(x + 28.0, y, w - 28.0, 13.5, Regular, t.text, &text) + 8.0;
        }
    }
    ui.pop_clip();
    let b = view_side::main_button(r);
    // Wohin der Druck gehen kann, steht auf der Seite „Drucker“
    let sends = can_send(&s.printer.model);
    let left = if sends { 128.0 } else { b.w };
    let name = if sends {
        "Sichern"
    } else {
        "Als G-Code sichern"
    };
    let save = rect(b.x, b.y, left, b.h);
    if ui.button(save, Some(Icon::Save), name, !sends, good) {
        s.ask = Some(Ask::Save);
    }
    let print = rect(b.x + left + 10.0, b.y, b.w - left - 10.0, b.h);
    if sends && ui.button(print, Some(Icon::Printer), "Drucken", true, good) {
        s.page = Page::Device;
    }
    ui.block(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_weights_read_well() {
        assert_eq!(duration(59.0), "1 min");
        assert_eq!(duration(3.0 * 3600.0 + 1741.0), "3 h 30");
        assert_eq!(grams(3.12), "3,1 g");
        assert_eq!(grams(84.2), "84 g");
    }
}
