# Der Rechenkern

`crates/stralar-core` rechnet in Millimetern und kennt weder Drucker noch Oberfläche.
`stralar-engine` übersetzt die Einstellungen (`params.rs`) und verbindet alles.

**Stand:** Alle Drucke rechnet dieser Kern. Der alte (C++) ist ausgebaut. Gedruckt wurde damit noch
nichts. Ein Test (`stralar-engine/tests/settings.rs`) dreht an jeder sichtbaren Einstellung und verlangt,
dass sich der Druck ändert.

## Weg eines Drucks

| Schritt | Datei | Stand |
|---|---|---|
| Dreiecke in Schichten schneiden | `cut.rs`, `heights.rs` | fertig |
| Flächen verbinden, abziehen, versetzen | `region.rs` | fertig |
| Decke, Boden, voll, Füllung, Brücke | `surfaces.rs` | fertig |
| Wände mit fester Breite, Lücken | `walls.rs` | fertig |
| Füllmuster | `infill.rs`, `rows.rs`, `waves.rs` | fertig |
| Haut und Kern, mehrere Schichten auf einmal | `sparse.rs` | fertig |
| Glätten, raue Oberfläche, runde Löcher | `iron.rs`, `fuzzy.rs`, `round.rs` | fertig |
| Vase | `vase.rs` | fertig |
| Bahnen je Schicht | `plan.rs` | fertig für das oben |
| Wände mit wechselnder Breite (in den Profilen „Arachne“) | `adaptive.rs`, `thin.rs` | fertig |
| Stützen, Trennschicht | `support/` | fertig |
| Umrandung, Rand, Ohren, Windschutz, Floß | `adhesion.rs` | fertig |
| Naht, auch schräg | `seam.rs`, `order.rs` | fertig |
| Reihenfolge und Fahrwege | `order.rs`, `travel.rs` | fertig |
| Teil für Teil | `stralar-engine/src/turns.rs`, Prüfung in `stralar-gcode/src/clear.rs` | fertig für ein Material |
| Überhang jeder Wandstelle messen | `overhang.rs` | fertig |
| Tempo, Kühlung, Filament, Rückzug | `stralar-engine`: `pace.rs`, `cool.rs`, `head.rs` | fertig |
| Abläufe der Drucker, G-Code, Druckzeit | `stralar-gcode`: `template.rs`, `write.rs`, `arcs.rs`, `time.rs` | fertig |
| Folge der Materialien, Reinigungsturm | `tools.rs`, `tower.rs` | fertig für Drucker mit einer Düse |
| Materialwechsel | `stralar-engine/src/change.rs` | fertig für Drucker mit einer Düse |
| Alles zusammen | `stralar-engine/src/own.rs` | fertig |

Offen: mehrere Materialien auf H2C, H2D und X2D (zwei Düsen).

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
  Schichten, die der alte Kern darunter legte.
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
- **Verzweigung** (`tree.rs`): Unter der dichten Schicht stehen offene Röhren, 2 mm dick und höchstens 3,4 mm
  auseinander, gleichmäßig zwischen die Ränder gespannt. Ganz oben weiten sie sich etwas (`mouths`), berühren sich aber
  nicht. Je etwa vier laufen zügig zu einem Stamm zusammen, danach ruhiger. Wo Platz ist, entstehen so breite Bäume, neben
  dem Teil bleiben schlanke Stämme. Der größte Abstand zum Halt sank am Testteil von 2,2 auf 1,3 mm, an 90 % der Fläche
  sind es höchstens 0,6 mm. Verworfen: breite Kronen und feine Zweige mit Blättern. Beide trugen etwas dichter (0,8 und
  1,0 mm), wuchsen aber schon Schichten vorher zu einer Platte zusammen. Am Drucker geprüft: Die Unterseite wurde glatt.
- **Tempo bei Tausenden Zweigen**: Ein Dach von 180 × 180 mm braucht 14 s. Teuer war immer der Vergleich jedes Stücks mit
  jedem, deshalb kommen die Umrisskästen zuerst, und Wände werden Stück für Stück gerechnet.
- **Fester Stand** (`tree.rs`, `standing` in `mod.rs`): Endet ein Stamm auf dem Teil, sucht er dort eine Stelle für
  den ganzen Fuß. Keine Schicht steht weiter über, als ein Ast sich neigen darf. Vorher ragten Füße an Kanten in die Luft.
- **Der Weg zum Druckbett** (`room.rs`, `lower` in `tree.rs`): Stämme laufen am Teil vorbei bis auf die Platte, wenn die
  Neigung es hergibt. An der Figur mit 200 Astspitzen verloren vorher 23 Stämme diesen Weg und landeten auf dem Sockel, jetzt
  keiner. Drei Gründe: Gesperrte Bereiche schrumpften mit spitzen Ecken und gaben dort bis zum Doppelten frei, es gab keine
  Reserve für Rundungsfehler (`FLIGHT`), und verschmolzene Äste behielten nur einen Splitter Spielraum (`LEEWAY`).
- **Landen auf dem Teil** (`Room::firm`): Ein Stamm sucht schon über dem Boden eine Stelle für den ganzen Fuß und geht dort
  gerade hinunter. Vorher schnitt ihn die Schräge an, unten blieb ein dünner Rest.
- **Zipfel, die in der Luft anfangen** (`need.rs`, `carried` in `tree.rs`): Sie bekommen Halt, auch wenn eine Wand nah ist und
  auch wenn in der Nähe schon ein Ast endet, der sie nur streift. Von 127 an der Figur sind 88 gehalten, 31 liegen näher als
  eine Bahn an der Wand, 8 mit zusammen 0,9 mm² haben für keinen Ast Platz. Am Drucker noch nicht geprüft.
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

Ringe von Stützen machen es umgekehrt (`wandering` in `order.rs`): Der Anfang wandert in jeder Schicht um 0,382 des
Umfangs, und das Ende fährt mit halbem Material 1 mm über den Anfang. Vorher begann jeder Ring dort, wo die Düse
herkam, also immer an derselben Stelle. Nach dem Rückzug kommt das Material etwas verspätet, und im Druck hatten die Stämme
deshalb senkrechte Schlitze. Auf dem X1 Carbon sind die Stämme seitdem geschlossen.

## Reihenfolge und Fahrwege

- Umrandung, Rand, Stützen, dann ein Stück des Teils nach dem anderen, in einer kurzen Runde.
- Je Stück: jede Außenwand nach ihren Innenwänden, dann Verdecktes, zuletzt die Oberseite.
- Nachbarlinien sind am Rand verbunden, das Gitter ist oft ein einziger Zug.
- Sichtbare Flächen (`rows.rs`): Jede Linie kommt erst, wenn alle vor ihr liegen, die sie berührt.
  So glänzt die Fläche überall gleich.
- Jede Leerfahrt weiß, ob sie über Luft, eine Wand oder etwas Sichtbares führt. Nur dort muss das
  Filament immer zurück.

### Teil für Teil

- Teile, die sich fast berühren, gehen gemeinsam. Alle anderen brauchen so viel Abstand, wie der Kopf um die
  Düse reicht (X1 Carbon 68 mm). Nur eines darf höher sein, als die Führungsstangen über der Düse liegen
  (34 mm), und das kommt zuletzt. „Anordnen“ hält den Abstand von selbst ein.
- Die Maße stehen je Drucker in `drucker.json`, bei Widerspruch zwischen Orca und Bambu das vorsichtigere.
- Zum nächsten Teil steigt der Kopf erst 5 mm über das höchste fertige und senkt sich dort senkrecht.
- `clear.rs` prüft den fertigen G-Code ein zweites Mal, ohne den Plan zu kennen. Dort zählen auch
  Ränder und Stützen. Stößt etwas an, lässt sich der Druck weder speichern noch senden.
- **Anhalten**: Wie hoch der Drucker dabei steigt, bestimmt er selbst. Sicher ist das neben fertigen Teilen
  nicht, deshalb steht vor dem Start ein Hinweis. Die Teile gehen von vorn nach hinten, damit auf dem Weg zur
  Parkposition hinten nichts steht; nur das hohe Teil hält sich nicht daran.
- Am Drucker noch nicht geprüft.

## Besondere Einstellungen

- **Adaptive Schichthöhe** (`heights.rs`): An Schrägen dünner, nie dicker als eingestellt. Die Stufen
  stehen überall gleich weit vor. Der Druck endet genau auf der Höhe des Teils. Luft über Stützen und
  Dicke von Decke und Boden zählen in Millimetern, nicht in Schichten.
- **Glätten** (`iron.rs`): quer über die Rillen der fertigen Fläche, als Letztes in der Schicht.
- **Raue Oberfläche** (`fuzzy.rs`): zufällige Zacken, bei gleicher Eingabe immer dieselben. Die erste
  Schicht bleibt glatt, damit sie haftet.
- **Oben nur eine Wand**: nur dort, wo die Oberseite frei liegt. Unter einem Aufsatz stehen alle Wände.
- **Runde Löcher** (`round.rs`): Nur Kreise wachsen, Sechskantlöcher nicht.
- **Schichten zusammenfassen** (`sparse.rs`): höchstens so hoch wie die Düse breit ist.
- **Wechselgitter** (in Orca „Crosshatch“): Zacken wachsen von Schicht zu Schicht, bis die Linien in der
  anderen Richtung durchlaufen. So hängt nie eine Linie frei.
- **Vase** (`vase.rs`): Jede Runde steigt um eine Schicht und geht in die Form der nächsten über. Es
  gibt keine Naht. Der Boden bleibt, der alte Kern ließ ihn weg. Geht nur, wenn jede Schicht aus einem
  Stück ist.
- **Bögen** (`arcs.rs`): höchstens ein halber Kreis je Befehl, Abweichung wie eingestellt. I und J stehen
  immer da, auch als 0. Beim ersten echten Druck fehlte ein `I0`, und der X1 Carbon fuhr statt um ein Loch
  gerade hindurch. `check` lehnt solche Bögen jetzt ab.
- **Abzweigungen in schmalen Stellen** (`thin.rs`, `adaptive.rs`): Wo eine Rippe abzweigt, etwa im „r“, liegt dem
  Rand nichts gegenüber. Die Bahnen laufen dort mit der Dicke von davor und danach weiter, scharfe Ecken
  liegen auf der Winkelhalbierenden. Was dann noch frei ist, füllt eine kurze Raupe. Sie läuft längs
  durch den Schwerpunkt der Lücke. Raupen reichen bis an die Stirnseite. Zwei Schilder auf dem X1 Carbon zeigten:
  Lücken ab 0,15 mm schließen sich beim Drucken nicht zuverlässig.
- **Volle Flächen nur, wo sie nützen** (`surfaces.rs`): An Schrägen bekam jede Schicht einen 1,3 mm breiten vollen Streifen,
  und schmale Schalen unter den Wänden wurden voll. An der Figur waren das 16,1 g statt 7,4 g, die auch Bambu Studio braucht.
  Jetzt sind es 6,5 g. Figur ohne Stützen: 30,2 statt 38,0 g, 105 statt 133 min. An echten Absätzen bleibt der Streifen.
- **Dünne Zapfen behalten ihre Wand** (`is_round` in `walls.rs`): Ein Filter gegen übereinanderliegende Wege maß die mittlere
  Breite. Bei runden Stellen ist sie halb so groß wie der Durchmesser, und Zapfen um 1 mm fehlten in einzelnen Schichten ganz.
- **Keine Krümel**: An einer feinen Figur (1,3 Millionen Dreiecke) war fast die Hälfte aller vollen Bahnen
  kürzer als 0,8 mm. Raupen in Ritzen gibt es jetzt nur noch, wo man sie sieht oder die Ritze groß ist
  (`Walls::plugged`). Sicheln an Schrägen, schmaler als eine Bahn, gehen mit der Fläche daneben. Raupen, deren
  Enden sich treffen, werden eine (`strips.rs`). Ergebnis: 132 statt 162 min, 42.000 statt 71.000 Rückzüge bei
  gleicher Menge Material. Am Drucker noch nicht geprüft.
- **Aus den Bambu-Profilen übernommen**: „Oben nur eine Wand“ und „Bögen fahren“ sind jetzt an.
- **Entfernt**: „Linienabstand“ der Säulen (sagte dasselbe wie die Dichte und wurde nie gelesen) und
  „Dicke innerer Brücken“ (volle Schichten über Füllung werden immer gespannt).

## Voron mit Klipper

Der Voron-Nachbau (350 × 350, Höhe 290 mm, Düse 0,4 oder 0,8) steht in `tools/uebernehmen.py`. Grenzen und Ablauf kommen
aus seiner `printer.cfg`, die Druckprofile von Orca. Senden und Zustand: „Drucker mit Klipper“ weiter unten.

- **Start**: `PRINT_START` macht alles selbst, davor heizt nichts. Es zählt Filament fortlaufend (`M82`), sonst käme die
  zweite Linie doppelt so dick. Wo es vorn seine Linien zieht, ist die Platte gesperrt.
- **Nur bekannte Befehle** (`KLIPPER` in `check.rs`): Bögen und Meldungen von Bambu Lab fehlen. `M106 P3` hieße hier
  „Bauteillüfter“, deshalb bleiben die Abläufe der Filamente weg.
- **Beschleunigung** höchstens 6000 mm/s²: Klipper übernähme mit `M204` auch mehr, als eingestellt ist.
- **Ein Material**: Was mit Wechseln zu tun hat, fehlt in der Profi-Ansicht (`Printer::offers`).
- **Vorschaubild** (`cover.rs`): steht am Anfang der Datei, Mainsail zeigt es an.
- Am Drucker noch nicht geprüft. Platz um den Druckkopf (Teil für Teil) ist der Wert von Orca, nicht nachgemessen.

## Verbindung zum Drucker

`stralar-printer` spricht im eigenen Netz mit Druckern von Bambu Lab, mit Klipper siehe unten. Es liest
Zustand und Kamerabild, schickt Drucke und greift in laufende ein. Hinaus gehen nur die Bitte um den
Zustand, der Druckauftrag, Anhalten, Weiterdrucken und Abbrechen. Tests wachen darüber.

- Der Drucker weist sich mit einem Zertifikat aus. Der Anfang der Seriennummer darin nennt das Modell.
- Beim ersten Verbinden merkt sich das Programm den Schlüssel. Meldet sich unter der Adresse später ein
  anderer Drucker, bricht es ab, bevor der Zugangscode hinausgeht.
- `fit.rs` vergleicht Modell und Düse mit dem, wofür gerechnet wurde. Unbekannt gilt als unpassend. Die
  Düse ist die am Drucker eingestellte, messen kann er sie nicht.
- Zugangscode und Kennung liegen in `verbindung.json`, unter Linux und Mac nur für den Nutzer lesbar.

- Die Materialplätze sind die des Druckers (`stock.rs` im Studio), samt Außenspule. Er nennt ein Filament
  beim Kürzel, die Datenbank kennt dazu das Profil. Ein von Hand gewähltes Filament bleibt, bis im Fach
  etwas anderes steckt. Verschwindet ein Fach, bleibt sein Platz leer stehen: Bemalte Teile meinen die Nummer.
- Ein bekannter Drucker wird gleich beim Start verbunden.
- Das Kamerabild (`camera.rs`) kommt als H.264 über RTSP, verschlüsselt und nur nach derselben
  Ausweisprüfung. Es läuft, solange die Seite „Drucker“ zu sehen ist, und endet fünf Sekunden nach dem
  letzten Hinsehen. Die Kamera verlangt Lebenszeichen und nennt die Frist beim Verbinden, eine X1 nur
  zehn Sekunden. Am Drucker muss die Live-Ansicht im Netzwerk an sein. A1 und P1 schicken ihr Bild
  anders, das fehlt noch.
- `rusty_h264-decoder` entpackt es, reines Rust und ohne seine Beschleunigung, die am Speicherschutz
  vorbeigeht: gut 2 ms je Bild, Punkt für Punkt wie ffmpeg.

### Einen Druck senden

`sending.rs` packt, lädt hoch, prüft noch einmal und startet. Bisher nur für X1, X1 Carbon und X1E: Die
anderen suchen die Datei an anderer Stelle.

- **Vor dem Hochladen und noch einmal direkt vor dem Start** müssen stimmen: Modell, Düse, Drucker frei,
  Karte da, Entwicklermodus an, benötigte Fächer voll. Die Oberfläche vergleicht dazu das Material im Fach
  und lässt sich bestätigen, dass die Platte leer ist.
- **Abbrechen beim Heizen und Messen**: Der X1 Carbon beendet erst den laufenden Schritt. Das liegt wohl am
  Drucker, in Foren steht dasselbe. Die Oberfläche sagt es deshalb dazu.
- **Abstreifen bei X1 und P1**: Am Anfang zieht der Ablauf 2 statt 0,5 mm zurück, kühlt 3 s und fährt mehrmals
  am Abstreifer vorbei, erst dann vom Schacht weg. Auch beim Materialwechsel sind es zwei Fahrten mehr. Vorher
  fiel der Klumpen beim X1 Carbon neben den Schacht und klemmte zwischen Platte und Rückwand. Am Drucker noch
  nicht geprüft.
- Die Meldungen mit `M1002` in den Abläufen bleiben stehen. Ohne sie weiß der Drucker nicht, dass er noch
  misst, und nennt es schon Drucken.
- Der Startbefehl geht höchstens einmal hinaus. Reißt die Verbindung vorher ab, verfällt er. Bleibt die
  Antwort aus, sagt das Programm, dass es das Ergebnis nicht kennt.
- Paket (`parcel.rs`): 3MF mit G-Code, Prüfsumme, Vorschaubild und Angaben für das Display. Das Bild zeichnet
  die Grafikkarte, durchsichtig und ohne Platte.
- Karte (`ftp.rs`): FTP auf Anschluss 990, von Anfang an verschlüsselt. Die zweite Verbindung für die Datei
  muss die erste fortsetzen, sonst lehnt der Drucker ab. Danach wird die Größe verglichen, Halbes gelöscht.
  Der Name endet auf `_stralar`, damit keine fremde Datei überschrieben wird.
- Zuordnung: Platznummer in der Datei → Fach, −1 für unbenutzte. Die Außenspule druckt nur allein und mit
  ausgeschalteter Materialeinheit.
- Anhalten, weiterdrucken, abbrechen (`control.rs`): nur wenn es zum gemeldeten Zustand passt. Reißt die
  Verbindung vorher ab, verfällt der Befehl. Vor dem Abbrechen fragt die Oberfläche einmal nach.
- Ohne Entwicklermodus nimmt neuere Firmware Aufträge nur vom Hersteller an. Der Drucker meldet das (`fun`).

Erster echter Druck am 27.12.2026 auf einem X1 Carbon, ein Material aus der Materialeinheit: Vorschaubild auf
dem Display, 100 % erst mit dem Endablauf. Mehrere Materialien und die Außenspule sind nur nachgestellt geprüft.

### Drucker mit Klipper

`klipper.rs` fragt alle zwei Sekunden Moonraker, den Dienst hinter Mainsail. Die Seite „Drucker“ zeigt immer den
gewählten Drucker. Beide Verbindungen bestehen nebeneinander (`State::device` und `parked`) und liegen beide in
`verbindung.json`.

- **Erkennen**: Eine Seriennummer gibt es nicht. Verglichen werden die Wege der drei Achsen, die Düse und ob
  `PRINT_START` und `PRINT_END` da sind, alles aus der laufenden Konfiguration.
- **Senden**: hochladen mit Prüfsumme, dann Konfiguration und Zustand frisch vom Drucker holen und erst danach starten,
  höchstens einmal. Das Hochladen selbst startet nie.
- **Eingreifen**: anhalten, weiterdrucken, abbrechen. Moonraker antwortet erst, wenn der laufende Schritt fertig ist,
  deshalb wartet der Befehl nebenher und der Zustand läuft weiter.
- **Restzeit** ist aus Fortschritt und bisheriger Druckzeit gerechnet, Klipper nennt keine.
- **HTTP** (`http.rs`) unverschlüsselt, mehr bietet Moonraker im Heimnetz nicht. Verlangt er eine Anmeldung, bricht
  die Verbindung mit einem Hinweis ab, statt ein Passwort offen zu schicken.
- **Fehlt**: Kamera (am Voron ist keine eingerichtet), Vorheizen, Bewegen, Dateien und Makros. Dafür öffnet ein Knopf
  Mainsail im Browser.
- Zustand am echten Voron gelesen. Senden und Eingreifen nur an einem nachgestellten Drucker geprüft.

## 3MF-Dateien

`package/` in `mesh` liest Archiv, Modell und die Zusatzdateien von Bambu Studio, OrcaSlicer und
PrusaSlicer. Jedes Objekt wird ein Teil und behält seine Drehung, den Platz sucht das Programm neu.
Körper eines Objekts gehören zusammen, abzuziehende werden abgezogen, verschiedene Materialien bleiben
als Farbe. Nicht übernommen werden Druckeinstellungen, Hilfskörper und fremde Bemalung, die letzten
beiden mit Hinweis. Größe, Verschachtelung und Zahl der Kopien sind begrenzt.

## Teile kombinieren

`join.rs` in `mesh` verbindet zwei Körper, zieht einen ab oder behält nur das Gemeinsame. Text geht
denselben Weg (`stamp.rs`). `touch.rs` rechnet nach dem Verfahren von Julian Smith: Rechenfehler
verschieben höchstens einen Punkt, das Ergebnis bleibt immer dicht, auch bei genau aufeinander
liegenden Flächen. Beide Netze müssen geschlossen sein, überzählige Flächen im Inneren fallen weg.
Bemalung und Materialien kommen mit (`wear.rs`): Jedes neue Dreieck übernimmt, was vorher an seiner
Stelle lag. Das gilt auch beim Schneiden.

## Schneiden mit Verbindung

**Stifte** (`pins.rs` in `mesh`): In jeder Schnittfläche werden Stellen gesucht, an denen ein Loch in
beiden Hälften samt 1,5 mm Wand ganz im Teil liegt. Es gilt der dickste Stift (3 bis 8 mm), von dem zwei weit
auseinander Platz haben. Die Stifte sind ein eigenes Teil, denn mit Zapfen könnte keine Hälfte auf der
Schnittfläche liegen, und stehen aufrecht, damit sie rund sind. Löcher sind innen spitz, so gehen sie ohne
Stützen. Ein Loch ist ringsum 0,1 mm weiter als der Stift, wie in Bambu Studio. Probiert am X1 Carbon, im
Loch von 6,3 mm: 6,0 mm wackelt, 6,28 mm geht gerade so hinein, 6,38 mm nur mit Druck. Die jetzigen
0,2 mm im Durchmesser liegen dazwischen und sind selbst noch nicht gedruckt.

**Schwalbenschwanz** (`tail.rs`): Flanken mit 60° und viermal so breit wie hoch, wie in PrusaSlicer, Bambu
Studio und OrcaSlicer. Bei einem stehenden Schnitt läuft die Leiste von unten nach oben, dann druckt sie sich
ohne Überhang. Die Nut ist ringsum 0,15 mm weiter, ein üblicher Richtwert für PLA, das gleiten soll.
Bambu Studio nimmt 0,1 mm in der Höhe und 0,05 mm je Flanke. Am Drucker noch nicht geprüft.

Die obere Hälfte kommt mit der Schnittfläche nach oben, wenn sie auch auf ihrer anderen Seite steht.

## Kaputte Netze

`mend.rs` in `mesh` läuft bei jeder geöffneten Datei. Ein heiles Netz bleibt, wie es ist. Sonst rücken Ecken an
freien Rändern bis 0,05 mm zusammen, verdrehte Dreiecke folgen ihren Nachbarn, Löcher werden glatt
verschlossen, und Körper mit der Innenseite nach außen werden gedreht. Hohlräume bleiben hohl. Was bei einem
großen Loch fehlte, weiß niemand, deshalb bittet das Programm dann, in die Vorschau zu sehen.

Gemessen an einer Figur mit 1,3 Millionen Dreiecken: Fehlt jedes tausendste, waren vorher 47 von 400 Schichten
falsch und 14 % des Volumens weg, jetzt nichts. Das Prüfen eines heilen Netzes dauert 0,35 s, eine Reparatur
1 bis 4 s. Schneiden geht an stark beschädigten Netzen auch danach nicht überall.

## Reinigungsturm, Wechsel und Gewichte

**Platz des Turms** (`tower.rs` in `core` und `studio`): Von selbst steht er so nah an den Teilen wie möglich.
Nach der ersten Berechnung ist er beim Vorbereiten zu sehen und lässt sich ziehen. Ist sein Wunschplatz
belegt, gesperrt oder neben der Platte, nimmt die Rechnung den nächsten freien, und das Programm sagt es.

**Gewichte** (`share.rs` in `engine`): Gezählt wird, was im fertigen G-Code steht. Alles zwischen `M620` und
`M621` ist gespült, der Rest geht nach der Art der Bahn. Die Dauer der Wechsel kommt aus denselben Fahrten.

## Einstellungen, die gerade nichts bewirken

`idle.rs` in `data` sagt, woran eine Einstellung hängt. Im Reiter fehlt sie so lange, in der Suche und wenn
sie selbst geändert ist, steht dabei, worauf sie wartet. Der Test `a_waiting_setting_changes_nothing` ändert
jede davon und vergleicht den G-Code: Es darf sich keine Zeile unterscheiden.

## Eigene Filamente und Druckprofile

Ein eigenes Filament (`own.rs` in `data`) ist eine Vorlage aus der Datenbank mit Abweichungen. Sie gelten
je Drucker samt Düse und beim Bett je Platte, denn an einer anderen Düse wären sie falsch. Alles andere,
auch der Druckablauf, kommt weiter aus der Vorlage. Ein eigenes Druckprofil (`shelf.rs` in `studio`) ist
ein mitgeliefertes mit geänderten Werten und gilt auch auf Druckern, die eines gleichen Namens haben.
Beides steht in `eigene.json` und wird bei jeder Änderung sofort gesichert.

## Fortschritt

`watch.rs` begleitet jede Rechnung: Sie lässt sich abbrechen und meldet ihren Anteil. Die Grenzen der
Abschnitte (`plan.rs`, `order.rs`, `own.rs` in `engine`) sind an echten Teilen gemessen.

## Bemalung

`marks.rs` verteilt bemalte Dreiecke auf die Schichten.

- **Stützen**: Eine bemalte Unterseite gehört zu der Schicht, die dort über die vorige hinaussteht. „Stützen“
  gilt ohne Rücksicht auf Winkel und Brücken, auch wenn Stützen sonst ausgeschaltet sind. „Keine“ nimmt
  nur den Halt an dieser Stelle weg, Äste dürfen darunter durch.
- **Naht**: Sie liegt in der bemalten Stelle, in einer Ecke darin oder in ihrer Mitte. Das geht vor der
  gewählten Nahtposition. Bei „Ausgerichtet“ richtet sich der Rest der Wand danach. Ist eine ganze Wand
  verboten, zählt das Verbot dort nicht: Irgendwo muss sie anfangen.

## Früherer Vergleich mit dem alten Kern

Bis Commit 890112e maß ein Test Umriss, Wände, Füllung, Stützen und Fahrwege beider Kerne in jeder Schicht.

## Mehrere Materialien

- **Der alte Kern schrieb für einen Wechsel nur `T1`**: ohne Schneiden, ohne Spülen, ohne sicheren Abstand
  zum Teil. Die Prüfung verweigert solche Dateien jetzt.
- **Ablauf** (`change.rs`): der des Druckers aus den Orca-Profilen, ohne Melodien und Statuszeilen. Die
  Nummer eines Materials in der Datei ist sein Platz.
- **Folge** (`tools.rs`): Eine Schicht fängt mit dem Material an, mit dem die vorige aufhört. Aus dem anderen
  Material sind nur die zwei Lagen der Trennschicht direkt am Teil: Eine dritte kostet zwei Wechsel
  mehr und berührt das Teil nicht.
- **Spülmenge**: Das neue Material verdünnt das alte in der Düse, der Rest nimmt also mit jeder Füllung um
  denselben Anteil ab. Gespült wird, bis er unter 1 % liegt. Der Wechsel von Schwarz zu Weiß
  braucht rund 600 mm³, der von Weiß zu Schwarz rund 300. Die Formel ist noch nicht am Drucker geprüft.
- **Farben auf dem Teil** (`tint.rs`, `share.rs`): Gefärbt wird nur, was man sieht. Wände werden an der
  Grenze der Farben geteilt, innen von Schicht zu Schicht versetzt, damit die Stücke ineinandergreifen.
  Ober- und Unterseiten reichen 1 mm tief. Das Innere druckt das Material mit dem längsten Rand in dieser
  Schicht, es ist ohnehin eingelegt. Eine sichtbare Oberseite geht an der Kante vor der Seitenfläche.
  Stücke unter anderthalb Bahnbreiten bekommen keine eigene Farbe. Eine Brücke bleibt aus einem Material,
  sonst fände sie in der Mitte keinen Halt. Stützen ohne eigenes Material nehmen, was die Schicht hat.
- **Turm** (`tower.rs`): Seine Wände sind immer aus dem Material des Teils. PLA und PETG haften nicht
  aneinander, bei gemischten Wänden könnte er auseinanderfallen. Ohne Wechsel in der Schicht ist er fast
  leer, über dem letzten Wechsel hört er auf. Er steht auf dem nächsten freien Platz neben dem Teil.
- **Streifen im Turm** (`strips` in `tower.rs`): Materialien, die nicht aneinander haften, haben je einen eigenen Streifen.
  Vorher lag das PETG zu 59 % über Luft, sonst auf PLA, und die nächste Lage PLA ganz auf dem PETG: Es bog sich hoch.
  Jetzt liegen vier volle Lagen darunter, und wo sich beide berühren, geht es mit höchstens 20 mm/s. Zahlen und
  Methode wie bei Bambu Studio. Im Trennschichttest mit vier Wechseln kostet das 3 min und 1 g. Am Drucker noch nicht geprüft.
- **Am X1 Carbon gedruckt** (27.12.2026): Dach und Kugel aus PLA auf zwei Lagen PETG ohne Luft, Bäume darunter. Die
  Unterseiten wurden glatt, PETG blieb nur in winzigen Resten. Bambu nimmt ebenfalls zwei Lagen, dort ist es die ganze
  Trennschicht. Hier liegt darunter noch eine dichte Lage aus dem Material der Stütze.
- **3 + 2** (`settings.rs`): Mit eigenem Material für die Trennschicht steigt der Grundwert von „Schichten oben“ um zwei,
  also drei Lagen aus dem Material der Stütze und zwei darüber aus dem anderen. Beim ersten Druck lag das PETG auf nur
  einer, und das Dach wurde wellig. Ein Wechsel kommt dadurch nicht dazu. Am Drucker geprüft: Mit fünf Lagen ist es glatt.
- **Aufsetzen nach dem Wechsel**: innen auf dem Turm, dann fast ohne Material zur Ecke. Beim ersten echten Druck mit
  PETG hingen Kringel über den Rand. Beim nächsten blieben sie auf dem Turm und störten nicht.
- **Rückzug vor dem Wechsel** (`pull` in `head.rs`): so weit, wie es der Ablauf des Druckers erwartet, beim X1 Carbon 2 mm.
  Vorher waren es nur die 0,4 mm von PETG, und vom Ende der Trennschicht hing ein Faden. Dabei und beim Verlassen des
  Turms streift die Düse 5 mm ab. Am Drucker noch nicht geprüft.
- **Trennschicht ohne Luft**, wenn sich die Materialien nicht verbinden (PLA und PETG, Stützmaterial,
  PVA, BVOH). Die Unterseite des Teils liegt dann auf und wird glatt.
- **Entfernte Einstellungen**: „Turm ohne leere Schichten“ (der Kopf stieße beim Hinunterfahren ans Teil),
  „Trennschicht im Turm“, „Im Turm abkühlen“, „Tempo beim Anheben“ (ohne Wirkung) und die deckenden
  Schichten (die Tiefe der Farbe ist fest).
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
- **Anfangs- und Endabläufe** kommen aus den Orca-Profilen, ohne Melodien, Statuszeilen und Bemerkungen.
  Bei Druckern mit zwei Düsen (H2C, H2D, X2D) nehmen wir die erste. Das ist nicht am Gerät geprüft.
- **Seitenlüfter** läuft, wenn Drucker und Material ihn vorsehen.
