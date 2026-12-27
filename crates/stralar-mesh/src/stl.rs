use crate::Triangle;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    Empty,
    Broken,
    TooLarge,
    /// Eine 3MF-Datei, in der nur der fertige Druck steht.
    OnlyPrint,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LoadError::Empty => "Die Datei enthält keinen Körper",
            LoadError::Broken => "Die Datei ist beschädigt",
            LoadError::TooLarge => "Die Datei ist zu groß",
            LoadError::OnlyPrint => "Die Datei enthält nur einen fertigen Druck, kein Teil",
        })
    }
}

impl std::error::Error for LoadError {}

/// Mehr Dreiecke nimmt das Programm nicht an.
pub(crate) const MOST: usize = 30_000_000;

/// Liest STL, binär oder als Text.
pub fn load_stl(bytes: &[u8]) -> Result<Vec<Triangle>, LoadError> {
    // Auch binäre Dateien beginnen manchmal mit „solid": Die Länge entscheidet
    let count = bytes
        .get(80..84)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if let Some(count) = count
        && count
            .checked_mul(50)
            .and_then(|n| n.checked_add(84))
            .is_some_and(|n| n <= bytes.len() && (n == bytes.len() || !bytes.starts_with(b"solid")))
    {
        if count > MOST {
            return Err(LoadError::TooLarge);
        }
        let list = bytes[84..84 + count * 50]
            .as_chunks::<50>()
            .0
            .iter()
            .map(|c| {
                std::array::from_fn(|p| {
                    std::array::from_fn(|a| {
                        let at = 12 + p * 12 + a * 4;
                        f32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]])
                    })
                })
            })
            .collect();
        return clean(list);
    }
    if !bytes.starts_with(b"solid") {
        return Err(LoadError::Broken);
    }
    let text = String::from_utf8_lossy(bytes);
    let mut points = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("vertex") else {
            continue;
        };
        let mut n = rest.split_whitespace().map(str::parse::<f32>);
        let mut next = || n.next().and_then(Result::ok).ok_or(LoadError::Broken);
        points.push([next()?, next()?, next()?]);
        if points.len() > MOST * 3 {
            return Err(LoadError::TooLarge);
        }
    }
    if !points.len().is_multiple_of(3) {
        return Err(LoadError::Broken);
    }
    clean(
        points
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
    )
}

/// Wirft Dreiecke ohne Fläche weg und prüft die Zahlen.
pub(crate) fn clean(mut list: Vec<Triangle>) -> Result<Vec<Triangle>, LoadError> {
    if list
        .iter()
        .flatten()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 1e6)
    {
        return Err(LoadError::Broken);
    }
    list.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
    if list.is_empty() {
        Err(LoadError::Empty)
    } else {
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binary(triangles: &[Triangle]) -> Vec<u8> {
        let mut out = vec![0u8; 80];
        out.reserve(4 + triangles.len() * 50);
        out.extend((triangles.len() as u32).to_le_bytes());
        for t in triangles {
            // Die Richtung der Fläche liest niemand
            for v in [0f32; 3].iter().chain(t.iter().flatten()) {
                out.extend(v.to_le_bytes());
            }
            out.extend([0, 0]);
        }
        out
    }

    const T: Triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

    #[test]
    fn binary_files() {
        assert_eq!(load_stl(&binary(&[T, T])).unwrap(), [T, T]);
    }

    #[test]
    fn text_files_and_broken_ones() {
        let text = b"solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid";
        assert_eq!(load_stl(text).unwrap(), [T]);
        assert_eq!(load_stl(b"solid leer"), Err(LoadError::Empty));
        assert_eq!(load_stl(b"irgendwas"), Err(LoadError::Broken));
        let mut cut = binary(&[T, T]);
        cut.truncate(120);
        assert_eq!(load_stl(&cut), Err(LoadError::Broken));
    }
}
