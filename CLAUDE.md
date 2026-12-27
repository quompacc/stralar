# Regeln für Stralar

- **Sicherheit zuerst.** Nichts wird an einen echten Drucker geschickt oder dort bewegt, ohne dass
  der Nutzer es ausdrücklich freigibt. Ein falsch gewählter Drucker hat schon einmal einen Druckkopf
  zerstört: Jede Datei geht durch `stralar_gcode::check`, und eine mit Befund lässt sich nicht sichern.
- **Jede sichtbare Einstellung wirkt.** Was noch nicht geht, wird nicht gezeigt.
- Alles in Rust, kein Webview. Läuft unter Linux, Windows und Mac: nichts Betriebssystemeigenes
  ohne Abzweig (`cfg`) und Ersatz.
- 100 % erst nach der letzten Druckbewegung.
- `data/` ist erzeugt (`tools/uebernehmen.py`), nie von Hand ändern.
- Texte in der Oberfläche: deutsch, kurz, ohne Fachjargon. Symbole nie ohne Namen, außer
  Papierkorb, Schließen und Zurücksetzen direkt am Eintrag.
- Alles hat seinen festen Ort (`view_side.rs`): Seitenleiste immer rechts und gleich breit, oben Drucker,
  Material und Druckplatte, unten der große Knopf. Links oben Werkzeuge, links unten Blickrichtungen, rechts oben
  die Teile. Einfach und Profi haben dieselben Themen in derselben Reihenfolge.
- Farben nur aus `theme.rs`, hell und dunkel prüfen.
- Rust-Dateien höchstens 600 Zeilen (Test `tidy.rs`), ein Thema je Datei. Neue Abhängigkeiten vorher
  nennen.
- Schichten: `mesh`, `data`, `gcode` und `core` kennen einander kaum und nie die Oberfläche; `engine`
  verbindet sie; nur `studio` zeichnet. Keine Verweise nach oben.
- Kommentare sagen das Warum und die Einheit, nicht was der Code ohnehin zeigt. Jede Datei und jedes
  öffentliche Ding mit einem Satz, was es ist. Kein toter Code, nichts auf Vorrat.
- Keine Seriennummern, Zugangscodes oder eigenen Modelle des Nutzers ins Repo.

Vor jedem Commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`. Bilder der Oberfläche ohne Fenster:
`STRALAR_BILDER=<ordner> cargo test -p stralar-studio every_page` (schreibt PPM).
