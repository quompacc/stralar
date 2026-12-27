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
| Wände mit wechselnder Breite (in den Profilen „Arachne“) | `adaptive.rs`, `thin.rs` | fertig |
| Stützen, Trennschicht | `support/` | fertig, ohne aufgemalte Stützen und ohne Materialwahl |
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

## Wände mit wechselnder Breite

Von außen nach innen, je Wand mit der Bahnbreite *b*:

| Dicke der Stelle | Was gedruckt wird |
|---|---|
| ab 2,4 *b* | ein Ring mit normaler Breite, innen geht es weiter |
| 1,5 bis 2,4 *b* | zwei Raupen, jede die halbe Dicke, am Ende als Kehre verbunden |
| 0,25 bis 1,5 *b* | eine Raupe auf der Mittellinie, mindestens 0,5 *b* breit |
| darunter | nichts, das ist nicht druckbar |

Mitte und Dicke kommen aus dem Kreis, der beide Seiten berührt. Ein Voronoi-Diagramm wie bei
Arachne braucht es dafür nicht. Eine Bibliothek dafür (`boostvoronoi`) war geprüft und verworfen:
nach eigener Angabe fehlerhaft, mit vielen Abhängigkeiten.

## Stützen

- **Was Halt braucht** (`need.rs`): alles flacher als der eingestellte Winkel. Eine einzelne kleine
  Stufe zählt nicht, eine Schräge aus vielen kleinen Stufen schon.
- **Luft** (`room.rs`): über und unter jeder Stütze bleiben 0,2 mm frei, mindestens eine Schicht.
  Im alten Kern galt das nur für Säulen, Bäume klebten am Teil.
- **Bäume** (`tree.rs`): die Methode der Einflussbereiche. Sie stammt aus Cura, auch Orca und Bambu
  Studio benutzen sie. Übernommen ist das Verfahren, der Code ist eigener.
  1. Von oben nach unten wird für jeden Ast der ganze Bereich mitgeführt, in dem seine Mitte liegen
     könnte. Er wächst je Schicht um eine Neigung von 25°, nur beim Ausweichen steiler. Verbotene
     Stellen fallen weg. Treffen sich zwei Bereiche, wird aus zwei Ästen einer.
  2. Von unten nach oben bekommt jeder Ast seinen Ort, so nah wie möglich an dem darunter.
  3. Der ganze Baum wird geglättet, ohne dass ein Ast ans Teil gerät.

  Anders als bei Bambu: Spitzen nur alle 4 mm, weil die dichte Schicht dazwischen spannt.
- **Säulen** (`column.rs`): gerade nach unten, ein Ring hält die Linien zusammen.
- Am Ende fällt weg, was selbst nichts unter sich hätte.

## Vergleich mit dem alten Kern

`cargo test -p stralar-engine compare -- --nocapture` misst Umriss, Wände, Füllung und volle Flächen
in jeder Schicht. Bei Wänden mit wechselnder Breite misst es, wie viel leer bleibt und wie viel doppelt
gedruckt wird, bei Stützen Material und Abstand. Eigene Modelle kommen mit `STRALAR_TEILE=<ordner>` dazu.
