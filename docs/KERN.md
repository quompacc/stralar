# Der neue Rechenkern

`crates/stralar-core` rechnet in Millimetern und kennt weder Drucker noch Oberfläche.
`stralar-engine` übersetzt die Einstellungen (`params.rs`) und verbindet alles.

**Stand:** Das Programm rechnet Drucke aus einem Material noch mit dem alten Kern, Drucke aus mehreren
schon mit dem neuen (Grund: unten bei „Mehrere Materialien“). Der neue löst den alten ganz ab, wenn er alles
kann, was die Oberfläche anbietet, und der fertige G-Code dieselbe Prüfung besteht.

## Weg eines Drucks

| Schritt | Datei | Stand |
|---|---|---|
| Dreiecke in Schichten schneiden | `cut.rs` | fertig, ohne adaptive Schichthöhe |
| Flächen verbinden, abziehen, versetzen | `region.rs` | fertig |
| Decke, Boden, voll, Füllung, Brücke | `surfaces.rs` | fertig |
| Wände mit fester Breite, Lücken | `walls.rs` | fertig |
| Füllmuster | `infill.rs`, `rows.rs`, `waves.rs` | Linien, Gitter, Dreieck, Wabe, Gyroid, Ringe |
| Bahnen je Schicht | `plan.rs` | fertig für das oben |
| Wände mit wechselnder Breite (in den Profilen „Arachne“) | `adaptive.rs`, `thin.rs` | fertig |
| Stützen, Trennschicht | `support/` | fertig, ohne aufgemalte Stützen |
| Umrandung, Rand, Ohren, Windschutz, Floß | `adhesion.rs` | fertig |
| Naht, auch schräg | `seam.rs`, `order.rs` | fertig, ohne aufgemalte Naht |
| Reihenfolge und Fahrwege | `order.rs`, `travel.rs` | fertig für „Schicht für Schicht“ |
| Überhang jeder Wandstelle messen | `overhang.rs` | fertig |
| Tempo, Kühlung, Filament, Rückzug | `stralar-engine`: `pace.rs`, `cool.rs`, `head.rs` | fertig |
| Abläufe der Drucker, G-Code, Druckzeit | `stralar-gcode`: `template.rs`, `write.rs`, `time.rs` | fertig |
| Folge der Materialien, Reinigungsturm | `tools.rs`, `tower.rs` | fertig für Drucker mit einer Düse |
| Materialwechsel | `stralar-engine/src/change.rs` | fertig für Drucker mit einer Düse |
| Alles zusammen | `stralar-engine/src/own.rs` (`slice_own`) | fertig |

Auch offen: Bügeln, raue Oberfläche, Kreisausgleich, eine Wand oben,
Locked-zag, Crosshatch, Vase, adaptive Schichthöhe, Füllung über mehrere Schichten, Bögen fahren, eigener
Linienabstand der Säulen, mehrere Materialien auf H2C, H2D und X2D (zwei Düsen), Teil für Teil drucken. Letzteres braucht die Maße des
Druckkopfs je Drucker, sonst fährt er in fertige Teile. Der alte Kern bot die Einstellung an, druckte aber
nie so. Deshalb zeigt die Oberfläche sie nicht mehr.

## Bewusst anders als der alte Kern

- Geschnitten wird in der Mitte der Schicht statt an der Oberkante: Schrägen werden maßhaltig.
- Eine angefangene letzte Schicht zählt ab der halben Höhe, bisher fiel sie immer weg.
- Undichte Netze: Lücken bis 0,2 mm werden geschlossen, doppelte Flächen stören nicht.
- Gerechnet wird auf 0,0001 mm genau statt auf 0,01 mm.
- Zu kleine Füllflächen werden voll gedruckt, bisher blieben sie leer.
- Ringförmige Brücken werden ohne ihr Loch gefüllt.
- Mit Elefantenfuß-Ausgleich liegt die Füllung der ersten Schicht nicht mehr auf der Wand.
- Bahnen liegen enger, als sie breit sind (`packed` in `params.rs`). Der alte Kern legte sie im
  vollen Abstand, förderte aber nur ihren ovalen Querschnitt: In vollen Flächen fehlten etwa 10 %.
- Die unterste volle Schicht über Füllung wird als dicke Brücke gespannt. Dafür entfallen die vier vollen
  Schichten, die der alte Kern darunter legte. „Dicke innerer Brücken“ hat damit keine Wirkung
  mehr und muss beim Umstieg aus der Oberfläche.
- Volle Flächen bis acht Bahnen Breite werden längs gefüllt statt quer (`strips.rs`), sichtbare bis drei.
- Unterschiede unter 5 % der Bahnbreite zwischen zwei Schichten sind keine Stufe.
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

## Haftung

- Der Rand geht auch um Stützen und liegt nirgends auf ihnen. „Außen und innen“ füllt auch Löcher,
  im alten Kern war das wie „nur außen“.
- Die Umrandung läuft um alles gemeinsam und steht außerhalb von allem, was so hoch ist wie sie.
- Zwischen Floß und Teil bleiben 0,1 mm Luft. Im alten Kern klebte es fest.

## Naht

Ausgerichtet heißt: Die beste Ecke im ganzen Teil fängt an, eine Innenecke zählt mehr als eine
Außenecke. Von dort läuft die Naht Schicht für Schicht nach oben und unten zum nächsten Ort weiter.
Die Wand hört 0,15 Bahnbreiten vor der Naht auf, damit dort kein Buckel entsteht. Bei der schrägen
Naht ergeben Anfang und Ende zusammen überall genau eine volle Bahn.

## Reihenfolge und Fahrwege

- Umrandung, Rand, Stützen, dann ein Stück des Teils nach dem anderen, in einer kurzen Runde.
- Je Stück: jede Außenwand nach ihren Innenwänden, dann Verdecktes, zuletzt die Oberseite.
- Nachbarlinien sind am Rand verbunden, das Gitter ist oft ein einziger Zug.
- Sichtbare Flächen (`rows.rs`): Jede Linie kommt erst, wenn alle vor ihr liegen, die sie berührt.
  So glänzt die Fläche überall gleich.
- Jede Leerfahrt weiß, ob sie über Luft, eine Wand oder etwas Sichtbares führt. Nur dort muss das
  Filament immer zurück.

## Vergleich mit dem alten Kern

`cargo test -p stralar-engine compare -- --nocapture` misst Umriss, Wände, Füllung und volle Flächen
in jeder Schicht. Bei Wänden mit wechselnder Breite misst es, wie viel leer bleibt und wie viel doppelt
gedruckt wird, bei Stützen Material und Abstand, bei Fahrten Weg und Rückzüge. Eigene Modelle kommen mit `STRALAR_TEILE=<ordner>` dazu.

## Mehrere Materialien

- **Der alte Kern schrieb für einen Wechsel nur `T1`**: ohne Schneiden, ohne Spülen, ohne sicheren Abstand
  zum Teil. Die Prüfung verweigert solche Dateien jetzt. Deshalb rechnet das Programm Drucke aus mehreren
  Materialien schon mit dem neuen Kern. Was der dafür noch nicht kann, sagt es (`missing` in `run.rs`).
- **Ablauf** (`change.rs`): der des Druckers aus den Orca-Profilen, ohne Melodien und Statuszeilen. Die
  Nummer eines Materials in der Datei ist sein Platz.
- **Folge** (`tools.rs`): Eine Schicht fängt mit dem Material an, mit dem die vorige aufhört. Aus dem anderen
  Material sind nur die zwei Lagen der Trennschicht direkt am Teil: Eine dritte kostet zwei Wechsel
  mehr und berührt das Teil nicht.
- **Spülmenge**: Das neue Material verdünnt das alte in der Düse, der Rest nimmt also mit jeder Füllung um
  denselben Anteil ab. Gespült wird, bis er unter 1 % liegt. Der Wechsel von Schwarz zu Weiß
  braucht rund 600 mm³, der von Weiß zu Schwarz rund 300. Die Formel ist noch nicht am Drucker geprüft.
- **Turm** (`tower.rs`): Seine Wände sind immer aus dem Material des Teils. PLA und PETG haften nicht
  aneinander, bei gemischten Wänden könnte er auseinanderfallen. Ohne Wechsel in der Schicht ist er fast
  leer, über dem letzten Wechsel hört er auf. Er steht auf dem nächsten freien Platz neben dem Teil.
- **Trennschicht ohne Luft**, wenn sich die Materialien nicht verbinden (PLA und PETG, Stützmaterial,
  PVA, BVOH). Die Unterseite des Teils liegt dann auf und wird glatt.
- **Entfernte Einstellungen**: „Turm ohne leere Schichten“ (der Kopf stieße beim Hinunterfahren ans Teil),
  „Trennschicht im Turm“, „Im Turm abkühlen“, „Tempo beim Anheben“ (ohne Wirkung) und die deckenden
  Schichten (kommen mit dem Bemalen zurück).
- **Vergleich mit Bambu Studio 2.9** (X1 Carbon, PLA, Trennschicht aus PETG, je zwei Wechsel): Baumtest
  19,7 statt 28,6 min, großer Tisch 56,9 statt 66,2 min. Der Unterschied kommt vor allem vom Turm.

## Tempo, Kühlung und G-Code

- **Druckzeit** (`time.rs`): mit Anfahren, Bremsen und Ecken, nach den Grenzen des Druckers. Ohne
  Aufheizen und Kalibrieren. Gilt auch für Dateien des alten Kerns und für den Fortschritt am Drucker.
- **Vergleich mit Bambu Studio 2.9** (sieben Drucke, X1 Carbon, PLA Basic): Auf Bambus Dateien weicht
  diese Zeitrechnung höchstens 3 % von Bambus eigener Angabe ab. Gegen einen echten Druck ist sie
  noch nicht geprüft.
- **Kleine Schichten** werden von oben gebremst: das Schnellste zuerst, die Außenwand zuletzt. Der
  alte Kern bremste alles gleich und wartete dann mit stehender Düse auf dem Teil.
- **Zurückziehen**: Die Düse streift dabei auf der letzten Bahn ab und hebt schräg ab, während sie
  schon fährt.
- **Beschleunigung** steht als `M204 S`, wie bei Bambu. Der alte Kern schrieb `P` und `T` getrennt.
- **Platzhalter** in den Abläufen: Ein unbekannter Name bricht ab. Der alte Kern setzte still 0 ein.
  Die Höhe des Drucks und die Fläche der ersten Schicht sind echte Werte.
- **Anfang**: zurückziehen, anheben, dann geradewegs zum ersten Punkt. Die Prüfung verweigert jede
  tiefe Fahrt, die in der gesperrten Ecke endet.
- „In der Füllung nicht zurückziehen“ bekommt der alte Kern nie: Er ließe es überall weg.
- Die Start- und Endabläufe von A2L, H2-Reihe, P2S und X2D sind älter als die in den Orca-Profilen. Sie
  werden beim Umstieg erneuert, der alte Kern versteht die neuen Platzhalter nicht.
- **Seitenlüfter** läuft, wenn Drucker und Material ihn vorsehen.
