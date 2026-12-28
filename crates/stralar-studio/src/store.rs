//! Merkt sich Drucker, Material, Einstellungen und die Verbindung.

use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;

/// Drucker, Material und Einstellungen.
pub const STATE: &str = "stand.json";
/// Eigene Filamente und Druckprofile.
pub const SHELF: &str = "eigene.json";
/// Die Verbindung zum Drucker, samt Zugangscode.
pub const DEVICE: &str = "verbindung.json";

fn file(name: &str) -> Option<PathBuf> {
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
    Some(base.join("stralar-studio").join(name))
}

/// Liest eine Datei. Eine unlesbare kommt zur Seite, statt beim nächsten Sichern verloren zu gehen.
pub fn load(name: &str) -> Option<Value> {
    let file = file(name)?;
    let got = serde_json::from_slice(&std::fs::read(&file).ok()?);
    if let Err(e) = &got {
        eprintln!("stralar-studio: {name} ist unlesbar: {e}");
        let _ = std::fs::rename(&file, file.with_extension("defekt"));
    }
    got.ok()
}

/// Schreibt erst daneben und tauscht dann: So bleibt nie eine halbe Datei. Lesen darf sie nur
/// der Nutzer selbst.
pub fn save(name: &str, v: &Value) -> std::io::Result<()> {
    let Some(file) = file(name) else {
        return Ok(());
    };
    let Some(folder) = file.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(folder)?;
    let next = file.with_extension("neu");
    // Ein Rest von früher hätte noch seine alten Rechte
    let _ = std::fs::remove_file(&next);
    let mut how = std::fs::OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(&next)?.write_all(&serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(next, file)
}
