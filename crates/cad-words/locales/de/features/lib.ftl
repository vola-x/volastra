### features/lib.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 53055f2c
features-lib-its-end-is-no-length = Das Ende verwendet keinen Abstand
# 95bf8100
features-lib-an-extrude-of-0-mm-makes = Die Tiefe einer Extrusion muss größer als 0 mm sein
# 9abb2092
features-lib-a-radius-of-value-mm-is = Der Radius muss größer als 0 sein, beträgt aber { $value } mm
# 6efee061
features-lib-a-chamfer-of-value-mm-is = Die Fase muss größer als 0 sein, beträgt aber { $value } mm
# 789cbafd
features-lib-walls-value-mm-thick-are-no = Die Wandstärke muss größer als 0 sein, beträgt aber { $value } mm
# 318bef17
features-lib-a-draft-of-value-is-no = Der Formschrägenwinkel muss größer als 0° sein, beträgt aber { $value }°
# 19562fb7
features-lib-it-goes-through-all-it-has = Eine Bohrung „Durch alles“ hat keine Tiefe
# dee1e23c
features-lib-a-hole-value-mm-deep-is = Die Bohrungstiefe muss größer als 0 sein, beträgt aber { $value } mm
# cc6a7493
features-lib-it-has-no-second-direction = Dieses Feature hat keine zweite Richtung
# 17d5ecb0
features-lib-instances-0-mm-apart-are-one = Instanzen mit 0 mm Abstand lägen an derselben Stelle
# 96c6e550
features-lib-a-turn-of-value-is-no = Der Winkel muss größer als 0° sein, beträgt aber { $value }°
# 6f3ed007
features-lib-it-moves-along-nothing-it-has = Es ist nichts ausgewählt, entlang dessen verschoben wird, deshalb gibt es keinen Abstand
# 7bcaecd2
features-lib-it-turns-nothing-it-has-no = Dieses Feature dreht nicht und hat deshalb keinen Winkel
# 4e1d43d1
features-lib-p-cannot-follow-a-variable = { $p } kann keiner Variablen folgen
# f6eaa2c2
features-lib-it-scales-along-no-line-through = Es gibt keine Linie, entlang der skaliert wird
# b32d7e8d
features-lib-it-turns-about-no-line-through = Es gibt keine Linie, um die gedreht wird
# 082b1fcb
features-lib-its-second-end-is-no-length = Das zweite Ende verwendet keinen Abstand
# ea96a34b
features-lib-its-end-is-no-offset = Das Ende verwendet keinen Versatz
# 9640cfcb
features-lib-its-second-end-is-no-offset = Das zweite Ende verwendet keinen Versatz
# 45cbdc4f
features-lib-its-start-is-no-offset = Der Start verwendet keinen Versatz
# d8fb65c4
features-lib-it-has-no-draft = Dieses Feature hat keine Formschräge
# 42d1b6b5
features-lib-it-has-no-wall = Dieses Feature hat keine dünne Wand
# 9e279d95
features-lib-it-turns-one-way-it-has = Diese Rotation geht nur in eine Richtung und hat deshalb keinen zweiten Winkel
# 6b058798
features-lib-a-revolve-of-value-is-no = Der Rotationswinkel muss größer als 0° sein, beträgt aber { $value }°
# 1e1e43e3
features-lib-a-size-of-value-is-less = Die Größe muss 0 oder mehr sein, nicht { $value }. Bei 0 wird der Wert des Blechs verwendet.
# bd0c2d15
features-lib-p-is-not-a-dimension = { $p } ist keine Bemaßung
# 1d65ada3
features-lib-the-sketch-cannot-be-solved-with = Die Skizze kann mit einer Bemaßung von { $value }{ $unit } nicht gelöst werden
# dd559879
features-lib-an-argument-must-be-a-number = Ein Argument muss eine Zahl sein
# 95e9e082
features-lib-a-pattern-can-make-at-most = Ein Muster kann höchstens { $assembly } Komponenten erzeugen. Anzahl verringern oder weniger Komponenten kopieren.
# 72ef2aa2
features-lib-its-spacing-must-be-more-than = Der Abstand muss größer als 0 sein
# 345658de
features-lib-a-pattern-round-an-axis-has = Ein kreisförmiges Muster hat keinen Abstand
# 7f2b2131
features-lib-its-angle-must-be-more-than = Der Winkel muss größer als 0° und höchstens 360° sein
# 225070e6
features-lib-a-pattern-along-a-direction-has = Ein lineares Muster hat keinen Winkel
# 327dc787
features-lib-a-pattern-of-one-direction-has = Dieses Muster hat keine Richtung 2
# d02b980e
features-lib-value-instances-is-no-count = Die Anzahl der Instanzen muss eine ganze Zahl sein, nicht { $value }
# e0ecef9f
features-lib-something-it-uses-failed = eine verwendete Eingabe ist fehlerhaft
# 13e8ec47
features-lib-what-it-builds-on-did-not = Ein verwendetes Feature konnte nicht aufgebaut werden
# 926ab21e
features-lib-suppressed-with-what-it-reads = unterdrückt, weil etwas, das es verwendet, unterdrückt ist
# cb0b8d79
features-lib-what-it-is-on-or-takes = Ein verwendetes Feature ist unterdrückt
# 94616286
features-lib-its-sketch-did-not-build-message = Die Skizze konnte nicht aufgebaut werden: { $message }
# e75f6113
features-lib-missing-geometry = fehlende Geometrie
# e00c2267
features-lib-something-it-was-given-is-gone = Eine ausgewählte Fläche oder Kante existiert nicht mehr.
# adce33d1
features-lib-name-only-deletes-surfaces-delete-a = { $name } löscht nur Oberflächen. Um den Schnitt { $to ->
    [mirror] zu spiegeln
   *[pattern] als Muster zu kopieren
}, ein Stück eines Volumenkörpers löschen.
# e043671f
features-lib-name-only-splits-the-body-delete = { $name } teilt den Körper nur. Um den Schnitt { $to ->
    [mirror] zu spiegeln
   *[pattern] als Muster zu kopieren
}, ein Stück davon löschen.
# 3c3398d1
features-lib-name-takes-nothing-off-the-main = { $name } entfernt nichts vom Hauptkörper, deshalb gibt es nichts { $to ->
    [mirror] zu spiegeln
    *[pattern] für das Muster
}.
# 4a11621c
features-lib-takes-nothing-away = nichts entfernt
# b9aa0c0f
features-lib-a-curve-edge-or-point-it = Eine ausgewählte Kurve, eine Kante oder ein Punkt existiert nicht mehr.
# 571b5698
features-lib-a-curve-or-edge-it-was = Eine verwendete Kurve oder Kante existiert nicht mehr.
# c5d2d310
features-lib-a-sketch-it-uses-did-not = Eine von diesem Feature verwendete Skizze konnte nicht aufgebaut werden. { UPPER_FIRST($message) }
# e241b9e9
features-lib-empty-sketch = leere Skizze
# 2d0f46ad
features-lib-its-sketch-has-nothing-to-extrude = Die Skizze enthält nichts zum Extrudieren
# 2cc72613
features-lib-a-surface-extrude-takes-the-whole = Eine Oberflächenextrusion verwendet die ganze Skizze, keine Bereiche
# 651706dd
features-lib-a-surface-revolve-takes-the-whole = Eine Oberflächenrotation verwendet die ganze Skizze, keine Bereiche
# 02e21a20
features-lib-a-surface-sweep-takes-the-whole = Eine Oberflächenaustragung verwendet die ganze Skizze, keine Bereiche
# ce0b01e1
features-lib-a-surface-base-flange-takes-the = Ein Basisblech als Oberfläche verwendet die ganze Skizze, keine Bereiche
