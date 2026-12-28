### engine/calls.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 64b5cfee
engine-calls-it-needs-its-id-type-one = Wert für { $id } eingeben
# 56ff59d2
engine-calls-tool-has-no-input = { $count ->
    [0] { $tool } hat keine Eingabe namens { $id }. Dieses Werkzeug hat keine Eingaben.
    *[other] { $tool } hat keine Eingabe namens { $id }. Verwenden Sie eine von diesen: { $ids }.
}
# 0a6a389e
engine-calls-tool-has-no-number = { $count ->
    [0] { $tool } hat keine Zahl namens { $id }. Dieses Werkzeug hat keine Zahlen.
    *[other] { $tool } hat keine Zahl namens { $id }. Verwenden Sie eine von diesen: { $ids }.
}
# dcf486b1
engine-calls-tool-has-no-option = { $count ->
    [0] { $tool } hat keine Option namens { $id }. Dieses Werkzeug hat keine Optionen.
    *[other] { $tool } hat keine Option namens { $id }. Verwenden Sie eine von diesen: { $ids }.
}
# 092cd3a9
engine-calls-tool-option-takes = { $id } von { $tool } kann nicht { $value } sein. Verwenden Sie eines von { $ids }.
# a86ef25c
engine-calls-pick-the-surfaces-to-knit = Zusammenzufügende Flächenkörper auswählen
# 79ac71b5
engine-calls-there-are-no-bodies-to-delete = Es gibt keine Körper zum Löschen
# 5c5abce3
engine-calls-pick-the-bodies-to-delete = Zu löschende Körper auswählen
# af40bff2
engine-calls-there-is-no-solid-to-shell = Es gibt keinen Volumenkörper zum Aushöhlen
# 9c91eab3
engine-calls-to-open = zum Öffnen
# e68e8c30
engine-calls-to-keep-solid = zum Massivhalten
# f725d3d1
engine-calls-for-the-walls-to-follow = als Vorgabe für die Wände
# ab8717e6
engine-calls-pick-faces-of-the-body-it-opens = Flächen des auszuhöhlenden Körpers auswählen
# 1e190280
engine-calls-there-is-no-solid-to-draft = Es gibt keinen Volumenkörper für eine Formschräge
# 06eac4a7
engine-calls-to-draft = für die Formschräge
# 0ab6219f
engine-calls-pick-the-neutral-plane = Neutrale Ebene auswählen
# 9a62fc8d
engine-calls-for-the-neutral-plane = für die neutrale Ebene
# 3c25eda3
engine-calls-there-are-no-bodies-to-combine = Es gibt keine Körper zum Kombinieren
# ad0aee52
engine-calls-pick-the-main-body = Hauptkörper auswählen
# 78ad5899
engine-calls-there-is-nothing-to-mirror = Es gibt nichts zu spiegeln
# 3ae9e2b0
engine-calls-pick-the-plane-to-mirror-about = Spiegelebene auswählen
# a813eef7
engine-calls-there-is-nothing-to-copy = Es gibt nichts zu kopieren
# 050991d3
engine-calls-pick-the-direction = Richtung auswählen
# 7b503fe2
engine-calls-pick-direction-2 = Richtung 2 auswählen
# 5e1f672e
engine-calls-pick-the-axis = Achse auswählen
# 023445e3
engine-calls-there-are-no-bodies-to-move = Es gibt keine Körper zum Verschieben
# 2eab6aff
engine-calls-the-faces-and-edges-to-move = Zu verschiebende Flächen und Kanten
# b5422ad3
engine-calls-pick-the-bodies-to-move-or = Zu verschiebende oder zu kopierende Körper auswählen
# d563cc11
engine-calls-pick-what-it-moves-along-an = Kante, Achse oder Ebene auswählen, entlang der verschoben wird
# 2ed03a82
engine-calls-pick-the-point-it-moves-from = Punkt auswählen, von dem aus verschoben wird
# c844e134
engine-calls-pick-the-point-it-moves-to = Punkt auswählen, zu dem verschoben wird
# 827973c6
engine-calls-pick-faces-and-edges-of-one = Flächen und Kanten eines einzigen Körpers auswählen
# 7c3a1a2d
engine-calls-pick-what = { $what } auswählen
# 0db22d46
engine-calls-there-are-no-bodies-to-scale = Es gibt keine Körper zum Skalieren
# 34a82480
engine-calls-the-faces-and-edges-to-scale = Zu skalierende Flächen und Kanten
# 857af4b5
engine-calls-pick-the-bodies-to-scale = Zu skalierende Körper auswählen
# 4838668e
engine-calls-pick-the-point-it-scales-about = Punkt auswählen, um den skaliert wird
# a3680015
engine-calls-pick-the-profile-to-extrude = Zu extrudierendes Profil auswählen
# e883533e
engine-calls-pick-the-plane-it-starts-on = Startebene auswählen
# 01b92ff3
engine-calls-pick-the-vertex-it-ends-at = Eckpunkt für das Ende auswählen
# c5f967bd
engine-calls-pick-the-face-it-ends-at = Fläche für das Ende auswählen
# dde6a92c
engine-calls-pick-the-body-it-ends-at = Körper für das Ende auswählen
# 5694a790
engine-calls-pick-the-profile-to-turn = Zu rotierendes Profil auswählen
# 383ac748
engine-calls-pick-the-axis-to-turn-about = Drehachse auswählen
# b39b3418
engine-calls-pick-the-profile-to-sweep = Auszutragendes Profil auswählen
# 29bdfc6c
engine-calls-no-solid-body-is-under-the = Unter den Bohrungen liegt kein Volumenkörper
# 5fec6713
engine-calls-size-is-not-an-iso-metric = { $size } ist keine metrische ISO-Größe
# ef98b651
engine-calls-click-on-the-face-where-each = Für jede Bohrung auf eine Fläche klicken
# 0c69caa8
engine-calls-pick-the-face-the-holes-go = Fläche für die Bohrungen auswählen
# 53f89aa4
engine-calls-the-holes-go-on = für die Bohrungen
# 85e38313
engine-calls-holes-go-on-a-flat-face = Ebene Fläche für die Bohrungen auswählen
# b1a0ad2b
engine-calls-there-is-no-solid-to-chamfer = Es gibt keinen Volumenkörper für eine Fase
# 74c78a19
engine-calls-there-is-no-solid-to-round = Es gibt keinen Volumenkörper für eine Verrundung
# 6858cf11
engine-calls-it-chamfers-no-edges-pick-some = Kanten für die Fase auswählen
# 5b84ee42
engine-calls-it-rounds-no-edges-pick-some = Zu verrundende Kanten auswählen
# ae271579
engine-calls-the-part-has-nothing-built-yet = Am Teil ist noch nichts aufgebaut
# 13f423c8
engine-calls-its-param-cannot-follow-a-variable = { $param } kann keine Variable verwenden. Geben Sie eine Zahl ein.
