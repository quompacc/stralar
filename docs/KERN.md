# Der neue Rechenkern

`crates/stralar-core` rechnet in Millimetern und kennt weder Drucker noch Oberfläche.
`stralar-engine` übersetzt die Einstellungen (`params.rs`) und verbindet alles.

**Stand:** Das Programm rechnet noch mit dem alten Kern. Der neue löst ihn erst ab, wenn er alles
kann, was die Oberfläche anbietet, und der fertige G-Code dieselbe Prüfung besteht.

## Weg eines Drucks

| Schritt | Datei | Stand |
|---|---|---|
| Dreiecke in Schichten schneiden | `cut.rs` | fertig, ohne adaptive Schichthöhe |
| Flächen verbinden, abziehen, versetzen | `region.rs` | fertig |
| Decke, Boden, voll, Füllung, Brücke | `surfaces.rs` | fertig |
| Wände mit fester Breite, Lücken | `walls.rs` | fertig |
| Füllmuster | `infill.rs`, `waves.rs` | Linien, Gitter, Dreieck, Wabe, Gyroid, Ringe |
| Bahnen je Schicht | `plan.rs` | fertig für das oben |
| Wände mit wechselnder Breite (Arachne) | | offen, Standard in allen Profilen |
| Stützen, Trennschicht | | offen |
| Skirt, Rand, Floß | | offen |
| Reihenfolge, Naht, Fahrwege | | offen |
| Tempo, Kühlung, G-Code, Reinigungsturm | | offen |

Auch offen: Bügeln, raue Oberfläche, Kreisausgleich, Überhang-Erkennung, eine Wand oben,
Locked-zag, Vase, mehrere Materialien.

## Bewusst anders als der alte Kern

- Geschnitten wird in der Mitte der Schicht statt an der Oberkante: Schrägen werden maßhaltig.
- Eine angefangene letzte Schicht zählt ab der halben Höhe, bisher fiel sie immer weg.
- Undichte Netze: Lücken bis 0,2 mm werden geschlossen, doppelte Flächen stören nicht.
- Gerechnet wird auf 0,0001 mm genau statt auf 0,01 mm.
- Zu kleine Füllflächen werden voll gedruckt, bisher blieben sie leer.
- Ringförmige Brücken werden ohne ihr Loch gefüllt.
- Mit Elefantenfuß-Ausgleich liegt die Füllung der ersten Schicht nicht mehr auf der Wand.
- Keine Lückenlinien mehr an glatten Kanten. Der alte Kern druckte sie zum Teil außerhalb des Teils.

## Vergleich mit dem alten Kern

`cargo test -p stralar-engine compare -- --nocapture` misst Umriss, Wände, Füllung und volle Flächen
in jeder Schicht. Eigene Modelle kommen mit `STRALAR_TEILE=<ordner>` dazu.
