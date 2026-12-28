//! Bedienelemente.

use crate::font::Weight::{Bold, Medium, Regular};
use crate::icons::Icon;
use crate::theme::{Color, NONE};
use crate::ui::{Edit, Id, Key, Rect, Ui, id, rect};

impl Ui {
    pub fn button(
        &mut self,
        r: Rect,
        icon: Option<Icon>,
        text: &str,
        main: bool,
        enabled: bool,
    ) -> bool {
        let t = self.theme;
        let (mut fill, ink) = if main {
            (t.accent, t.on_accent)
        } else {
            (t.raised, t.text)
        };
        let hover = enabled && self.hovers(r);
        if hover {
            fill = if main {
                mix(fill, t.text, 0.12)
            } else {
                t.selected
            };
        }
        let mut ink = ink;
        if !enabled {
            (fill, ink) = (t.raised, mix(t.dim, t.raised, 0.35));
        }
        self.panel(r, 12.0, fill, if main && enabled { NONE } else { t.border });
        let size = 14.0;
        let mut w = self.width(text, size, Bold);
        let gap = if text.is_empty() { 0.0 } else { 8.0 };
        if icon.is_some() {
            w += 18.0 + gap;
        }
        let mut x = r.x + ((r.w - w) / 2.0).max(6.0);
        if let Some(i) = icon {
            self.icon(i, x, r.y + r.h / 2.0 - 9.0, 18.0, ink);
            x += 18.0 + gap;
        }
        self.text_in(x, r.y + r.h / 2.0, r.right() - x, size, Bold, ink, text);
        enabled && self.pressed(r)
    }

    /// Balken für etwas, das dauert, rechts mit Abbrechen. `true` beim Klick darauf.
    pub fn progress(&mut self, r: Rect, text: &str, percent: u32) -> bool {
        let t = self.theme;
        let w = self.width("Abbrechen", 14.0, Bold) + 28.0;
        let bar = rect(r.x, r.y, r.w - w - 8.0, r.h);
        self.fill(bar, 12.0, t.raised);
        self.push_clip(rect(
            bar.x,
            bar.y,
            bar.w * percent.min(100) as f32 / 100.0,
            bar.h,
        ));
        self.fill(bar, 12.0, mix(t.raised, t.accent, 0.45));
        self.pop_clip();
        self.outline(bar, 12.0, t.border);
        let y = bar.y + bar.h / 2.0;
        self.text(bar.x + 14.0, y, 14.0, Medium, t.text, text);
        let number = format!("{percent} %");
        let x = bar.right() - 14.0 - self.width(&number, 14.0, Bold);
        self.text(x, y, 14.0, Bold, t.text, &number);
        self.button(
            rect(r.right() - w, r.y, w, r.h),
            None,
            "Abbrechen",
            false,
            true,
        )
    }

    /// Ein Symbol ohne Fläche.
    pub fn icon_button(&mut self, r: Rect, icon: Icon, color: Color) -> bool {
        if self.hovers(r) {
            let c = self.theme.selected;
            self.fill(r, 8.0, c);
        }
        let s = 18.0;
        self.icon(icon, r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, color);
        self.pressed(r)
    }

    /// Mehrere Möglichkeiten nebeneinander, höchstens eine gilt.
    pub fn segments(&mut self, r: Rect, options: &[&str], chosen: Option<usize>) -> Option<usize> {
        let t = self.theme;
        self.fill(r, 12.0, t.raised);
        let even = (r.w - 8.0) / options.len() as f32;
        // Ein langer Name bekommt mehr, die anderen teilen sich den Rest
        let needs: Vec<f32> = options
            .iter()
            .map(|o| self.width(o, 14.0, Bold) + 20.0)
            .collect();
        let long: Vec<f32> = needs.iter().copied().filter(|n| *n > even).collect();
        let rest = r.w - 8.0 - long.iter().sum::<f32>();
        let share = rest / (options.len() - long.len()).max(1) as f32;
        let all_long = long.len() == options.len();
        let mut x = r.x + 4.0;
        let mut out = None;
        for (i, name) in options.iter().enumerate() {
            let w = match needs[i] > even {
                _ if all_long => even,
                true => needs[i],
                false => share,
            };
            let c = rect(x, r.y + 4.0, w, r.h - 8.0);
            x += w;
            let on = chosen == Some(i);
            if on {
                self.fill(c, 9.0, t.accent);
            } else if self.hovers(c) {
                self.fill(c, 9.0, t.selected);
            }
            let (ink, weight) = if on {
                (t.on_accent, Bold)
            } else {
                (t.dim, Medium)
            };
            self.centered(c, 14.0, weight, ink, name);
            if self.pressed(c) && !on {
                out = Some(i);
            }
        }
        out
    }

    /// Schalter am rechten Rand einer Zeile. Die ganze Zeile reagiert.
    pub fn switch(&mut self, r: Rect, on: bool) -> bool {
        let t = self.theme;
        let s = rect(r.right() - 44.0, r.y + r.h / 2.0 - 13.0, 44.0, 26.0);
        self.panel(
            s,
            13.0,
            if on { t.accent } else { t.raised },
            if on { NONE } else { t.border },
        );
        let x = if on { s.right() - 23.0 } else { s.x + 3.0 };
        self.fill(
            rect(x, s.y + 3.0, 20.0, 20.0),
            10.0,
            if on { t.on_accent } else { t.dim },
        );
        self.pressed(r)
    }

    /// Eine Auswahl mit Liste. Farben stehen als Punkt vor dem Namen.
    pub fn pick(
        &mut self,
        id: Id,
        r: Rect,
        title: &str,
        note: &str,
        dot: Option<Color>,
        options: &[Choice<'_>],
        chosen: Option<usize>,
    ) -> Option<usize> {
        let t = self.theme;
        let open = self.popup.is_some_and(|p| p.0 == id);
        let hover = self.hovers(r);
        self.panel(
            r,
            12.0,
            if hover { t.selected } else { t.raised },
            if open { t.accent } else { t.border },
        );
        let mut x = r.x + 12.0;
        if let Some(c) = dot {
            self.panel(rect(x, r.y + r.h / 2.0 - 9.0, 18.0, 18.0), 9.0, c, t.border);
            x += 28.0;
        }
        let w = r.right() - 36.0 - x;
        if note.is_empty() {
            self.text_in(x, r.y + r.h / 2.0, w, 14.0, Bold, t.text, title);
        } else {
            self.text_in(x, r.y + r.h / 2.0 - 9.0, w, 14.0, Bold, t.text, title);
            self.text_in(x, r.y + r.h / 2.0 + 10.0, w, 12.5, Regular, t.dim, note);
        }
        self.icon(
            Icon::Down,
            r.right() - 30.0,
            r.y + r.h / 2.0 - 9.0,
            18.0,
            t.dim,
        );
        if self.pressed(r) {
            self.popup = Some((id, Rect::default()));
            self.edit = None;
            self.scrolls.insert(id, 0.0);
            self.again = true;
            return None;
        }
        if open {
            self.list(id, r, options, chosen)
        } else {
            None
        }
    }

    fn list(
        &mut self,
        id: Id,
        r: Rect,
        options: &[Choice<'_>],
        chosen: Option<usize>,
    ) -> Option<usize> {
        let t = self.theme;
        const LINE: f32 = 40.0;
        let screen = self.screen();
        let below = screen.bottom() - r.bottom() - 12.0;
        let above = r.y - 12.0;
        let want = options.len() as f32 * LINE + 12.0;
        let (h, y) = if want <= below || below >= above {
            (want.min(below), r.bottom() + 4.0)
        } else {
            let h = want.min(above);
            (h, r.y - 4.0 - h)
        };
        let widest = options
            .iter()
            .map(|o| self.width(o.name, 14.0, Medium))
            .fold(0.0, f32::max)
            + 78.0;
        let w = r.w.max(widest.min(420.0)).min(screen.w - 16.0);
        let area = rect(r.x.min(screen.right() - w - 8.0), y, w, h);
        self.popup = Some((id, area));
        let mut out = None;
        self.overlay(|ui| {
            ui.shadow(area);
            ui.panel(area, 12.0, t.surface, t.border);
            let inner = rect(area.x, area.y + 6.0, area.w, area.h - 12.0);
            let up = ui.scroll(id, inner, options.len() as f32 * LINE);
            ui.push_clip(inner);
            for (i, o) in options.iter().enumerate() {
                let c = rect(
                    area.x + 6.0,
                    inner.y + i as f32 * LINE - up,
                    area.w - 12.0,
                    LINE,
                );
                if ui.hovers(c) {
                    ui.fill(c, 8.0, t.selected);
                }
                let mut x = c.x + 10.0;
                if let Some(d) = o.dot {
                    ui.panel(rect(x, c.y + 11.0, 18.0, 18.0), 9.0, d, t.border);
                    x += 28.0;
                }
                let on = chosen == Some(i);
                ui.text_in(
                    x,
                    c.y + LINE / 2.0,
                    c.right() - x - 30.0,
                    14.0,
                    if on { Bold } else { Medium },
                    t.text,
                    o.name,
                );
                if on {
                    ui.icon(Icon::Check, c.right() - 26.0, c.y + 11.0, 18.0, t.accent);
                }
                if ui.pressed(c) {
                    out = Some(i);
                }
            }
            ui.pop_clip();
        });
        let away = self.input.pressed && !area.has(self.input.mouse);
        if out.is_some() || away || self.input.keys.contains(&Key::Escape) {
            self.popup = None;
            self.used = true;
            self.again = true;
        }
        out
    }

    /// Das ganze Fenster.
    pub fn screen(&self) -> Rect {
        rect(0.0, 0.0, self.size[0], self.size[1])
    }

    /// Setzt die Schreibmarke in ein Feld, das gleich erscheint.
    pub fn start_edit(&mut self, id: Id) {
        self.edit = Some(Edit {
            id,
            text: String::new(),
            all: true,
        });
        self.again = true;
    }

    /// Eingabefeld. Gibt den Text bei jeder Änderung zurück. Zahlen stehen rechts, mit
    /// Hinweis (und Symbol davor) steht der Text links.
    pub fn field(
        &mut self,
        id: Id,
        r: Rect,
        value: &str,
        unit: &str,
        marked: bool,
        hint: Option<(Option<Icon>, &str)>,
    ) -> Option<String> {
        let t = self.theme;
        self.fields.push(id);
        let mine = self.edit.as_ref().is_some_and(|e| e.id == id);
        let mut out = None;
        if self.pressed(r) && !mine {
            self.edit = Some(Edit {
                id,
                text: value.to_owned(),
                all: true,
            });
        }
        let border = match &self.edit {
            Some(e) if e.id == id => t.accent,
            _ if marked => t.warning,
            _ => t.border,
        };
        self.panel(
            r,
            9.0,
            if hint.is_some() {
                t.background
            } else {
                t.raised
            },
            border,
        );
        let mut leave = false;
        if let Some(e) = self.edit.as_mut().filter(|e| e.id == id) {
            if e.all && e.text.is_empty() {
                e.text = value.to_owned();
            }
            let before = e.text.clone();
            for k in &self.input.keys {
                match k {
                    Key::Backspace | Key::Delete => {
                        if std::mem::take(&mut e.all) {
                            e.text.clear();
                        } else {
                            e.text.pop();
                        }
                    }
                    Key::Enter | Key::Escape => leave = true,
                    Key::Left | Key::Right => e.all = false,
                    _ => {}
                }
            }
            for c in self.input.typed.chars().filter(|c| !c.is_control()) {
                if std::mem::take(&mut e.all) {
                    e.text.clear();
                }
                if e.text.chars().count() < 64 {
                    e.text.push(c);
                }
            }
            if e.text != before {
                out = Some(e.text.clone());
            }
        }
        let unit_w = if unit.is_empty() {
            0.0
        } else {
            self.width(unit, 12.5, Regular) + 6.0
        };
        let mid = r.y + r.h / 2.0;
        self.push_clip(r);
        let editing = self
            .edit
            .as_ref()
            .filter(|e| e.id == id)
            .map(|e| (e.text.clone(), e.all));
        let (text, all) = editing.clone().unwrap_or((value.to_owned(), false));
        let w = self.width(&text, 14.0, Regular);
        let x = match hint {
            Some((Some(_), _)) => r.x + 38.0,
            // Ist der Text zu lang, soll sein Ende zu sehen sein
            Some((None, _)) => (r.x + 12.0).min(r.right() - 12.0 - w),
            None => r.right() - 10.0 - unit_w - w,
        };
        if let Some((Some(icon), _)) = hint {
            self.icon(icon, r.x + 12.0, mid - 9.0, 18.0, t.dim);
        }
        if let (true, Some((_, h))) = (text.is_empty(), hint) {
            self.text(x, mid, 14.0, Regular, t.dim, h);
        }
        if editing.is_some() {
            if all && !text.is_empty() {
                let mut c = t.accent;
                c[3] = 0.35;
                self.fill(rect(x - 2.0, mid - 10.0, w + 4.0, 20.0), 4.0, c);
            } else {
                self.fill(rect(x + w + 1.0, mid - 9.0, 1.5, 18.0), 0.0, t.accent);
            }
        }
        self.text(x, mid, 14.0, Regular, t.text, &text);
        if !unit.is_empty() {
            self.text(r.right() - 4.0 - unit_w, mid, 12.5, Regular, t.dim, unit);
        }
        self.pop_clip();
        if leave {
            self.edit = None;
        }
        out
    }

    /// Regler. Der Wert liegt zwischen 0 und 1.
    pub fn slider(&mut self, id: Id, r: Rect, value: f32, upright: bool) -> Option<f32> {
        let t = self.theme;
        let grab = if upright {
            rect(r.x - 8.0, r.y - 12.0, r.w + 16.0, r.h + 24.0)
        } else {
            rect(r.x - 12.0, r.y - 8.0, r.w + 24.0, r.h + 16.0)
        };
        if self.pressed(grab) {
            self.active = Some(id);
        }
        let held = self.active == Some(id);
        let mut v = value.clamp(0.0, 1.0);
        if held {
            let m = self.input.mouse;
            v = if upright {
                1.0 - (m[1] - r.y) / r.h
            } else {
                (m[0] - r.x) / r.w
            }
            .clamp(0.0, 1.0);
        }
        let mid = if upright {
            r.x + r.w / 2.0
        } else {
            r.y + r.h / 2.0
        };
        let (track, full, knob) = if upright {
            let y = r.y + r.h * (1.0 - v);
            (
                rect(mid - 3.0, r.y, 6.0, r.h),
                rect(mid - 3.0, y, 6.0, r.bottom() - y),
                [mid, y],
            )
        } else {
            let x = r.x + r.w * v;
            (
                rect(r.x, mid - 3.0, r.w, 6.0),
                rect(r.x, mid - 3.0, x - r.x, 6.0),
                [x, mid],
            )
        };
        self.fill(track, 3.0, t.border);
        self.fill(full, 3.0, t.accent);
        self.panel(
            rect(knob[0] - 11.0, knob[1] - 11.0, 22.0, 22.0),
            11.0,
            if t.dark { t.text } else { t.on_accent },
            t.border,
        );
        (held && (v - value).abs() > 1e-6).then_some(v)
    }
}

/// Ein Eintrag einer Auswahlliste.
pub struct Choice<'a> {
    pub name: &'a str,
    pub dot: Option<Color>,
}

pub fn choices<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Choice<'a>> {
    names
        .into_iter()
        .map(|name| Choice { name, dot: None })
        .collect()
}

pub fn mix(a: Color, b: Color, k: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

pub fn ui_id(name: &str) -> Id {
    id(name, 0)
}
