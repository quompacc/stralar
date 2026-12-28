# Stralar Studio

Ein Slicer für 3D-Drucker als eigenständiges Programm in Rust. Kein Browser, kein Tauri:
Fenster mit `winit`, alles Sichtbare zeichnet das Programm selbst mit `wgpu`.

Stand: am Anfang. Teile laden, bearbeiten, anordnen, berechnen, ansehen, prüfen und als G-Code sichern geht.
Von Druckern im eigenen Netz zeigt es Zustand und Kamerabild. Senden geht an X1-Modelle, erprobt an
einem X1 Carbon, und an einen Voron mit Klipper, dort noch nicht erprobt.

## Starten

    cargo run -p stralar-studio -- teil.stl

Ein Paket für Void Linux, mit Eintrag im Startmenü, baut `packaging/void.sh` nach `target/paket`.

## Aufbau

| Ordner | Aufgabe |
| --- | --- |
| `crates/stralar-data` | Drucker, Profile, Filamente und alle Einstellungen |
| `crates/stralar-mesh` | Teile laden (3MF, STL), hinlegen, zerschneiden, bemalen, kombinieren, beschriften |
| `crates/stralar-gcode` | G-Code lesen, prüfen, Fortschritt neu schreiben |
| `crates/stralar-printer` | Drucker im Netz: Zustand und Kamerabild holen, Modell und Düse vergleichen, Drucke senden, anhalten und abbrechen |
| `crates/stralar-core` | der Rechenkern: [docs/KERN.md](docs/KERN.md) |
| `crates/stralar-engine` | Einstellungen für den Kern, daraus geprüfter G-Code |
| `crates/stralar-studio` | Fenster und Oberfläche |

`data/` entsteht mit `tools/uebernehmen.py <altes Stralar> <Orca-Profile>` und wird nicht von Hand geändert.

## Herkunft

Druckprofile stammen aus dem bisherigen Stralar Studio, Filamente und Abläufe der Drucker aus
[OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer) 2.5.4 (AGPL-3.0).
Schrift: Adwaita Sans (SIL Open Font License, siehe `assets/`).

Lizenz: AGPL-3.0-only
