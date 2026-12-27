# Stralar Studio

Ein Slicer für 3D-Drucker als eigenständiges Programm in Rust. Kein Browser, kein Tauri:
Fenster mit `winit`, alles Sichtbare zeichnet das Programm selbst mit `wgpu`.

Stand: am Anfang. Teile laden, anordnen, berechnen, ansehen, prüfen und als G-Code sichern geht.
Eine Verbindung zum Drucker gibt es noch nicht.

## Starten

    cargo run -p stralar-studio -- teil.stl

Zum Berechnen braucht es übergangsweise den Kern des alten Stralar Studio. Er wird gesucht in
`STRALAR_ENGINE`, neben dem Programm und in `kern-alt/`.

## Aufbau

| Ordner | Aufgabe |
| --- | --- |
| `crates/stralar-data` | Drucker, Profile, Filamente und alle Einstellungen |
| `crates/stralar-mesh` | Teile laden, drehen, skalieren |
| `crates/stralar-gcode` | G-Code lesen, prüfen, Fortschritt neu schreiben |
| `crates/stralar-core` | der neue Rechenkern, im Aufbau: [docs/KERN.md](docs/KERN.md) |
| `crates/stralar-engine` | Auftrag an den Kern, Ergebnis geprüft zurück |
| `crates/stralar-studio` | Fenster und Oberfläche |

`data/` entsteht mit `tools/uebernehmen.py <altes Stralar> <Orca-Profile>` und wird nicht von Hand geändert.

## Herkunft

Druck- und Druckerprofile stammen aus dem bisherigen Stralar Studio, die Filamente aus
[OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer) 2.5.4 (AGPL-3.0).
Schrift: Adwaita Sans (SIL Open Font License, siehe `assets/`).

Lizenz: AGPL-3.0-only
