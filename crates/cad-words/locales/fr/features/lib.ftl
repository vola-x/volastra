### features/lib.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 53055f2c
features-lib-its-end-is-no-length = La fin n'utilise pas de distance
# 95bf8100
features-lib-an-extrude-of-0-mm-makes = La profondeur d'une extrusion doit être supérieure à 0 mm
# 9abb2092
features-lib-a-radius-of-value-mm-is = Le rayon doit être supérieur à 0, mais il est de { $value } mm
# 6efee061
features-lib-a-chamfer-of-value-mm-is = Le chanfrein doit être supérieur à 0, mais il est de { $value } mm
# 789cbafd
features-lib-walls-value-mm-thick-are-no = L'épaisseur de paroi doit être supérieure à 0, mais elle est de { $value } mm
# 318bef17
features-lib-a-draft-of-value-is-no = L'angle de dépouille doit être supérieur à 0°, mais il est de { $value }°
# 19562fb7
features-lib-it-goes-through-all-it-has = Un perçage À travers tout n'a pas de profondeur
# dee1e23c
features-lib-a-hole-value-mm-deep-is = La profondeur du perçage doit être supérieure à 0, mais elle est de { $value } mm
# cc6a7493
features-lib-it-has-no-second-direction = Cette fonction n'a pas de deuxième direction
# 17d5ecb0
features-lib-instances-0-mm-apart-are-one = Des occurrences espacées de 0 mm seraient au même endroit
# 96c6e550
features-lib-a-turn-of-value-is-no = L'angle doit être supérieur à 0°, mais il est de { $value }°
# 6f3ed007
features-lib-it-moves-along-nothing-it-has = Rien n'est sélectionné pour la direction du déplacement, il n'y a donc pas de distance
# 7bcaecd2
features-lib-it-turns-nothing-it-has-no = Cette fonction ne fait rien pivoter et n'a donc pas d'angle
# 4e1d43d1
features-lib-p-cannot-follow-a-variable = { $p } ne peut pas suivre une variable
# f6eaa2c2
features-lib-it-scales-along-no-line-through = Il n'y a pas de ligne le long de laquelle mettre à l'échelle
# b32d7e8d
features-lib-it-turns-about-no-line-through = Il n'y a pas de ligne autour de laquelle faire pivoter
# 082b1fcb
features-lib-its-second-end-is-no-length = La deuxième fin n'utilise pas de distance
# ea96a34b
features-lib-its-end-is-no-offset = La fin n'utilise pas de décalage
# 9640cfcb
features-lib-its-second-end-is-no-offset = La deuxième fin n'utilise pas de décalage
# 45cbdc4f
features-lib-its-start-is-no-offset = Le départ n'utilise pas de décalage
# d8fb65c4
features-lib-it-has-no-draft = Cette fonction n'a pas de dépouille
# 42d1b6b5
features-lib-it-has-no-wall = Cette fonction n'a pas de paroi mince
# 9e279d95
features-lib-it-turns-one-way-it-has = Cette révolution ne va que dans une direction et n'a donc pas de deuxième angle
# 6b058798
features-lib-a-revolve-of-value-is-no = L'angle de révolution doit être supérieur à 0°, mais il est de { $value }°
# 1e1e43e3
features-lib-a-size-of-value-is-less = La taille doit être 0 ou plus, pas { $value }. Avec 0, la valeur de la tôle est utilisée.
# bd0c2d15
features-lib-p-is-not-a-dimension = { $p } n'est pas une cote
# 1d65ada3
features-lib-the-sketch-cannot-be-solved-with = L'esquisse ne peut pas être résolue avec une cote de { $value }{ $unit }
# dd559879
features-lib-an-argument-must-be-a-number = Un argument doit être un nombre
# 95e9e082
features-lib-a-pattern-can-make-at-most = Une répétition peut créer au plus { $assembly } composants. Réduisez le nombre d'occurrences ou copiez moins de composants.
# 72ef2aa2
features-lib-its-spacing-must-be-more-than = L'espacement doit être supérieur à 0
# 345658de
features-lib-a-pattern-round-an-axis-has = Une répétition circulaire n'a pas d'espacement
# 7f2b2131
features-lib-its-angle-must-be-more-than = L'angle doit être supérieur à 0° et au plus de 360°
# 225070e6
features-lib-a-pattern-along-a-direction-has = Une répétition linéaire n'a pas d'angle
# 327dc787
features-lib-a-pattern-of-one-direction-has = Cette répétition n'a pas de direction 2
# d02b980e
features-lib-value-instances-is-no-count = Le nombre d'occurrences doit être un nombre entier, pas { $value }
# e0ecef9f
features-lib-something-it-uses-failed = un élément utilisé a échoué
# 13e8ec47
features-lib-what-it-builds-on-did-not = Une fonction utilisée n'a pas pu être construite
# 926ab21e
features-lib-suppressed-with-what-it-reads = désactivé, car un élément utilisé est désactivé
# cb0b8d79
features-lib-what-it-is-on-or-takes = Une fonction qu'elle utilise est désactivée
# 94616286
features-lib-its-sketch-did-not-build-message = L'esquisse n'a pas pu être construite : { $message }
# e75f6113
features-lib-missing-geometry = géométrie manquante
# e00c2267
features-lib-something-it-was-given-is-gone = Une face ou une arête sélectionnée n'existe plus.
# adce33d1
features-lib-name-only-deletes-surfaces-delete-a = { $name } ne supprime que des surfaces. Supprimez un morceau d'un solide pour pouvoir { $to ->
    [mirror] appliquer une symétrie à
   *[pattern] répéter
} la coupe.
# e043671f
features-lib-name-only-splits-the-body-delete = { $name } ne fait que diviser le corps. Supprimez-en un morceau pour pouvoir { $to ->
    [mirror] appliquer une symétrie à
   *[pattern] répéter
} la coupe.
# 3c3398d1
features-lib-name-takes-nothing-off-the-main = { $name } ne retire rien du corps principal, il n'y a donc rien à { $to ->
    [mirror] copier par symétrie
    *[pattern] répéter
}.
# 4a11621c
features-lib-takes-nothing-away = rien n'a été retiré
# b9aa0c0f
features-lib-a-curve-edge-or-point-it = Une courbe, une arête ou un point sélectionné n'existe plus.
# 571b5698
features-lib-a-curve-or-edge-it-was = Une courbe ou une arête utilisée n'existe plus.
# c5d2d310
features-lib-a-sketch-it-uses-did-not = Une esquisse utilisée par cette fonction n'a pas pu être construite. { UPPER_FIRST($message) }
# e241b9e9
features-lib-empty-sketch = esquisse vide
# 2d0f46ad
features-lib-its-sketch-has-nothing-to-extrude = L'esquisse ne contient rien à extruder
# 2cc72613
features-lib-a-surface-extrude-takes-the-whole = Une extrusion de surface utilise toute l'esquisse, pas des régions
# 651706dd
features-lib-a-surface-revolve-takes-the-whole = Une révolution de surface utilise toute l'esquisse, pas des régions
# 02e21a20
features-lib-a-surface-sweep-takes-the-whole = Un balayage de surface utilise toute l'esquisse, pas des régions
# ce0b01e1
features-lib-a-surface-base-flange-takes-the = Une tôle de base en surface utilise toute l'esquisse, pas des régions
