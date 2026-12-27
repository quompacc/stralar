//! Füllt die Platzhalter in den Abläufen der Drucker und Filamente.
//!
//! `{…}` enthält Ausdrücke und Bedingungen, `[name]` einen einzelnen Wert. Ein
//! unbekannter Name ist ein Fehler: Eine stille Lücke in einem Fahrbefehl kann den
//! Drucker beschädigen.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    /// Je Werkzeug ein Wert. Ohne Nummer zählt der erste.
    List(Vec<Value>),
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Number(v)
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Number(f64::from(u8::from(v)))
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.to_owned())
    }
}

impl<const N: usize> From<[f64; N]> for Value {
    fn from(v: [f64; N]) -> Self {
        Value::List(v.into_iter().map(Value::Number).collect())
    }
}

pub type Values = HashMap<&'static str, Value>;

/// Setzt alle Werte ein. Der Fehler sagt, was nicht aufging.
pub fn fill_in(text: &str, values: &Values) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Je offener Bedingung: ob dieser Zweig läuft und ob schon einer lief
    let mut open: Vec<(bool, bool)> = Vec::new();
    while let Some(at) = rest.find(['{', '[']) {
        let runs = open.iter().all(|o| o.0);
        if runs {
            out.push_str(&rest[..at]);
        }
        let close = if rest[at..].starts_with('{') {
            '}'
        } else {
            ']'
        };
        let end = closing(&rest[at..], close)
            .ok_or_else(|| format!("Klammer nicht geschlossen: {}", short(&rest[at..])))?;
        let inner = rest[at + 1..at + end].trim();
        rest = &rest[at + end + 1..];
        let word = inner
            .find(|c: char| !c.is_ascii_alphabetic())
            .map_or(inner, |i| &inner[..i]);
        let test = |text: &str| Ok::<bool, String>(truth(&evaluate(text, values)?));
        match word {
            "if" => {
                let yes = runs && test(&inner[2..])?;
                // Innerhalb eines toten Zweigs läuft auch später keiner
                open.push((yes, yes || !runs));
            }
            "elsif" => {
                let (_, ran) = open.pop().ok_or("elsif ohne if")?;
                let yes = !ran && test(&inner[5..])?;
                open.push((yes, ran || yes));
            }
            "else" => {
                let (_, ran) = open.pop().ok_or("else ohne if")?;
                open.push((!ran, true));
            }
            "endif" => {
                open.pop().ok_or("endif ohne if")?;
            }
            _ if runs => out.push_str(&shown(&evaluate(inner, values)?)),
            _ => {}
        }
    }
    if !open.is_empty() {
        return Err("Eine Bedingung hat kein Ende".into());
    }
    out.push_str(rest);
    Ok(out)
}

/// Die Klammer, die zur ersten gehört. `[a[b]]` zählt als ein Platzhalter.
fn closing(text: &str, close: char) -> Option<usize> {
    let open = text.chars().next()?;
    let mut depth = 0;
    text.char_indices().find_map(|(i, c)| {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
        }
        (depth == 0).then_some(i)
    })
}

fn short(text: &str) -> String {
    text.chars().take(40).collect()
}

fn first(v: &Value) -> &Value {
    match v {
        Value::List(l) => l.first().map_or(v, first),
        _ => v,
    }
}

fn truth(v: &Value) -> bool {
    match first(v) {
        Value::Number(n) => *n != 0.0,
        Value::Text(t) => !t.is_empty(),
        Value::List(_) => false,
    }
}

fn shown(v: &Value) -> String {
    match first(v) {
        Value::Number(n) => {
            let text = format!("{n:.5}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            if text == "-0" {
                "0".into()
            } else {
                text.into()
            }
        }
        Value::Text(t) => t.clone(),
        Value::List(_) => String::new(),
    }
}

fn evaluate(text: &str, values: &Values) -> Result<Value, String> {
    let mut p = Parser {
        rest: text,
        values,
        idle: false,
    };
    let v = p.choice()?;
    p.space();
    if p.rest.is_empty() {
        Ok(v)
    } else {
        Err(format!("Nicht verstanden: {}", short(text)))
    }
}

struct Parser<'a> {
    rest: &'a str,
    values: &'a Values,
    /// Der Teil zählt nicht, unbekannte Namen sind dort erlaubt.
    idle: bool,
}

impl Parser<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, sign: &str) -> bool {
        self.space();
        let found = self.rest.strip_prefix(sign);
        if let Some(rest) = found {
            self.rest = rest;
        }
        found.is_some()
    }

    fn need(&mut self, sign: &str) -> Result<(), String> {
        if self.eat(sign) {
            Ok(())
        } else {
            Err(format!("{sign} fehlt vor {}", short(self.rest)))
        }
    }

    /// Wertet einen Teil aus, der nur unter `counts` zählt.
    fn only_if<T>(
        &mut self,
        counts: bool,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.idle;
        self.idle |= !counts;
        let v = f(self);
        self.idle = before;
        v
    }

    fn choice(&mut self) -> Result<Value, String> {
        let test = self.either()?;
        if !self.eat("?") {
            return Ok(test);
        }
        let yes = truth(&test);
        let a = self.only_if(yes, Self::choice)?;
        self.need(":")?;
        let b = self.only_if(!yes, Self::choice)?;
        Ok(if yes { a } else { b })
    }

    fn either(&mut self) -> Result<Value, String> {
        let mut v = self.both()?;
        while self.eat("||") {
            let left = truth(&v);
            let right = self.only_if(!left, Self::both)?;
            v = (left || truth(&right)).into();
        }
        Ok(v)
    }

    fn both(&mut self) -> Result<Value, String> {
        let mut v = self.compared()?;
        while self.eat("&&") {
            let left = truth(&v);
            let right = self.only_if(left, Self::compared)?;
            v = (left && truth(&right)).into();
        }
        Ok(v)
    }

    fn compared(&mut self) -> Result<Value, String> {
        let left = self.sum()?;
        for sign in ["==", "!=", ">=", "<=", ">", "<"] {
            if self.eat(sign) {
                let right = self.sum()?;
                return self.compare(first(&left), sign, first(&right));
            }
        }
        Ok(left)
    }

    fn compare(&self, a: &Value, sign: &str, b: &Value) -> Result<Value, String> {
        let same = match (a, b) {
            (Value::Number(a), Value::Number(b)) => (a - b).abs() < 1e-9,
            (Value::Text(a), Value::Text(b)) => a == b,
            _ => false,
        };
        let yes = match (sign, a, b) {
            ("==", ..) => same,
            ("!=", ..) => !same,
            (_, Value::Number(a), Value::Number(b)) => match sign {
                ">=" => a >= b,
                "<=" => a <= b,
                ">" => a > b,
                _ => a < b,
            },
            _ if self.idle => false,
            _ => return Err("Text lässt sich nicht der Größe nach vergleichen".into()),
        };
        Ok(yes.into())
    }

    fn sum(&mut self) -> Result<Value, String> {
        let mut v = self.product()?;
        loop {
            let factor = if self.eat("+") {
                1.0
            } else if self.eat("-") {
                -1.0
            } else {
                return Ok(v);
            };
            let right = self.product()?;
            v = (self.number(&v)? + factor * self.number(&right)?).into();
        }
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut v = self.single()?;
        loop {
            let sign = ["*", "/", "%"].into_iter().find(|s| self.eat(s));
            let Some(sign) = sign else {
                return Ok(v);
            };
            let right = self.single()?;
            let (a, b) = (self.number(&v)?, self.number(&right)?);
            if b == 0.0 && sign != "*" && !self.idle {
                return Err("Teilen durch null".into());
            }
            v = match sign {
                "*" => a * b,
                "/" => a / b,
                _ => a % b,
            }
            .into();
        }
    }

    fn number(&self, v: &Value) -> Result<f64, String> {
        match first(v) {
            Value::Number(n) => Ok(*n),
            _ if self.idle => Ok(0.0),
            v => Err(format!("Keine Zahl: {}", shown(v))),
        }
    }

    fn single(&mut self) -> Result<Value, String> {
        if self.eat("!") {
            let v = self.single()?;
            return Ok((!truth(&v)).into());
        }
        if self.eat("-") {
            let v = self.single()?;
            return Ok((-self.number(&v)?).into());
        }
        if self.eat("+") {
            return self.single();
        }
        if self.eat("(") {
            let v = self.choice()?;
            self.need(")")?;
            return Ok(v);
        }
        if self.eat("\"") {
            let end = self.rest.find('"').ok_or("Text ohne Ende")?;
            let text = Value::Text(self.rest[..end].into());
            self.rest = &self.rest[end + 1..];
            return Ok(text);
        }
        let take = |rest: &str, f: fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        let digits = take(self.rest, |c| c.is_ascii_digit() || c == '.');
        if digits > 0 {
            let (text, rest) = self.rest.split_at(digits);
            self.rest = rest;
            let n: f64 = text.parse().map_err(|_| format!("Keine Zahl: {text}"))?;
            return Ok(n.into());
        }
        let letters = take(self.rest, |c| c.is_ascii_alphanumeric() || c == '_');
        let (name, rest) = self.rest.split_at(letters);
        self.rest = rest;
        match name {
            "" => Err(format!("Nicht verstanden: {}", short(rest))),
            "max" | "min" => {
                self.need("(")?;
                let a = self.choice()?;
                self.need(",")?;
                let b = self.choice()?;
                self.need(")")?;
                let (a, b) = (self.number(&a)?, self.number(&b)?);
                Ok(if name == "max" { a.max(b) } else { a.min(b) }.into())
            }
            "ceil" => {
                self.need("(")?;
                let v = self.choice()?;
                self.need(")")?;
                Ok(self.number(&v)?.ceil().into())
            }
            _ => self.named(name),
        }
    }

    fn named(&mut self, name: &str) -> Result<Value, String> {
        let index = if self.eat("[") {
            let v = self.choice()?;
            self.need("]")?;
            Some(self.number(&v)?)
        } else {
            None
        };
        let Some(v) = self.values.get(name) else {
            return if self.idle {
                Ok(0.0.into())
            } else {
                Err(format!("Unbekannter Wert: {name}"))
            };
        };
        match (v, index) {
            (Value::List(l), Some(i)) => {
                // Fehlt der Wert für ein Werkzeug, gilt der erste
                let at = if i >= 0.0 { l.get(i as usize) } else { None };
                let v = at.or(l.first());
                v.cloned().ok_or_else(|| format!("Kein Wert in {name}"))
            }
            (v, _) => Ok(v.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        HashMap::from([
            ("temp", [220.0, 250.0].into()),
            ("tool", 1.0.into()),
            ("z", 40.0.into()),
            ("speed", 16.8.into()),
            ("material", Value::List(vec!["PLA".into(), "PETG".into()])),
            ("plate", "Textured PEI Plate".into()),
        ])
    }

    fn done(text: &str) -> String {
        fill_in(text, &values()).unwrap()
    }

    #[test]
    fn values_and_sums() {
        assert_eq!(done("M104 S[temp] ; x"), "M104 S220 ; x");
        assert_eq!(done("M104 S{temp[tool]-20}"), "M104 S230");
        assert_eq!(done("G1 F{speed/(0.3*0.5)/ 4 * 60}"), "G1 F1680");
        assert_eq!(done("G29.1 Z{-0.003}{+0.0}"), "G29.1 Z-0.0030");
        assert_eq!(done("{max((z/2), 200)} {tool % 2} {temp[7]}"), "200 1 220");
        assert_eq!(done("{(temp[0] != -1 ? temp[1] : 5)}"), "250");
    }

    #[test]
    fn only_one_branch_runs() {
        let t = "a{if z > 80}b{elsif(z>30)||(z == 1)}c{elsif z > 20}d{else}e{endif}f";
        assert_eq!(done(t), "acf");
        assert_eq!(done("{if material[tool]==\"PLA\"}x{else}y{endif}"), "y");
        let inner = "{if z<1}{if z>2}a{else}b{endif}{else}{if (z + 100.0) < 250}c{endif}{endif}";
        assert_eq!(done(inner), "c");
        assert_eq!(done("{if plate==\"Textured PEI Plate\"}ja{endif}"), "ja");
        assert_eq!(done("{if !(z>1) && gibtsnicht}x{endif}"), "");
    }

    #[test]
    fn nothing_unclear_gets_through() {
        for bad in [
            "G1 Z{hoehe}",
            "G1 Z[hoehe]",
            "G1 Z{z",
            "{if z>1}G1",
            "{endif}",
            "{z z}",
            "{z/0}",
            "{material+1}",
        ] {
            assert!(fill_in(bad, &values()).is_err(), "{bad}");
        }
    }

    #[test]
    fn brackets_can_be_nested_and_numbers_rounded_up() {
        let mut v = Values::new();
        v.insert("heat", [200.0, 230.0].into());
        v.insert("next", 1.0.into());
        assert_eq!(
            fill_in("M109 S[heat[next]] T1", &v).unwrap(),
            "M109 S230 T1"
        );
        assert_eq!(
            fill_in("SYNC T{ceil(heat[next] / 100) * 5}", &v).unwrap(),
            "SYNC T15"
        );
    }
}
