### ui/tool-bind.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c4061b60
ui-tool-bind-hole = Perçage
# e9463dcc
ui-tool-bind-place = Position
# 302a5828
ui-tool-bind-instance-i-j = Occurrence ({ $i }, { $j })
# bc98c76e
ui-tool-bind-instance-i = Occurrence { $i }
# 08e206d5
ui-tool-bind-the-sketch-changed-and-this-region = L'esquisse a changé et cette région n'existe plus. Modifiez une cote pour la retrouver, ou sélectionnez une autre région.
# 9974ac58
ui-tool-bind-an-earlier-feature-changed-and-the = Ce profil n'existe plus, car une fonction antérieure a changé. Sélectionnez un autre profil pour le remplacer, ou retirez-le.
# 64e8facd
ui-tool-bind-sketches-changed-and-one-of-its = { $sketches } a changé et l'une de { $several ->
    [one] ses
    *[other] leurs
} régions n'existe plus. Modifiez une cote pour la retrouver, ou sélectionnez une autre région.
# 556d85ac
ui-tool-bind-sketches-changed-and-n-of-whose = { $sketches } a changé et { $n } de { $several ->
    [one] ses
    *[other] leurs
} régions n'existent plus. Modifiez une cote pour les retrouver, ou sélectionnez d'autres régions.
# 6bd744c7
ui-tool-bind-the-model-before-this-feature-changed = Cette arête n'existe plus, car une fonction antérieure a changé. Elle sera retirée à la prochaine reconstruction.
# 8d8a162d
ui-tool-bind-piece = Morceau
# cecc44f6
ui-tool-bind-no-piece-there-now-the-bodies = Ce morceau n'existe plus, car les corps dans lesquels il était coupé ont changé. Cliquez sur × pour le retirer.
# 30782614
ui-tool-bind-the-result-name-made-that-click = Cet élément a été créé par cette fonction : { LOWER($result_name) }. Sélectionnez un corps qui existait avant elle.
# 9c4dc582
ui-tool-bind-merges-into = fusionne
# 577aeee7
ui-tool-bind-cuts = coupe
# 1379b4a6
ui-tool-bind-label-is-a-surface-it-does = { $label } est une surface. Cet outil { $does } uniquement des solides.
# ad2b50fd
ui-tool-bind-label-is-a-solid-thicken-takes = { $label } est un solide. Sélectionnez des surfaces à épaissir.
# 5c58ec17
ui-tool-bind-name-its-open-edges = { $name } : ses arêtes ouvertes
# 0793b06d
ui-tool-bind-piece-of-b = Morceau de { $b }
# f478fd72
ui-tool-bind-a-piece = Un morceau
# 37212ceb
ui-tool-bind-carries-on-along-n-tangent-edge = Se prolonge sur { $n } { $n ->
    [one] arête tangente
   *[other] arêtes tangentes
}
# 3f7d495c
ui-tool-bind-how-many = le nombre
# 8452bcc9
ui-tool-bind-a-radius-negative-chamfer = un rayon (négatif : chanfrein)
# 13a484ce
ui-tool-bind-xs-factor = le facteur de X
# a6c3d7b3
ui-tool-bind-a-factor = un facteur
# 4a0e10c9
ui-tool-bind-fillet-instead = Congé à la place
# 0da8f80c
ui-tool-bind-drag-out = Glisser vers l'extérieur / −
# 14d9405d
ui-tool-bind-lean-the-first-face = Incliner la première face
# 442e96ec
ui-tool-bind-drag = Glisser
# d0639bb5
ui-tool-bind-inward-outward = Vers l'intérieur / l'extérieur
# 67f9d6a5
ui-tool-bind-chamfer-instead = Chanfrein à la place
# d775cced
ui-tool-bind-drag-in = Glisser vers l'intérieur / −
# 504bc71e
ui-tool-bind-side-1-side-2 = Côté 1 / Côté 2
# e15e4388
ui-tool-bind-either-way = Dans un sens ou l'autre
# e03bfa8b
ui-tool-bind-how-far = Jusqu'où
# 8ddab050
ui-tool-bind-how-long = Quelle longueur
# 7d2ab88c
ui-tool-bind-type-y = Saisir ΔY
# 6d13aef4
ui-tool-bind-type-z = Saisir ΔZ
# 5d42a495
ui-tool-bind-type-x = Saisir ΔX
# 9627d8e3
ui-tool-bind-next-value = Valeur suivante
# 90ddf196
ui-tool-bind-tab = Tab
# 233a0de7
ui-tool-bind-type-the-distance = Saisir la distance
# 142befb3
ui-tool-bind-type-the-angle = Saisir l'angle
# ec9d957e
ui-tool-bind-hole-is-simple-counterbore-countersink-or = hole vaut simple, counterbore, countersink ou tapped
# 6fdca0af
ui-tool-bind-fit-is-close-normal-or-loose = fit vaut close, normal ou loose
# 2798c080
ui-tool-bind-how-is-translate-along-point-to = how vaut translate, along, point_to_point ou rotate
# fd0e528c
ui-tool-bind-about-is-x-y-z-or = about vaut x, y, z ou axis
# 7e1a04b5
ui-tool-bind-orientation-is-plane-or-world = orientation vaut plane ou world
# 04fd6df7
ui-tool-bind-pivot-is-bbox-median-active-or = pivot vaut bbox, median, active ou origin
# 2ad3796b
ui-tool-bind-scale-about-is-bbox-median-active = scale_about vaut bbox, median, active, centroid, origin ou point
# 3b021eb9
ui-tool-bind-operation-is-add-subtract-or-common = operation vaut add, subtract ou common
# 514e600c
ui-tool-bind-w-is-no-way-to-place = { $w } n'est pas une façon de placer un plan
# 964817d0
ui-tool-bind-size-x-pitch-thread-cosmetic-not = Filetage { $size }x{ $pitch }, cosmétique uniquement (non modélisé)
# 9c644e7a
ui-tool-bind-open-or-in-no-one-plane = Ces courbes ne sont pas fermées ou ne sont pas dans un même plan, le résultat est donc une surface
# 0ce2c6b1
ui-tool-bind-closes-a-volume-a-solid = Enferme un volume, le résultat est donc un solide
# b1604a86
ui-tool-bind-closes-a-volume-solid-makes-it = Enferme un volume · Choisissez Solide pour créer un solide
# 89874f4e
ui-tool-bind-open-open-edge-else-not-met = Non fermé. { $open } { $open ->
    [one] arête ne rejoint pas
    *[other] arêtes ne rejoignent pas
} une autre surface, en rouge dans la vue.
# 786c122d
ui-tool-bind-change-a-dimension-to-bring-the = Cette région n'existe plus. Modifiez une cote pour la retrouver, sélectionnez une autre région, ou retirez-la.
# 6992553d
ui-tool-bind-click-another-profile-to-replace-the = Sélectionnez un autre profil pour remplacer celui qui manque, ou retirez-le
# f74e7669
ui-tool-bind-click-other-profiles-to-replace-the = Sélectionnez d'autres profils pour remplacer ceux qui manquent, ou retirez-les
# 16e38f11
ui-tool-bind-click-another-curve-or-tab-for = Sélectionnez une autre courbe, ou Tab pour l'autre direction
# fc4a9456
ui-tool-bind-click-the-regions-to-revolve = Sélectionnez les régions à faire tourner
# 9e7af375
ui-tool-bind-click-the-regions-to-sweep = Sélectionnez les régions à balayer
# fbc26cda
ui-tool-bind-click-the-regions-to-extrude = Sélectionnez les régions à extruder
# c14844d9
ui-tool-bind-holes-go-at-one-sketchs-points = Les perçages doivent tous être aux points d'une même esquisse ou sur une même face. Retirez les autres.
# b88de2d1
ui-tool-bind-a-word = { $vowel ->
    [yes] la valeur « { LOWER($word) } »
   *[no] la valeur « { LOWER($word) } »
}
# 967e0d1a
ui-tool-bind-set-this-end-to-tangent-or = Mettez cette extrémité en Tangence ou Courbure pour utiliser la tension
# 4df69994
ui-tool-bind-tension-needs-the-edge-of-a = La tension ne fonctionne qu'au bord d'une face, réglé sur Tangence ou Courbure
# cedd9c03
ui-tool-bind-tension-works-with-curves-in-one = La tension ne fonctionne qu'avec des courbes dans une seule direction
# 6b9d709f
ui-tool-bind-tension-works-between-separate-edges = La tension ne fonctionne qu'entre des arêtes séparées
