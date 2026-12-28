### features/placed.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b093bc
features-placed-that-face-is-not-flat-pick = Diese Fläche ist nicht eben. Wählen Sie eine ebene Fläche oder eine Ebene aus.
# 61856ce8
features-placed-that-face-cannot-take-a-sketch = Auf dieser Fläche kann keine Skizze platziert werden: { $e }
# 0772866b
features-placed-the-face-it-is-on = Die Trägerfläche
# ab3dac53
features-placed-the-face-it-is-on-is = Die Trägerfläche existiert nicht mehr
# b6a9d87a
features-placed-the-face-it-is-on-was = Die Trägerfläche wurde in Flächen geteilt, die nicht in einer Ebene liegen
# 5309ae55
features-placed-it = Die referenzierte Geometrie
# 852261b0
features-placed-the-plane-this-sketch-is-on = Die Ebene dieser Skizze ist fehlgeschlagen oder existiert nicht mehr. Die Skizze bleibt an ihrer Stelle, folgt der Ebene aber nicht mehr.
# f5b7deda
features-placed-the-face-this-sketch-is-on = Die Fläche, auf der diese Skizze liegt, existiert nicht mehr – die Skizze bleibt, wo sie war, und folgt dem Modell nicht.
# e75f6113
features-placed-missing-geometry = fehlende Geometrie
# 2f93222b
features-placed-the-plane-it-is-on-did = Die Trägerebene ist fehlgeschlagen oder existiert nicht mehr
# ef0fc947
features-placed-the-body-it-is-on-is = Der Trägerkörper kommt später im Baum
# 440868ac
features-placed-links-lost = { $how ->
    [turned] { $n ->
        [one] Ein Teil des Modells, mit dem diese Skizze verbunden ist, wird von ihrer jetzigen Ebene aus nicht mehr wie zuvor in sie projiziert
       *[other] { $n } Teile des Modells, mit denen diese Skizze verbunden ist, werden von ihrer jetzigen Ebene aus nicht mehr wie zuvor in sie projiziert
    }
    [cross] { $n ->
        [one] Ein Teil des Modells, mit dem diese Skizze verbunden ist, kreuzt die Skizzenebene nicht mehr
       *[other] { $n } Teile des Modells, mit denen diese Skizze verbunden ist, kreuzen die Skizzenebene nicht mehr
    }
    [gone] { $n ->
        [one] Ein Teil des Modells, mit dem diese Skizze verbunden ist, existiert nicht mehr
       *[other] { $n } Teile des Modells, mit denen diese Skizze verbunden ist, existieren nicht mehr
    }
    [mixed] { $n } Teile des Modells, mit denen diese Skizze verbunden ist, existieren nicht mehr, kreuzen ihre Ebene nicht mehr oder werden nicht mehr wie zuvor in sie projiziert
   *[some] { $n } Teile des Modells, mit denen diese Skizze verbunden ist, existieren nicht mehr oder kreuzen ihre Ebene nicht mehr
} – diese Bezüge sind nun unterbrochen und werden nicht aktualisiert.
