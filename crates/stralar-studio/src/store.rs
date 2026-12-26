//! Merkt sich Drucker, Material und Einstellungen.

use serde_json::Value;
use std::path::PathBuf;

fn file() -> Option<PathBuf> {
    let var = |n: &str| {
        std::env::var_os(n)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    Some(base.join("stralar-studio").join("stand.json"))
}

pub fn load() -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()
}

/// Schreibt erst daneben und tauscht dann: So bleibt nie eine halbe Datei.
pub fn save(v: &Value) -> std::io::Result<()> {
    let Some(file) = file() else { return Ok(()) };
    let Some(folder) = file.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(folder)?;
    let next = file.with_extension("neu");
    std::fs::write(&next, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(next, file)
}
