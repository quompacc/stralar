#!/usr/bin/env python3
"""Übernimmt Einstellungen, Drucker, Druckprofile und Filamente in data/.

Aufruf: python3 -I tools/uebernehmen.py <alter Stralar-Ordner> <Orca resources/profiles> <Bambu Studio profiles>

Quellen: das alte Stralar Studio (AGPL-3.0) und OrcaSlicer (AGPL-3.0),
dazu die Kürzel der Filamente aus Bambu Studio (AGPL-3.0).
"""
import collections, glob, json, os, re, sys

ALT, ORCA, BAMBU = sys.argv[1:4]
ZIEL = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data")
SRC = os.path.join(ALT, "apps/gui/src")
lies = lambda p: open(os.path.join(SRC, p), encoding="utf-8").read()


def schreibe(name, wert):
    pfad = os.path.join(ZIEL, name)
    with open(pfad, "w", encoding="utf-8") as f:
        if isinstance(wert, dict) and all(isinstance(v, list) for v in wert.values()):
            f.write("{\n")
            f.write(",\n".join(
                json.dumps(k) + ": [\n" + ",\n".join(json.dumps(x, ensure_ascii=False, separators=(",", ":")) for x in v) + "\n]"
                for k, v in wert.items()))
            f.write("\n}\n")
        else:
            json.dump(wert, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{name}: {os.path.getsize(pfad) // 1024} kB")


# ---------------------------------------------------------------- Einstellungen
i18n = dict(re.findall(r"'([\w.-]+)':\s*\{\s*de:\s*'((?:[^'\\]|\\.)*)'", lies("i18n.ts")))
html = lies("shell/templates/right-sidebar.ts")
gruppen_ts = lies("sidebars/process-sidebar-sections.ts")
defaults = lies("app/defaults.ts")


def defs(name):
    block = re.search(r"export const " + name + r"\b.*?= \{\n(.*?)\n\};", defaults, re.S).group(1)
    out = {}
    for k, v in re.findall(r"^\s+(\w+): (.+?),$", block, re.M):
        if v.startswith("["):
            continue
        out[k] = json.loads(v.replace("'", '"'))
    return out


STANDARD = {"process": defs("defaultProcessSettings"), "support": defs("defaultSupportSettings")}
# Mit 0 täte „In der Höhe langsamer“ nichts
STANDARD["process"].update(slowdownStartSpeed=200, slowdownEndSpeed=100, slowdownStartHeight=50)
JOBNAME = {"treeBranchAngle": "treeSupportBranchAngle", "treeBranchDiameter": "treeSupportBranchDiameter",
           "treeWallCount": "treeSupportWallCount"}
# Im alten Programm ohne Wirkung. Werden nicht gezeigt.
OHNE_WIRKUNG = {"interfaceShells", "overrideFilamentScarfSeamSetting", "seamSlopeGap", "standbyTemperatureDelta",
                # Volle Schichten über Füllung werden immer gespannt
                "internalBridgeSupportThickness",
                # Sagt dasselbe wie die Dichte der Stützen und wurde nie gelesen
                "basePatternSpacing",
                # Die Höhenachse schafft nur 20 mm/s, die Wände des Turms sind immer aus einem Material, und
                # gewartet wird schon beim Wechsel
                "primeTowerLiftSpeed", "enableTowerInterfaceFeatures", "enableTowerInterfaceCooldownDuringTower",
                # Gilt für bemalte Teile, die gibt es noch nicht
                "bottomColorPenetrationLayers", "topColorPenetrationLayers",
                # Der Turm bliebe niedriger als das Teil, der Kopf stieße beim Hinunterfahren dagegen
                "wipeTowerNoSparseLayers"}

felder, bloecke = {}, {}
stapel = []
marken = re.compile(r"<(/?)(label|div|select|input|option|span)\b([^>]*)>([^<]*)")
block = None
label = None
tiefe = []
for m in marken.finditer(html):
    zu, tag, attr, text = m.groups()
    a = dict(re.findall(r'([\w-]+)="([^"]*)"', attr))
    if zu:
        for i in range(len(tiefe) - 1, -1, -1):
            if tiefe[i][0] == tag:
                if tiefe[i][1]:
                    block = None
                del tiefe[i:]
                break
        continue
    if tag not in ("input",):
        neu = tag in ("div", "label") and block is None and re.search(r"setting-(pair|triplet|row|toggle|select)", a.get("class", "")) is not None
        if neu:
            block = []
        tiefe.append((tag, neu))
    if tag == "label":
        label = None
    if tag in ("span", "option") and "data-i18n" in a:
        t = i18n.get(a["data-i18n"], text.strip())
        if tag == "span":
            label = label or t
        elif felder and "optionen" in letzter:
            letzter["optionen"].append([a["value"], t])
    elif tag == "option" and felder and "optionen" in letzter:
        letzter["optionen"].append([a.get("value", ""), text.strip()])
    if tag in ("input", "select") and ("data-process" in a or "data-support" in a or a.get("data-filament-role", "model") != "model"):
        rolle = a.get("data-filament-role")
        ort = "support" if "data-support" in a else "process"
        key = a.get("data-support") or a.get("data-process") or rolle + "Filament"
        letzter = {"id": a["id"], "ort": ort, "key": JOBNAME.get(key, key), "name": label or key}
        if rolle:
            letzter["art"] = "filament"
            letzter["standard"] = 0
        elif tag == "select":
            letzter["art"] = "auswahl"
            letzter["optionen"] = []
        elif a.get("type") == "checkbox":
            letzter["art"] = "schalter"
        else:
            letzter["art"] = "zahl"
            for q, z in (("min", "min"), ("max", "max"), ("step", "schritt")):
                if q in a:
                    letzter[z] = float(a[q])
        if not rolle:
            letzter["standard"] = STANDARD[ort][key]
        felder[letzter["id"]] = letzter
        if block is None:
            block = []
        block.append(letzter["id"])
        for i in block:
            bloecke[i] = block

# Reihenfolge der Gruppen aus dem alten Programm
teile = re.split(r"addSubtitle\((\w+(?:\.\w+)?), '([\w.]+)', '([^']*)'\);", gruppen_ts)
reihen = []
gesetzt = set()


def nimm(ids, gruppe):
    for i in ids:
        for j in bloecke.get(i, []):
            if j not in gesetzt:
                gesetzt.add(j)
                gruppe.append(felder[j])


for n in range(1, len(teile), 4):
    ziel, schluessel, ersatz, rumpf = teile[n:n + 4]
    if schluessel == "labelKey":
        continue
    g = []
    ids = re.findall(r"'(\w+(?:Input|Select|Button))'", rumpf)
    ids = [i for i in ids if not i.endswith("QuickInput")]
    nimm(ids, g)
    reihen.append([schluessel, i18n.get(schluessel, ersatz), g])

# Alles aus dem Tempo-Teil, nach dessen eigenen Überschriften
tempo = html[html.index('id="speedControls"'):]
tempo = tempo[:tempo.index("</section>")]
tempo_gruppen = []
for s in re.split(r'(?=<div class="setting-subtitle")', tempo):
    k = re.search(r'setting-subtitle" data-i18n="([\w.]+)"', s)
    g = []
    nimm(re.findall(r'id="(\w+)"', s), g)
    if g:
        tempo_gruppen.append([k.group(1) if k else "speed", i18n.get(k.group(1), "") if k else "", g])

REITER = [
    ("Qualität", ["processGroup.layerHeight", "processGroup.seam", "processGroup.ironing", "processGroup.fuzzySkin",
                  "processGroup.dimensional", "processGroup.lineWidths"]),
    ("Stärke", ["processGroup.shells", "processGroup.topBottomLayers", "processGroup.infill"]),
    ("Stützen", ["supportGroup.general", "supportGroup.tree", "supportGroup.interface", "supportGroup.filament",
                 "supportGroup.pattern", "supportGroup.raft"]),
    ("Haftung", ["processGroup.bedAdhesion"]),
    ("Tempo", ["TEMPO", "processGroup.overhangs"]),
    ("Mehrfarbig", ["processGroup.primeTower"]),
    ("Sonstiges", ["processGroup.specialModes", "processGroup.gcodeOutput"]),
]
nach = {k: (n, g) for k, n, g in reihen}
rest = [felder[i] for i in felder if i not in gesetzt and felder[i]["key"] not in OHNE_WIRKUNG]
EINHEIT = re.compile(r"\s*\((mm/s²|mm/s|mm²|mm|°C|°|%|s)(?:,[^)]*)?\)")


# Klare Namen, wo das alte Programm unklar oder englisch war
NAMEN = {
    "firstLayerHeight": "Erste Schicht", "seamPlacementAwayFromOverhangs": "Weg von Überhängen",
    "seamSlopeType": "Schräge Naht", "seamSlopeStartHeight": "Starthöhe der Schräge",
    "seamSlopeMinLength": "Länge der Schräge", "scarfAngleThreshold": "Nur bei Winkeln über",
    "ironingType": "Glätten", "ironingFlow": "Fluss", "ironingInset": "Abstand zum Rand", "ironingSpacing": "Bahnabstand",
    "ironingSpeed": "Tempo", "fuzzySkin": "Raue Oberfläche", "fuzzySkinThickness": "Tiefe",
    "fuzzySkinPointDistance": "Punktabstand", "elefantFootCompensation": "Elefantenfuß ausgleichen", "bridgeFlow": "Fluss bei Brücken",
    "xyContourCompensation": "Außenmaß ausgleichen", "xyHoleCompensation": "Löcher ausgleichen",
    "enableCircleCompensation": "Runde Löcher ausgleichen", "circleCompensationManualOffset": "Zugabe für runde Löcher",
    "maxBridgeLength": "Längste Brücke", "resolution": "Auflösung", "internalSolidInfillLineWidth": "Volle Flächen",
    "initialLayerLineWidth": "Erste Schicht", "topSurfaceLineWidth": "Oberseite", "skeletonInfillLineWidth": "Füllung innen (Kern)",
    "skinInfillLineWidth": "Füllung außen (Haut)", "wallGenerator": "Wandbreite", "onlyOneWallTop": "Oben nur eine Wand",
    "wallInfillOrder": "Reihenfolge", "topSolidLayers": "Schichten oben", "bottomSolidLayers": "Schichten unten",
    "bottomShellThickness": "Mindestdicke unten", "topShellThickness": "Mindestdicke oben", "topSurfacePattern": "Muster oben",
    "bottomSurfacePattern": "Muster unten", "infillDensity": "Dichte", "sparseInfillPattern": "Muster", "infillAngle": "Winkel",
    "solidInfillAngle": "Winkel voller Flächen", "infillWallOverlap": "Überlappung mit der Wand",
    "alternateInfillAngles": "Winkel abwechseln", "alternateInfillAngleStep": "Winkel je Wechsel",
    "infillCombination": "Schichten zusammenfassen", "infillRotateStep": "Drehung je Schicht", "infillShiftStep": "Versatz je Schicht",
    "symmetricInfillYAxis": "Spiegeln", "minimumSparseInfillArea": "Kleine Flächen voll bis", 
    "infillLockDepth": "Verzahnung Kern und Haut", "lockedSkeletonInfillPattern": "Muster Kern", "lockedSkinInfillPattern": "Muster Haut",
    "skeletonInfillDensity": "Dichte Kern", "skinInfillDensity": "Dichte Haut", "skinInfillDepth": "Tiefe Haut",
    "enabled": "Stützen", "type": "Art", "thresholdAngle": "Überhang ab", "supportOnBuildPlateOnly": "Nur vom Druckbett",
    "expansion": "Erweitern", "bridgeNoSupport": "Nicht unter Brücken", "treeSupportBranchAngle": "Größte Neigung", "treeSupportBranchDiameter": "Astdicke",
    "treeSupportWallCount": "Wände", "interfaceTopLayers": "Schichten oben", "interfaceBottomLayers": "Schichten unten",
    "interfaceSpacing": "Linienabstand", "interfaceSpeed": "Tempo", "supportFilament": "Stützen aus", "supportInterfaceFilament": "Trennschicht aus",
    "supportInterfaceContactOnly": "Nur die Kontaktschicht", "basePatternSpacing": "Linienabstand", "raftLayers": "Schichten",
    "skirtLoops": "Umrandung, Linien", "skirtHeight": "Umrandung, Schichten", "skirtDistance": "Umrandung, Abstand", "draftShield": "Windschutz",
    "brimWidth": "Rand, Breite", "brimType": "Rand, Art", "brimObjectGap": "Rand, Abstand", "brimEarsMaxAngle": "Ohren bis Winkel",
    "brimEarsDetectionLength": "Ohren, kürzeste Kante", "outerWallSpeed": "Außenwand", "innerWallSpeed": "Innenwand",
    "verticalShellSpeed": "Wand an vollen Flächen", "enableOverhangSpeed": "Überhänge langsamer", "overhang14Speed": "Überhang bis 25 %",
    "overhang24Speed": "Überhang bis 50 %", "overhang34Speed": "Überhang bis 75 %", "overhang44Speed": "Überhang bis 100 %",
    "overhangTotallySpeed": "Frei in der Luft", "sparseInfillSpeed": "Füllung", "solidInfillSpeed": "Volle Flächen",
    "initialLayerInfillSpeed": "Erste Schicht", "travelSpeed": "Leerfahrt", "travelSpeedZ": "Leerfahrt hoch und runter",
    "gapInfillSpeed": "Lücken", "smallPerimeterSpeed": "Kleine Umrisse", "smallPerimeterThreshold": "Klein bis Radius",
    "travelAcceleration": "Leerfahrt", "initialLayerTravelAcceleration": "Leerfahrt erste Schicht", "topSurfaceSpeed": "Oberseite",
    "topSurfaceAcceleration": "Oberseite", "layerTimeSmoothing": "Schichtzeit angleichen", "layerTimeSmoothingThreshold": "Kürzeste Schichtzeit",
    "enableHeightSlowdown": "In der Höhe langsamer", "slowdownStartHeight": "Ab Höhe", "slowdownEndHeight": "Bis Höhe",
    "slowdownStartSpeed": "Tempo am Anfang", "slowdownEndSpeed": "Tempo am Ende", "reduceCrossingWall": "Nicht über Wände fahren",
    "maxTravelDetourDistance": "Längster Umweg", "detectOverhangWall": "Überhänge erkennen", "enablePrimeTower": "Reinigungsturm",
    "primeTowerWidth": "Breite", "primeTowerBrimWidth": "Rand", "primeTowerMaxSpeed": "Höchsttempo", "primeTowerLiftHeight": "Anheben",
    "primeTowerLiftSpeed": "Tempo beim Anheben", "primeTowerEnableFramework": "Gerüst", "primeTowerFlatIroning": "Glätten",
    "enableTowerInterfaceFeatures": "Trennschicht im Turm", "enableTowerInterfaceCooldownDuringTower": "Im Turm abkühlen",
    "bottomColorPenetrationLayers": "Deckende Schichten unten", "topColorPenetrationLayers": "Deckende Schichten oben",
    "flushMultiplier": "Spülmenge", "spiralMode": "Vase", "printSequence": "Reihenfolge", "toolBatching": "Wechsel sparen", "enableArcFitting": "Bögen fahren",
    "arcFittingTolerance": "Abweichung bei Bögen", "reduceInfillRetraction": "In der Füllung nicht zurückziehen",
    "wipeTowerNoSparseLayers": "Turm ohne leere Schichten",
}
GRUPPEN = {
    "processGroup.ironing": "Glätten", "processGroup.fuzzySkin": "Raue Oberfläche", "processGroup.dimensional": "Maße",
    "processGroup.lineWidths": "Linienbreiten, 0 = automatisch", "processGroup.shells": "Wände", "processGroup.topBottomLayers": "Oben und unten",
    "supportGroup.general": "Allgemein", "supportGroup.tree": "Baum", "supportGroup.interface": "Trennschicht",
    "supportGroup.filament": "Material", "supportGroup.pattern": "Gitter", "supportGroup.raft": "Floß",
    "processGroup.primeTower": "Reinigungsturm", "processGroup.specialModes": "Ablauf", "processGroup.gcodeOutput": "Fahrwege",
}
WEGE = ["layerTimeSmoothing", "layerTimeSmoothingThreshold", "enableHeightSlowdown", "slowdownStartHeight", "slowdownEndHeight",
        "slowdownStartSpeed", "slowdownEndSpeed", "reduceCrossingWall", "maxTravelDetourDistance"]


# Auswahl mit klaren Namen. Was hier fehlt, war nur ein zweiter Name für etwas anderes
AUSWAHL = {
    "ironingType": {"no_ironing": "Aus", "top_surfaces": "Alle Oberseiten", "topmost_surface": "Nur ganz oben",
                    "all_solid_layer": "Jede volle Schicht"},
    "wallGenerator": {"arachne": "Angepasst", "classic": "Feste Breite"},
    "topSurfacePattern": {"monotonicline": "Einzelne Linien", "monotonic": "Verbundene Linien", "concentric": "Ringe",
                          "rectilinear": "Kürzester Weg"},
    "sparseInfillPattern": {"line": "Linien", "grid": "Gitter", "triangle": "Dreieck", "honeycomb": "Wabe", "gyroid": "Gyroid",
                            "crosshatch": "Wechselgitter", "locked-zag": "Haut und Kern"},
    "lockedSkinInfillPattern": {"line": "Linien", "grid": "Gitter", "triangle": "Dreieck", "honeycomb": "Wabe", "gyroid": "Gyroid",
                                "crosshatch": "Wechselgitter"},
    "printSequence": {"by layer": "Schicht für Schicht", "by object": "Teil für Teil"},
    "draftShield": {"disabled": "Aus", "limited": "Wie Umrandung", "enabled": "Volle Höhe"},
}
AUSWAHL["bottomSurfacePattern"] = AUSWAHL["topSurfacePattern"]
AUSWAHL["lockedSkeletonInfillPattern"] = AUSWAHL["lockedSkinInfillPattern"]
GLEICH = {"zigzag": "line", "crosszag": "grid"}


def sauber(f, gruppe):
    e = EINHEIT.search(f["name"]) or EINHEIT.search(gruppe)
    f = {k: v for k, v in f.items() if k != "id"}
    f["name"] = EINHEIT.sub("", f["name"])
    if e and f["art"] == "zahl":
        f["einheit"] = e.group(1)
    if f["key"] in ("infillDensity", "density", "skeletonInfillDensity", "skinInfillDensity", "infillWallOverlap", "ironingFlow"):
        f["einheit"] = "%"
        f["faktor"] = 100
    if f["key"] in ("layerHeight", "firstLayerHeight", "lineWidth") or "LineWidth" in f["key"]:
        f["einheit"] = "mm"
    f["name"] = NAMEN.get(f["key"], f["name"])
    if f["key"] in AUSWAHL:
        f["optionen"] = [list(o) for o in AUSWAHL[f["key"]].items()]
        f["standard"] = GLEICH.get(f["standard"], f["standard"])
        assert f["standard"] in AUSWAHL[f["key"]], f
    if f["art"] == "zahl":
        f["ganz"] = isinstance(f["standard"], int) and f.get("schritt", 1) >= 1 and "einheit" not in f
    return f


reiter = []
for name, keys in REITER:
    gs = []
    for k in keys:
        for titel, g in (([(n, g) for _, n, g in tempo_gruppen]) if k == "TEMPO" else [nach[k]]):
            fs = [sauber(f, titel) for f in g if f["key"] not in OHNE_WIRKUNG]
            if fs:
                gs.append({"name": GRUPPEN.get(k, EINHEIT.sub("", titel)), "felder": fs})
    if name == "Stützen":
        next(g for g in gs if g["name"] == "Material")["felder"] += [sauber(f, "") for f in rest]
        # Im alten Programm fest auf 40 mm/s, ohne es zu zeigen
        next(g for g in gs if g["name"] == "Allgemein")["felder"].append(
            {"ort": "support", "key": "speed", "name": "Tempo", "art": "zahl", "min": 5.0, "max": 500.0,
             "schritt": 5.0, "standard": 150, "einheit": "mm/s", "ganz": False})
    if name == "Tempo":
        weg = [f for g in gs for f in g["felder"] if f["key"] in WEGE]
        extra = {f["key"]: f for g in gs for f in g["felder"] if f["key"] in ("detectOverhangWall", "topSurfaceSpeed")}
        for g in gs:
            g["felder"] = [f for f in g["felder"] if f["key"] not in WEGE and f["key"] not in extra]
        gs = [g for g in gs if g["felder"]]
        gs[0]["felder"].insert(3, extra["detectOverhangWall"])
        gs[1]["felder"].insert(2, extra["topSurfaceSpeed"])
        gs.append({"name": "Schichtzeit und Wege", "felder": weg})
    reiter.append({"name": name, "gruppen": gs})
schreibe("einstellungen.json", reiter)
alle = [f for r in reiter for g in r["gruppen"] for f in g["felder"]]
print("Einstellungen:", len(alle), "| ohne Gruppe:", [f["key"] for f in rest])
doppelt = [k for k, n in collections.Counter((f["ort"], f["key"]) for f in alle).items() if n > 1]
assert not doppelt, doppelt
fehlt = set(re.findall(r'data-(?:process|support)="(\w+)"', html)) - {f["key"] for f in alle} - OHNE_WIRKUNG - set(JOBNAME)
assert not fehlt, fehlt

# ------------------------------------------------------- Drucker und Druckprofile
def orca(ordner, quelle=ORCA, hersteller="BBL"):
    """Alle Profile einer Sorte, Vorfahren eingerechnet."""
    roh = {}
    for p in glob.glob(os.path.join(quelle, hersteller, ordner, "**/*.json"), recursive=True):
        j = json.load(open(p, encoding="utf-8"))
        if "name" in j:
            roh[j["name"]] = j

    def ganz(name):
        j = roh[name]
        out = ganz(j["inherits"]) if j.get("inherits") in roh else {}
        for teil in j.get("include", []):  # Abläufe liegen in eigenen Dateien
            out = {**out, **{k: v for k, v in ganz(teil).items() if k not in ("name", "inherits")}}
        return {**out, **j}
    return ganz


def ablauf_text(text):
    """Nur, was der Drucker braucht, ohne Melodien und Bemerkungen. Die Meldungen mit M1002 bleiben:
    Aus ihnen weiß der Drucker, in welcher Phase er ist, und zeigt es an."""
    out = []
    for zeile in text.splitlines():
        z = zeile.strip()
        weg = (not z or z.startswith("M1006") or re.match(r";(?!V)", z))
        if not weg:
            out.append(z if z.startswith(";") else z.split(";")[0].rstrip())
    return "\n".join(out)


# Bei X1 und P1 bleibt der gespülte Klumpen oft an der Düse und fällt neben den Schacht. Am Anfang
# zieht der Ablauf nur 0,5 mm zurück und streift kaum ab, beim Materialwechsel dagegen 2 mm, mit
# Pause zum Abkühlen und mehreren Fahrten. Das gilt jetzt auch am Anfang. Alle Stellen liegen auf
# Wegen, die Bambus Abläufe ohnehin fahren. Danach kommt das Filament wieder so weit vor wie sonst.
STREIFEN = "G1 X100 F5000\nG1 X70 F10000\n"
SCHNELL = "G1 X100 F5000\nG1 X70 F15000\n"
SCHUETTELN = "G1 X76 F15000\nG1 X65 F15000\n"
START = [
    ("G1 E-0.5 F300\nG1 X70 F9000\n" + 2 * SCHUETTELN,
     "G1 E-2 F1800\nM400 S3\nG1 X70 F9000\n" + 2 * SCHUETTELN + 3 * STREIFEN + 2 * SCHUETTELN),
    ("G1 X60 Y265\nG92 E0\nG1 E-0.5 F300\n" + 4 * SCHNELL,
     "G1 X60 Y265\nG1 E1.5 F300\nG92 E0\nG1 E-0.5 F300\n" + 6 * SCHNELL),
]
WECHSEL = [("G1 Y265 F5000\nG1 X70 F10000\n" + 2 * STREIFEN, "G1 Y265 F5000\nG1 X70 F10000\n" + 4 * STREIFEN)]


def gruendlicher(text, stellen):
    for alt, neu in stellen:
        assert text.count(alt) == 1, alt
        text = text.replace(alt, neu)
    return text


def erste(r, k, sonst=None):
    v = r.get(k, sonst)
    v = v[0] if isinstance(v, list) else v
    return sonst if v is None else glatte(float(v))


glatte = lambda v: int(v) if v == int(v) else v
kat = json.load(open(os.path.join(ALT, "presets/stralar/catalog.json"), encoding="utf-8"))
maschine, ablauf = orca("machine"), orca("process")
bei_bambu = orca("machine", BAMBU)
for p in kat["printers"]:
    r = maschine(p["name"])
    p["seitenluefter"] = bool(erste(r, "auxiliary_fan", 0))
    p["filtert"] = bool(erste(r, "support_air_filtration", 0))
    # Mehrere Düsen: Welche davon ein Material bekommt, verteilt noch niemand
    p["duesen"] = len(set(r.get("printer_extruder_id", ["1"])))
    p["machineStartGcode"] = ablauf_text(r["machine_start_gcode"])
    p["machineEndGcode"] = ablauf_text(r["machine_end_gcode"])
    p["wechsel"] = {
        "ablauf": ablauf_text(r["change_filament_gcode"]), "duese": erste(r, "nozzle_volume"),
        "sekunden": erste(r, "machine_load_filament_time") + erste(r, "machine_unload_filament_time"),
        "rueckzug": erste(r, "retract_length_toolchange"),
        # 2 heißt: Das Filament bestimmt, ob vor dem Schneiden weit zurückgezogen wird
        "weitZurueck": erste(r, "enable_long_retraction_when_cut", 0) == 2,
    }
    if p["model"].startswith(("X1", "P1")):
        p["machineStartGcode"] = gruendlicher(p["machineStartGcode"], START)
        p["wechsel"]["ablauf"] = gruendlicher(p["wechsel"]["ablauf"], WECHSEL)
    # Platz um die Düse, von oben gesehen, und Höhe der Führungsstangen über ihr. Alles darin
    # stößt an, wenn daneben schon etwas Fertiges steht. Beim P2S sind sich die Quellen nicht
    # einig, dann gilt die vorsichtigere
    masse = [[erste(q, "extruder_clearance_" + k) for q in (r, bei_bambu(p["name"]))] for k in ("max_radius", "height_to_rod")]
    p["kopf"] = {"umkreis": max(masse[0]), "stangen": min(masse[1])}
    assert p["kopf"]["umkreis"] > 40 and p["kopf"]["stangen"] > 20, p["name"]
    p["bewegung"] = {
        "retraction": erste(r, "retraction_length"), "retractionSpeed": erste(r, "retraction_speed"),
        "minTravel": erste(r, "retraction_minimum_travel"), "wipe": erste(r, "wipe_distance") if erste(r, "wipe") else 0,
        "hop": erste(r, "z_hop"), "hopBelow": erste(r, "retract_lift_below"),
        "speedXy": erste(r, "machine_max_speed_x"), "speedZ": erste(r, "machine_max_speed_z"),
        "speedE": erste(r, "machine_max_speed_e"), "accelXy": erste(r, "machine_max_acceleration_x"),
        "accelZ": erste(r, "machine_max_acceleration_z"), "accelE": erste(r, "machine_max_acceleration_e"),
        "jerkXy": erste(r, "machine_max_jerk_x"), "jerkZ": erste(r, "machine_max_jerk_z"), "jerkE": erste(r, "machine_max_jerk_e"),
    }
# Diese Werte gingen im alten Programm beim Übernehmen verloren
VERLOREN = {"overhang14Speed": "overhang_1_4_speed", "overhang24Speed": "overhang_2_4_speed",
            "overhang34Speed": "overhang_3_4_speed", "overhang44Speed": "overhang_4_4_speed"}
SCHALTER = {"enableOverhangSpeed": "enable_overhang_speed", "detectOverhangWall": "detect_overhang_wall",
            "reduceInfillRetraction": "reduce_infill_retraction", "onlyOneWallTop": "only_one_wall_top",
            "enableArcFitting": "enable_arc_fitting"}
for p in kat["processes"]:
    r = ablauf(p["name"])
    p.update({k: erste(r, o, 0) for k, o in VERLOREN.items()})
    p.update({k: bool(erste(r, o, 0)) for k, o in SCHALTER.items()})
    p.update({k: GLEICH.get(p[k], p[k]) for k in ("lockedSkeletonInfillPattern", "lockedSkinInfillPattern") if k in p})
    p["support"] = {"speed": erste(r, "support_speed"), "interfaceSpeed": erste(r, "support_interface_speed")}

# ------------------------------------------------------------ Voron mit Klipper
# Der Voron-Nachbau mit 350er Bett. Grenzen, Tempo und Ablauf stehen in seiner printer.cfg und gehen
# vor, der Rest kommt von Orca (Trident 350). PRINT_START heizt, sucht den Nullpunkt, richtet das Bett
# aus, vermisst es und zieht vorn zwei Linien. Es zählt Filament fortlaufend (M82): Mit M83 käme die
# zweite Linie doppelt so dick. Auf diesen Linien darf nichts stehen, der Streifen ist gesperrt.
VORON_START = ("M82\nPRINT_START BED=[bed_temperature_initial_layer_single] "
               "EXTRUDER={nozzle_temperature_initial_layer[initial_extruder]}")
bei_voron, voron = orca("machine", hersteller="Voron"), orca("process", hersteller="Voron")
for duese, ueblich in (("0.4", "0.20mm Standard @Voron"), ("0.8", "0.40mm Standard 0.8 nozzle @Voron")):
    r = bei_voron(f"Voron Trident 350 {duese} nozzle")
    kat["printers"].append({
        "id": f"voron-350-{duese}", "vendor": "Voron", "model": "Voron 350", "series": "Voron",
        "name": f"Voron 350 {duese} nozzle", "bedSize": {"x": 350, "y": 350, "z": 290},
        "nozzleDiameter": float(duese), "nozzleVariant": duese, "maxJerkXY": 6, "maxJerkZ": 0.2,
        "pressureAdvance": 0.025, "enableJerk": False, "enablePressureAdvance": False, "filamentDiameter": 1.75,
        "bedExcludeArea": [[48, 0], [252, 0], [252, 9], [48, 9]], "klipper": True, "hoechstens": [300, 120],
        "defaultProcessId": "voron-" + ueblich.split("mm")[0].replace(".", "-") + f"-{duese}",
        "machineStartGcode": VORON_START, "machineEndGcode": "PRINT_END",
        "seitenluefter": False, "filtert": False, "duesen": 1,
        "wechsel": {"ablauf": "", "duese": 0, "sekunden": 0, "rueckzug": 0, "weitZurueck": False},
        "kopf": {"umkreis": erste(r, "extruder_clearance_radius"), "stangen": erste(r, "extruder_clearance_height_to_rod")},
        "bewegung": {
            "retraction": erste(r, "retraction_length"), "retractionSpeed": erste(r, "retraction_speed"),
            "minTravel": erste(r, "retraction_minimum_travel"), "wipe": 2, "hop": erste(r, "z_hop"), "hopBelow": 289,
            "speedXy": 300, "speedZ": 15, "speedE": 120, "accelXy": 6000, "accelZ": 45, "accelE": 1596,
            "jerkXy": 6, "jerkZ": 0.2, "jerkE": 1},
    })
# So heißen die Werte bei Orca, wenn der Name nicht schon passt
VORON_NAMEN = {"firstLayerHeight": "initial_layer_print_height", "wallCount": "wall_loops",
               "bottomSolidLayers": "bottom_shell_layers", "topSolidLayers": "top_shell_layers",
               "solidInfillSpeed": "internal_solid_infill_speed", "firstLayerSpeed": "initial_layer_speed",
               "infillDensity": "sparse_infill_density", "infillAngle": "infill_direction", "solidInfillAngle": "infill_direction",
               "skeletonInfillLineWidth": "sparse_infill_line_width", "skinInfillLineWidth": "sparse_infill_line_width",
               "sparseInfillAcceleration": "default_acceleration", "overhang24Speed": "overhang_2_4_speed",
               "overhang34Speed": "overhang_3_4_speed", "overhang44Speed": "overhang_4_4_speed"}


def voron_wert(alt, neu):
    neu = neu[0] if isinstance(neu, list) else neu
    if isinstance(alt, bool):
        return bool(int(neu))
    if isinstance(alt, str):
        return neu
    return glatte(float(neu[:-1]) / 100 if neu.endswith("%") else float(neu))


vorlage = next(p for p in kat["processes"] if p["name"] == "0.20mm Standard @BBL X1C")
for datei in sorted(glob.glob(os.path.join(ORCA, "Voron/process/*.json"))):
    j = json.load(open(datei, encoding="utf-8"))
    duese = next((d for d in ("0.4", "0.8") if f"Voron Trident 350 {d} nozzle" in voron(j["name"]).get("compatible_printers", [])), None)
    if j.get("instantiation") != "true" or duese is None:
        continue
    r = voron(j["name"])
    p = {}
    for k, v in vorlage.items():
        o = VORON_NAMEN.get(k, re.sub(r"(?<!^)([A-Z])", r"_\1", k).lower())
        p[k] = voron_wert(v, r[o]) if o in r and k not in ("name", "id", "support") else v
    # Klipper bremst nicht von selbst auf seine Grenzen, wenn die Datei mehr verlangt
    p.update({k: min(v, 6000) for k, v in p.items() if k.endswith("Acceleration")})
    p["travelSpeed"] = min(p["travelSpeed"], 300)
    p["id"] = "voron-" + j["name"].split("mm")[0].replace(".", "-") + f"-{duese}"
    p["name"], p["compatiblePrinterIds"] = re.sub(r" 0\.8 nozzle", "", j["name"]), [f"voron-350-{duese}"]
    p["support"] = {"speed": erste(r, "support_speed"), "interfaceSpeed": erste(r, "support_interface_speed")}
    kat["processes"].append(p)
schreibe("drucker.json", {"drucker": kat["printers"]})
schreibe("profile.json", {"profile": kat["processes"]})
druckername = {p["name"]: p["id"] for p in kat["printers"]}

# ------------------------------------------------------------ Filamente aus Orca
dateien = {}
for bib in ("OrcaFilamentLibrary", "BBL"):
    for p in sorted(glob.glob(os.path.join(ORCA, bib, "filament/**/*.json"), recursive=True)):
        j = json.load(open(p, encoding="utf-8"))
        if "name" in j:
            dateien[(bib, j["name"])] = j


def aufloesen(bib, name, gesehen=()):
    j = dateien.get((bib, name))
    if j is None:
        bib, j = "OrcaFilamentLibrary", dateien.get(("OrcaFilamentLibrary", name))
    if j is None or name in gesehen:
        raise SystemExit(f"Vorfahr fehlt: {name}")
    basis = aufloesen(bib, j["inherits"], (*gesehen, name)) if j.get("inherits") else {}
    return {**basis, **{k: v for k, v in j.items() if v not in (["nil"], "nil")}}


def zahl(r, k, sonst=None):
    v = r.get(k)
    v = v[0] if isinstance(v, list) and v else v
    try:
        return float(v)
    except (TypeError, ValueError):
        return sonst


def text(r, k):
    v = r.get(k)
    return "\n".join(v) if isinstance(v, list) else (v or "")


def glatt(o):
    return {k: (int(v) if isinstance(v, float) and v == int(v) else v) for k, v in o.items() if v is not None}


def kurz(hersteller, name):
    """Der Name ohne Drucker und Hersteller."""
    serie = re.sub(r"\s*@.*$", "", name).strip()
    for vorn in (hersteller, re.sub(r" Lab$", "", hersteller)):
        if serie.lower().startswith(vorn.lower() + " "):
            serie = serie[len(vorn) + 1:]
    return serie


nach_name, unbekannt = collections.OrderedDict(), collections.Counter()
for (bib, name), j in dateien.items():
    if j.get("instantiation") != "true":
        continue
    r = aufloesen(bib, name)
    namen = r.get("compatible_printers") or []
    ids = [druckername[n] for n in namen if n in druckername]
    if namen and not ids:
        for n in namen:
            unbekannt[n] += 1
        continue  # nur für Drucker, die wir noch nicht kennen
    hersteller = (r.get("filament_vendor") or ["Generic"])[0]
    serie = kurz(hersteller, name)
    pct = lambda k: None if zahl(r, k) is None else zahl(r, k) / 100
    heiss = zahl(r, "hot_plate_temp", 60)
    v = glatt({
        "name": name, "drucker": ids, "filamentDiameter": zahl(r, "filament_diameter", 1.75),
        "flowRatio": zahl(r, "filament_flow_ratio", 1), "nozzleTemperature": zahl(r, "nozzle_temperature", 220),
        "nozzleTemperatureInitialLayer": zahl(r, "nozzle_temperature_initial_layer", 220),
        "maxVolumetricSpeed": zahl(r, "filament_max_volumetric_speed", 12),
        "fanMaxSpeed": pct("fan_max_speed"), "fanMinSpeed": pct("fan_min_speed"),
        "fanMaxLayerTime": zahl(r, "fan_cooling_layer_time"), "slowDownLayerTime": zahl(r, "slow_down_layer_time"),
        "slowDownMinSpeed": zahl(r, "slow_down_min_speed"), "overhangFanSpeed": pct("overhang_fan_speed"),
        "fanDisableFirstLayers": zahl(r, "close_fan_the_first_x_layers", 1),
        "luefterBleibt": bool(zahl(r, "reduce_fan_stop_start_freq", 0)),
        "seitenluefter": pct("additional_cooling_fan_speed"), "abluft": pct("during_print_exhaust_fan_speed"),
        "filtern": bool(zahl(r, "activate_air_filtration", 0)),
        "ueberhangAb": float((r.get("overhang_fan_threshold") or ["95%"])[0].rstrip("%")) / 100,
        "kammer": zahl(r, "chamber_temperatures", zahl(r, "chamber_temperature")),
        "rueckzug": zahl(r, "filament_retraction_length"), "rueckzugTempo": zahl(r, "filament_retraction_speed"),
        "abstreifen": zahl(r, "filament_wipe_distance"), "anheben": zahl(r, "filament_z_hop"),
        "weichAb": zahl(r, "temperature_vitrification"), "heissest": zahl(r, "nozzle_temperature_range_high"),
        "anlauf": zahl(r, "filament_prime_volume"), "spuelTempo": zahl(r, "filament_flush_volumetric_speed") or None,
        "spuelGrad": zahl(r, "filament_flush_temp") or None,
        "weitZurueck": zahl(r, "filament_retraction_distances_when_cut") if zahl(r, "filament_long_retractions_when_cut") else None,
        "seitenluefterAus": zahl(r, "close_additional_fan_first_x_layers"),
        "seitenluefterVoll": zahl(r, "additional_fan_full_speed_layer"), "seitenluefterErste": zahl(r, "first_x_layer_fan_speed"),
        "stuetze": bool(zahl(r, "filament_is_support", 0)),
        "dichte": zahl(r, "filament_density"), "preis": zahl(r, "filament_cost"),
        "cool": zahl(r, "cool_plate_temp"), "coolErste": zahl(r, "cool_plate_temp_initial_layer"),
        "eng": zahl(r, "eng_plate_temp"), "engErste": zahl(r, "eng_plate_temp_initial_layer"),
        "hot": heiss, "hotErste": zahl(r, "hot_plate_temp_initial_layer", heiss),
        "textured": zahl(r, "textured_plate_temp"), "texturedErste": zahl(r, "textured_plate_temp_initial_layer"),
        "supertack": zahl(r, "supertack_plate_temp"), "supertackErste": zahl(r, "supertack_plate_temp_initial_layer"),
        "start": text(r, "filament_start_gcode"), "ende": text(r, "filament_end_gcode"),
    })
    f = nach_name.setdefault((hersteller, serie), {"hersteller": hersteller, "name": serie,
                                                   "material": (r.get("filament_type") or ["PLA"])[0], "varianten": []})
    f["varianten"].append(v)

# Bambu-Drucker nennen ein eingelegtes Filament nur beim Kürzel. Orca hat dafür eigene, das
# Kürzel des Druckers steht bei Bambu Studio. Übernommen wird nur die Zuordnung zum Namen.
kuerzel = {}
for p in sorted(glob.glob(os.path.join(BAMBU, "BBL/filament/**/*.json"), recursive=True)):
    j = json.load(open(p, encoding="utf-8"))
    if j.get("filament_id"):
        kuerzel.setdefault(re.sub(r"\s*@.*$", "", j["name"]).strip().lower(), j["filament_id"])
for (hersteller, serie), f in nach_name.items():
    namen = (f"{hersteller} {serie}", re.sub(r" Lab$", "", hersteller) + " " + serie, serie)
    f["kennung"] = next((kuerzel[n.lower()] for n in namen if n.lower() in kuerzel), None)

filamente = sorted(nach_name.values(), key=lambda f: (f["hersteller"].lower(), f["name"].lower()))
# G-Code-Stücke wiederholen sich sehr oft: einmal ablegen, per Nummer nennen
stuecke = {"": 0}
for f in filamente:
    for v in f["varianten"]:
        for k in ("start", "ende"):
            v[k] = stuecke.setdefault(v[k], len(stuecke))
schreibe("filamente.json", {"gcode": list(stuecke), "filamente": filamente})
print("Filamente:", len(filamente), "mit", sum(len(f["varianten"]) for f in filamente), "Varianten, Hersteller:",
      len({f["hersteller"] for f in filamente}), "| nur für unbekannte Drucker:", list(unbekannt)[:8])
