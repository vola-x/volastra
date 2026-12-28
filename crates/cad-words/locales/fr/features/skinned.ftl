### features/skinned.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 931de4b3
features-skinned-its-curves-cannot-be-read = Les courbes n'ont pas pu être lues
# e376af27
features-skinned-a-guide-cannot-be-read = Un guide n'a pas pu être lu
# 5123416b
features-skinned-a-curve-cannot-be-read = Une courbe n'a pas pu être lue
# 0bc22eb6
features-skinned-the-surface-does-not-build = La surface n'a pas pu être construite
# 30014048
features-skinned-does-not-build = n'a pas pu être construit
# 5105ce91
features-skinned-the-surface-makes-no-face-between = Aucune surface n'a pu être créée entre ces courbes
# 5483a0c2
features-skinned-these-curves-make-no-surface = Aucune surface n'a pu être créée à partir de ces courbes
# 755749e0
features-skinned-too-few-profiles = trop peu de profils
# e8c632a4
features-skinned-a-loft-needs-two-or-more = Un lissage a besoin d'au moins deux sections. Ces courbes sont toutes jointes bout à bout.
# 194c8dc9
features-skinned-too-few-curves = trop peu de courbes
# ee3ae277
features-skinned-a-boundary-surface-takes-two-or = Sélectionnez au moins deux courbes pour une surface frontière
# 9d8a64ef
features-skinned-these-curves-run-on-from-one = Ces courbes n'en forment qu'une seule. Sélectionnez une autre courbe en face.
# 977833aa
features-skinned-curves-that-touch-at-a-corner = {"."} Les courbes qui se touchent à un coin sont séparées. Cliquez sur un lien en surbrillance pour les joindre.
# 19a77569
features-skinned-each-open-curve-must-cross-every = Chaque courbe ouverte doit croiser chaque courbe fermée. L'une d'elles ne le fait pas.
# 52721a93
features-skinned-closed-curves = courbes fermées
# d5037d1c
features-skinned-a-closed-curve-goes-with-closed = Les courbes fermées doivent toutes être dans une même direction, avec des courbes ouvertes en travers
# 110fb967
features-skinned-direction-1 = Direction 1
# d9240c5c
features-skinned-direction-2 = Direction 2
# fa44b664
features-skinned-do-not-meet = ne se rejoignent pas
# 85ab9dc3
features-skinned-word-s-word2-curve-and-y = La { $word2 ->
    [first] première
   *[last] dernière
} courbe de la { LOWER_FIRST($word) } et la { $y2 ->
    [first] première
   *[last] dernière
} courbe de la { LOWER_FIRST($y) } ne se rejoignent pas : { $d } mm d'écart{ $corner_hint }
# 2041a158
features-skinned-the-first-and-last-curves-of = La première et la dernière courbe de chaque direction doivent se rejoindre tout autour{ $corner_hint }
