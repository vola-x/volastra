### sketch/check.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# fe55bd22
sketch-check-overlap = chevauchement
# 54d5dbf0
sketch-check-gap = écart
# f23447ee
sketch-check-open-end = extrémité libre
# f38c764c
sketch-check-branch = embranchement
# ebab12f8
sketch-check-no-size = taille nulle
# d916ba52
sketch-check-crossing = croisement
# 983f43b0
sketch-check-a-gap-of-units-keeps-its = un écart de { $units } laisse son contour ouvert
# 8d9d54f6
sketch-check-it-has-no-closed-outline = elle n'a pas de contour fermé
# defbdf10
sketch-check-no-solid-why-close-it-in = Aucun solide : { $why }. Fermez le contour dans l'esquisse, ou créez une surface (U).
# 97190480
sketch-check-no-solid-its-lines-are-all = Impossible d'en faire un solide, car toutes les lignes sont des lignes de construction. Dans l'esquisse, sélectionnez-les et cliquez sur Construction.
# ab7e286c
sketch-check-it-has-a-curve-of-no = Une courbe n'a pas de longueur, ce qui peut faire échouer le solide. Supprimez-la dans l'esquisse.
# f471f4e1
sketch-check-curves-of-it-lie-on-each = Certaines courbes se chevauchent, ce qui peut faire échouer le solide. Supprimez-en une dans l'esquisse.
# a82ba66f
sketch-check-count-curves-of-no-size = { $count ->
    [one] { $count } courbe sans longueur
    *[other] { $count } courbes sans longueur
}
# 99171b53
sketch-check-count-overlaps = { $count ->
    [one] { $count } chevauchement
   *[other] { $count } chevauchements
}
# 075cfc92
sketch-check-count-gaps = { $count ->
    [one] { $count } écart
   *[other] { $count } écarts
}
# 9c368578
sketch-check-count-open-ends = { $count ->
    [one] { $count } extrémité libre
   *[other] { $count } extrémités libres
}
# 0429f8c6
sketch-check-count-self-intersections = { $count ->
    [one] { $count } auto-intersection
   *[other] { $count } auto-intersections
}
# d5d3fa1f
sketch-check-count-branches = { $count ->
    [one] { $count } embranchement
   *[other] { $count } embranchements
}
# 007db460
sketch-check-first-then = { $first } · { $then }
# cff462bb
sketch-check-its-outline-is-open-ends = son contour est ouvert ({ $ends })
# 7c61bb1e
sketch-check-its-open-curves-ends-are = Les courbes ouvertes ({ $ends }) sont ignorées. Seul le contour fermé est utilisé.
