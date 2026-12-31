//! Was das System vorgibt: Aussehen, Uhrzeit, Browser.

use crate::theme::Theme;

/// Meldet die Einstellung sofort und bei jeder Änderung am Aussehen. `true` ist dunkel.
#[cfg(target_os = "linux")]
pub fn watch(tell: impl Fn(bool) + Send + 'static) {
    std::thread::spawn(move || {
        // Ohne Portal bleibt es bei der Vorgabe des Fensters
        let _ = pollster::block_on(follow(&tell));
    });
}

#[cfg(target_os = "linux")]
async fn follow(tell: &impl Fn(bool)) -> zbus::Result<()> {
    use zbus::export::futures_core::Stream;
    use zbus::{Connection, OwnedVariant, Proxy, Variant};
    const SPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";

    fn number(v: &Variant<'_>) -> Option<u32> {
        match v {
            Variant::U32(n) => Some(*n),
            Variant::Variant(inner) => number(inner),
            _ => None,
        }
    }

    let bus = Connection::session().await?;
    let portal = Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    // Erst zuhören, dann fragen: So geht keine Änderung verloren
    let mut changes = std::pin::pin!(portal.receive_signal("SettingChanged").await?);
    let now: OwnedVariant = portal.call("Read", &(SPACE, KEY)).await?;
    let mut dark = number(&now).is_none_or(|n| n != 2);
    tell(dark);
    while let Some(change) = std::future::poll_fn(|cx| changes.as_mut().poll_next(cx)).await {
        let body = change.body();
        let (space, key, value): (String, String, Variant<'_>) = body.deserialize()?;
        match (space.as_str(), key.as_str(), number(&value)) {
            (SPACE, KEY, Some(n)) => dark = n != 2,
            // Daran ist eine andere Farbwelt von NIWOE zu erkennen
            ("org.gnome.desktop.interface", "gtk-theme", _) => {}
            _ => continue,
        }
        tell(dark);
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn watch(_: impl Fn(bool) + Send + 'static) {}

/// Der Desktop nennt sich so.
#[cfg(target_os = "linux")]
fn runs_on(desktop: &str) -> bool {
    let name = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    name.split(':').any(|n| n.eq_ignore_ascii_case(desktop))
}

/// niri kann Fenster nicht ablegen, dort täte der Knopf nichts. Der Kompositor von NIWOE
/// spricht dieselbe Sprache, kann es aber: Er ist am Namen seiner Leitung zu erkennen.
#[cfg(target_os = "linux")]
pub fn minimizes() -> bool {
    std::env::var("NIRI_SOCKET").map_or(true, |s| s.contains("niwoe-compositor"))
}

/// Das Aussehen, das im NIWOE-Desktop eingestellt ist. Andere sagen nur hell oder dunkel.
#[cfg(target_os = "linux")]
pub fn chosen() -> Option<Theme> {
    if !runs_on("NIWOE") {
        return None;
    }
    let settings = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    crate::theme::from_settings(&std::fs::read_to_string(settings.join("niwoe/config.toml")).ok()?)
}

#[cfg(not(target_os = "linux"))]
pub fn chosen() -> Option<Theme> {
    None
}

/// Öffnet eine Seite im Browser.
pub fn browse(url: &str) {
    let mut command = if cfg!(windows) {
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    let url = url.to_owned();
    // Wer es öffnet, soll danach nicht als Rest liegen bleiben
    std::thread::spawn(move || command.arg(url).status());
}

/// Die Uhrzeit hier vor Ort.
pub fn clock() -> Option<(u32, u32)> {
    let out = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "echo %TIME%"])
            .output()
    } else {
        std::process::Command::new("date").arg("+%H:%M").output()
    };
    let text = String::from_utf8(out.ok()?.stdout).ok()?;
    let mut parts = text.trim().split(':');
    Some((
        parts.next()?.trim().parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}
