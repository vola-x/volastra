### sketch/check.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# fe55bd22
sketch-check-overlap = Überlappung
# 54d5dbf0
sketch-check-gap = Lücke
# f23447ee
sketch-check-open-end = offenes Ende
# f38c764c
sketch-check-branch = Verzweigung
# ebab12f8
sketch-check-no-size = ohne Größe
# d916ba52
sketch-check-crossing = Kreuzung
# 983f43b0
sketch-check-a-gap-of-units-keeps-its = eine Lücke von { $units } lässt den Umriss offen
# 8d9d54f6
sketch-check-it-has-no-closed-outline = es gibt keine geschlossene Kontur
# defbdf10
sketch-check-no-solid-why-close-it-in = Kein Volumenkörper: { $why }. In der Skizze schließen oder eine Oberfläche erzeugen (U).
# 97190480
sketch-check-no-solid-its-lines-are-all = Daraus kann kein Volumenkörper entstehen, weil alle Linien Hilfslinien sind. Wählen Sie sie in der Skizze aus und klicken Sie auf „Hilfsgeometrie“.
# ab7e286c
sketch-check-it-has-a-curve-of-no = Eine Kurve hat keine Länge, dadurch kann der Volumenkörper fehlschlagen. Löschen Sie sie in der Skizze.
# f471f4e1
sketch-check-curves-of-it-lie-on-each = Einige Kurven überlappen sich, dadurch kann der Volumenkörper fehlschlagen. Löschen Sie eine davon in der Skizze.
# a82ba66f
sketch-check-count-curves-of-no-size = { $count ->
    [one] { $count } Kurve ohne Länge
    *[other] { $count } Kurven ohne Länge
}
# 99171b53
sketch-check-count-overlaps = { $count ->
    [one] { $count } Überlappung
   *[other] { $count } Überlappungen
}
# 075cfc92
sketch-check-count-gaps = { $count ->
    [one] { $count } Lücke
   *[other] { $count } Lücken
}
# 9c368578
sketch-check-count-open-ends = { $count ->
    [one] { $count } offenes Ende
   *[other] { $count } offene Enden
}
# 0429f8c6
sketch-check-count-self-intersections = { $count ->
    [one] { $count } Selbstüberschneidung
   *[other] { $count } Selbstüberschneidungen
}
# d5d3fa1f
sketch-check-count-branches = { $count ->
    [one] { $count } Verzweigung
   *[other] { $count } Verzweigungen
}
# 007db460
sketch-check-first-then = { $first } · { $then }
# cff462bb
sketch-check-its-outline-is-open-ends = der Umriss ist offen ({ $ends })
# 7c61bb1e
sketch-check-its-open-curves-ends-are = Offene Kurven ({ $ends }) werden ignoriert. Nur die geschlossene Kontur wird verwendet.
