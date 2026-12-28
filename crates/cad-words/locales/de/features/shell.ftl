### features/shell.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d5435770
features-shell-no-faces = keine Flächen
# e75f6113
features-shell-missing-geometry = fehlende Geometrie
# e00c2267
features-shell-something-it-was-given-is-gone = Eine ausgewählte Fläche oder Kante existiert nicht mehr.
# 30014048
features-shell-does-not-build = konnte nicht aufgebaut werden
# 88b25116
features-shell-no-thickness = keine Wandstärke
# 21f3b5cd
features-shell-a-shell-needs-a-thickness = Eine Aushöhlung braucht eine Wandstärke
# d8d2ea60
features-shell-pick-the-faces-to-open = Die zu öffnenden Flächen auswählen
# d433effb
features-shell-a-shell = Eine Aushöhlung
# 43c0be78
features-shell-not-a-solid = kein Volumenkörper
# c427a256
features-shell-shell-works-on-a-solid-body = „Aushöhlen“ ist nur bei einem Volumenkörper möglich
# 67df7d72
features-shell-does-not-fit = passt nicht
# 54abd87d
features-shell-walls-fmt-mm-thick-do-not = { $fmt } mm dicke Wände passen nicht in diesen Körper
# 4214e9a7
features-shell-the-geometry-would-not-build = die Geometrie konnte nicht aufgebaut werden
# ed4d64e5
features-shell-shell-could-not-make-walls-fmt = Aus den Freiformflächen dieses Körpers konnten keine { $fmt } mm dicken Wände erstellt werden, weil sich ihre Versätze nicht treffen
# ca97181c
features-shell-the-walls-do-not-fit-in = Die Wände passen nicht in diesen Körper
# 2dd64a69
features-shell-no-angle = kein Winkel
# 8d3d4266
features-shell-its-angle-is-not-a-number = Der Winkel ist keine Zahl. Prüfen Sie die verwendeten Variablen.
# 26f72338
features-shell-a-draft-needs-an-angle = Eine Formschräge braucht einen Winkel
# b4e1b307
features-shell-too-small = zu klein
# a6d83b5a
features-shell-a-draft-under-0-0058-leaves = Die Formschräge muss mindestens 0,0058° betragen. Eine kleinere würde die Flächen nicht verändern.
# da0c12f8
features-shell-too-steep = zu steil
# 5a75d107
features-shell-a-draft-angle-is-less-than = Der Formschrägenwinkel muss kleiner als 89° sein
# 73fb558d
features-shell-pick-the-faces-to-draft = Die Flächen für die Formschräge auswählen
# efa1ce84
features-shell-a-draft = Eine Formschräge
# f33a7c39
features-shell-draft-works-on-a-solid-body = „Formschräge“ ist nur bei einem Volumenkörper möglich
# 8be8d8d9
features-shell-neutral-drafted = neutrale Fläche ausgewählt
# 5524d000
features-shell-the-neutral-planes-face-is-not = Die Fläche der Neutralebene selbst kann keine Formschräge erhalten
# 0bdb6d8f
features-shell-does-not-draft = Formschräge nicht möglich
# 9cf35a51
features-shell-a-face-that-comes-to-a = Eine Fläche, die abseits der Neutralebene in einer Spitze endet, etwa eine Kegelspitze, kann keine Formschräge erhalten
# b8accf57
features-shell-the-draft-could-not-be-built = Die Formschräge konnte nicht aufgebaut werden
# 206fa4c5
features-shell-a-face-cannot-be-drafted-about = Eine Fläche kann zu dieser Neutralebene keine Formschräge erhalten. Sie ist parallel zur Ebene, oder der Winkel ist zu steil.
# 52d56702
features-shell-these-faces-do-not-draft-a = Diese Flächen konnten keine Formschräge erhalten. Eine Fläche ist parallel zur Neutralebene, oder der Winkel ist zu steil.
# 6cf6010a
features-shell-the-face-it-opens = Eine ausgewählte Fläche
# 6cf6010a
features-shell-the-face-it-drafts = Eine ausgewählte Fläche
# ce635c4e
features-shell-shell = die Aushöhlung
# 29149f18
features-shell-shell-could-not-make-walls-tight = { $thickness } mm dicke Wände konnten nicht erstellt werden. { $count ->
    [one] { $count } Fläche ist
    *[other] { $count } Flächen sind
} zu stark gekrümmt, mit einem kleinsten Radius von { $radius } mm. Die Wände müssen dünner sein.
# fc519e35
features-shell-not-outward = Wände müssen nach innen gehen
# 4be42733
features-shell-faces-kept-solid-need-walls-inward = Um Flächen massiv zu halten, müssen die Wände nach innen gehen
# 2b33f4c9
features-shell-the-face-it-keeps-solid = Die massiv gehaltene Fläche
# e22f8ce5
features-shell-the-face-the-walls-follow = Die Fläche, der die Wände folgen
# 8454a33a
features-shell-on-another-body-than-the = Diese Fläche liegt an einem anderen Körper als die offenen Flächen
# d3f7f81f
features-shell-it-is-picked-in-another-box = Diese Fläche ist auch in einem anderen Feld ausgewählt. Wählen Sie jede Fläche nur in einem Feld aus.
# 8c49b651
features-shell-the-faces-round-what-stays-solid = Die Wände können nicht unter den massiv gehaltenen Flächen verlaufen. Die umgebenden Flächen können nicht so weit verlängert werden, dass sie sie abdecken.
# c43423ce
features-shell-a-face-it-opens-is-grown = Eine offene Fläche ist von den massiv gehaltenen Flächen betroffen. Öffnen Sie eine andere Fläche.
# 1b6979bc
features-shell-the-walls-do-not-make-one = Die Wände unter den massiv gehaltenen Flächen ergeben keinen zusammenhängenden Volumenkörper
