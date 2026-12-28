//! Hell oder dunkel, wie das System es vorgibt.

/// Meldet die Einstellung sofort und bei jeder Änderung. `true` ist dunkel.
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
    if let Some(n) = number(&now) {
        tell(n != 2);
    }
    while let Some(change) = std::future::poll_fn(|cx| changes.as_mut().poll_next(cx)).await {
        let body = change.body();
        let (space, key, value): (String, String, Variant<'_>) = body.deserialize()?;
        if let (SPACE, KEY, Some(n)) = (space.as_str(), key.as_str(), number(&value)) {
            tell(n != 2);
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn watch(_: impl Fn(bool) + Send + 'static) {}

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
