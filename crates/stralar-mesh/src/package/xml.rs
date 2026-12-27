//! Geht die Tags eines XML-Texts der Reihe nach durch. Text zwischen den Tags zählt nicht.

use std::borrow::Cow;

/// Ein Tag ohne sein Kürzel für den Namensraum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tag<'a> {
    pub name: &'a str,
    /// Ein schließendes Tag.
    pub closes: bool,
    /// `<…/>`: öffnet und schließt zugleich.
    pub empty: bool,
    attributes: &'a str,
}

pub struct Tags<'a> {
    rest: &'a str,
}

pub fn tags(text: &str) -> Tags<'_> {
    Tags { rest: text }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let at = self.rest.find('<')?;
            let text = &self.rest[at + 1..];
            // Kommentare und Vorspann überspringen
            let skip = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>"), ("!", ">")]
                .into_iter()
                .find(|s| text.starts_with(s.0));
            if let Some((from, to)) = skip {
                let end = text[from.len()..].find(to)?;
                self.rest = &text[from.len() + end + to.len()..];
                continue;
            }
            let end = end(text)?;
            self.rest = &text[end + 1..];
            let body = &text[..end];
            let (closes, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
            let (empty, body) = body.strip_suffix('/').map_or((false, body), |b| (true, b));
            let split = body.find(char::is_whitespace).unwrap_or(body.len());
            return Some(Tag {
                name: local(&body[..split]),
                closes,
                empty,
                attributes: &body[split..],
            });
        }
    }
}

/// Das Ende eines Tags. In Anführungszeichen darf ein `>` stehen.
fn end(text: &str) -> Option<usize> {
    let mut quote = None;
    text.bytes().position(|b| match quote {
        Some(q) => {
            if b == q {
                quote = None;
            }
            false
        }
        None if b == b'"' || b == b'\'' => {
            quote = Some(b);
            false
        }
        None => b == b'>',
    })
}

impl<'a> Tag<'a> {
    pub fn opens(&self, name: &str) -> bool {
        !self.closes && self.name == name
    }

    /// Alle Attribute, Namen ohne Kürzel, Werte noch verschlüsselt.
    fn attributes(&self) -> impl Iterator<Item = (&'a str, &'a str)> + use<'a> {
        let mut rest = self.attributes;
        std::iter::from_fn(move || {
            let (name, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| "\"'".contains(*c))?;
            let (value, more) = after[1..].split_once(quote)?;
            rest = more;
            Some((local(name.trim()), value))
        })
    }

    pub fn has(&self, name: &str) -> bool {
        self.attributes().any(|a| a.0 == name)
    }

    pub fn get(&self, name: &str) -> Option<Cow<'a, str>> {
        self.attributes().find(|a| a.0 == name).map(|a| plain(a.1))
    }

    /// Drei Zahlen in einem Durchgang: Ecken und Dreiecke gibt es zu Hunderttausenden.
    pub fn three<T: std::str::FromStr>(&self, names: [&str; 3]) -> Option<[T; 3]> {
        let mut out = [None, None, None];
        for (name, value) in self.attributes() {
            if let Some(k) = names.iter().position(|n| *n == name) {
                out[k] = value.trim().parse().ok();
            }
        }
        let [a, b, c] = out;
        Some([a?, b?, c?])
    }
}

/// Löst `&amp;` und Ähnliches auf. Unbekanntes bleibt stehen.
fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').unwrap_or(0);
        let code = rest.get(1..end).unwrap_or("");
        let known = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code.strip_prefix('#').and_then(|n| {
                let n = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => n.parse(),
                };
                char::from_u32(n.ok()?)
            }),
        };
        match known {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_values_are_found() {
        let text = "<?xml version='1'?><!-- <no/> --><a:b p:x='1 > 0' y = \"&lt;&#228;&amp;&oh;\"><c/>text</a:b><d";
        let all: Vec<Tag> = tags(text).collect();
        assert_eq!(all.len(), 3);
        assert!(all[0].opens("b") && all[1].empty && all[2].closes);
        assert_eq!(all[0].get("x").as_deref(), Some("1 > 0"));
        assert_eq!(all[0].get("y").as_deref(), Some("<ä&&oh;"));
        assert!(!all[0].has("z") && all[1].get("x").is_none());
    }
}
