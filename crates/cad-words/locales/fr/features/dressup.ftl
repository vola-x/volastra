### features/dressup.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 765cb39b
features-dressup-all-of-n = { $n ->
    [1] son arête
   *[other] ses { $n } arêtes
}
# 330cf4a8
features-dressup-on-body = {" "}sur { $body }
# 3d81eb87
features-dressup-the-radius-does-not-fit = le rayon ne convient pas
# 71415429
features-dressup-the-radius-mm-does-not-fit = Le rayon de { $radius } mm est incompatible avec { $edges }{ $on }.
# c8dad8ea
features-dressup-a-radius-mm-fillet-makes-a-broken = Un congé de { $radius } mm n'est pas possible ici{ $on }. Essayez un autre rayon, moins d'arêtes, ou les arêtes situées après le coin où l'arrondi s'arrête.
# 9758fcce
features-dressup-the-size-does-not-fit = la taille ne convient pas
# 54c80fd2
features-dressup-the-size-mm-chamfer-does-not-fit = Le chanfrein de { $size } mm est incompatible avec { $edges }{ $on }.
# 4b98a990
features-dressup-no-edges = aucune arête
# 326fbe2f
features-dressup-the-edge-it-rounds = Une arête sélectionnée
# 326fbe2f
features-dressup-the-edge-it-chamfers = Une arête sélectionnée
# e75f6113
features-dressup-missing-geometry = géométrie manquante
# e00c2267
features-dressup-something-it-was-given-is-gone = Une face ou une arête sélectionnée n'existe plus.
# 975999e9
features-dressup-sheet-metal = tôlerie
# 49ac0b6c
features-dressup-on-sheet-metal-a-tool-goes = En tôlerie, sélectionnez les petites arêtes en travers de la tôle pour créer { $tool ->
    [fillet] un congé
   *[chamfer] un chanfrein
}. Le long de la face, la tôle ne se développerait plus à plat.
# b79e617b
features-dressup-that-tool-would-not-stay-square = { $tool ->
    [fillet] Ce congé
    *[chamfer] Ce chanfrein
} ne serait pas perpendiculaire à la tôle, et le corps ne pourrait plus être déplié
# 63d3cd29
features-dressup-no-radius = aucun rayon
# e50ce47e
features-dressup-a-fillets-radius-must-be-more = Le rayon du congé doit être supérieur à 0
# b64ce0bc
features-dressup-each-edge-needs-its-radii = Chaque arête a besoin d'un rayon
# 5b84ee42
features-dressup-it-rounds-no-edges-pick-some = Sélectionnez des arêtes à arrondir
# d0b5b7be
features-dressup-on-sheet-metal-a-fillet-keeps = En tôlerie, un congé doit avoir le même rayon sur toute sa longueur
# 30014048
features-dressup-does-not-build = n'a pas pu être construit
# 84b4a5df
features-dressup-the-fillet-could-not-be-built = Le congé n'a pas pu être construit
# ebab12f8
features-dressup-no-size = aucune taille
# ccb6e9ad
features-dressup-a-chamfers-size-must-be-more = La taille du chanfrein doit être supérieure à 0
# 9b756000
features-dressup-a-chamfers-angle-is-less-than = L'angle du chanfrein doit être inférieur à 90°
# 6858cf11
features-dressup-it-chamfers-no-edges-pick-some = Sélectionnez des arêtes à chanfreiner
# 04af2199
features-dressup-the-chamfer-could-not-be-built = Le chanfrein n'a pas pu être construit
# f7fc4877
features-dressup-no-corner-to-round = aucun coin à arrondir
# f0b27f23
features-dressup-the-faces-meet-smoothly-along-so = Les faces se raccordent tangentiellement le long de { $edges }{ $on }. Sélectionnez des arêtes où les faces forment un angle.
