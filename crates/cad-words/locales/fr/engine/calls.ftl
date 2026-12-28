### engine/calls.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 64b5cfee
engine-calls-it-needs-its-id-type-one = Tapez une valeur pour { $id }
# 56ff59d2
engine-calls-tool-has-no-input = { $count ->
    [0] { $tool } n'a pas d'entrée appelée { $id }. Cet outil n'a pas d'entrées.
    *[other] { $tool } n'a pas d'entrée appelée { $id }. Utilisez l'une de celles-ci : { $ids }.
}
# 0a6a389e
engine-calls-tool-has-no-number = { $count ->
    [0] { $tool } n'a pas de nombre appelé { $id }. Cet outil n'a pas de nombres.
    *[other] { $tool } n'a pas de nombre appelé { $id }. Utilisez l'un de ceux-ci : { $ids }.
}
# dcf486b1
engine-calls-tool-has-no-option = { $count ->
    [0] { $tool } n'a pas d'option appelée { $id }. Cet outil n'a pas d'options.
    *[other] { $tool } n'a pas d'option appelée { $id }. Utilisez l'une de celles-ci : { $ids }.
}
# 092cd3a9
engine-calls-tool-option-takes = { $id } de { $tool } ne peut pas être { $value }. Utilisez l'un de ceux-ci : { $ids }.
# a86ef25c
engine-calls-pick-the-surfaces-to-knit = Sélectionnez les surfaces à coudre
# 79ac71b5
engine-calls-there-are-no-bodies-to-delete = Il n'y a aucun corps à supprimer
# 5c5abce3
engine-calls-pick-the-bodies-to-delete = Sélectionnez les corps à supprimer
# af40bff2
engine-calls-there-is-no-solid-to-shell = Il n'y a aucun solide à évider
# 9c91eab3
engine-calls-to-open = à ouvrir
# e68e8c30
engine-calls-to-keep-solid = à garder pleines
# f725d3d1
engine-calls-for-the-walls-to-follow = que les parois doivent suivre
# ab8717e6
engine-calls-pick-faces-of-the-body-it-opens = Sélectionnez des faces du corps à évider
# 1e190280
engine-calls-there-is-no-solid-to-draft = Il n'y a aucun solide à dépouiller
# 06eac4a7
engine-calls-to-draft = à dépouiller
# 0ab6219f
engine-calls-pick-the-neutral-plane = Sélectionnez le plan neutre
# 9a62fc8d
engine-calls-for-the-neutral-plane = pour le plan neutre
# 3c25eda3
engine-calls-there-are-no-bodies-to-combine = Il n'y a aucun corps à combiner
# ad0aee52
engine-calls-pick-the-main-body = Sélectionnez le corps principal
# 78ad5899
engine-calls-there-is-nothing-to-mirror = Il n'y a rien à refléter par symétrie
# 3ae9e2b0
engine-calls-pick-the-plane-to-mirror-about = Sélectionnez le plan de symétrie
# a813eef7
engine-calls-there-is-nothing-to-copy = Il n'y a rien à copier
# 050991d3
engine-calls-pick-the-direction = Sélectionnez la direction
# 7b503fe2
engine-calls-pick-direction-2 = Sélectionnez la direction 2
# 5e1f672e
engine-calls-pick-the-axis = Sélectionnez l'axe
# 023445e3
engine-calls-there-are-no-bodies-to-move = Il n'y a aucun corps à déplacer
# 2eab6aff
engine-calls-the-faces-and-edges-to-move = les faces et les arêtes à déplacer
# b5422ad3
engine-calls-pick-the-bodies-to-move-or = Sélectionnez les corps à déplacer ou à copier
# d563cc11
engine-calls-pick-what-it-moves-along-an = Sélectionnez une arête, un axe ou un plan pour la direction du déplacement
# 2ed03a82
engine-calls-pick-the-point-it-moves-from = Sélectionnez le point de départ du déplacement
# c844e134
engine-calls-pick-the-point-it-moves-to = Sélectionnez le point d'arrivée du déplacement
# 827973c6
engine-calls-pick-faces-and-edges-of-one = Sélectionnez les faces et les arêtes d'un seul corps
# 7c3a1a2d
engine-calls-pick-what = Sélectionnez { $what }
# 0db22d46
engine-calls-there-are-no-bodies-to-scale = Il n'y a aucun corps à mettre à l'échelle
# 34a82480
engine-calls-the-faces-and-edges-to-scale = les faces et les arêtes à mettre à l'échelle
# 857af4b5
engine-calls-pick-the-bodies-to-scale = Sélectionnez les corps à mettre à l'échelle
# 4838668e
engine-calls-pick-the-point-it-scales-about = Sélectionnez le point autour duquel mettre à l'échelle
# a3680015
engine-calls-pick-the-profile-to-extrude = Sélectionnez le profil à extruder
# e883533e
engine-calls-pick-the-plane-it-starts-on = Sélectionnez le plan de départ
# 01b92ff3
engine-calls-pick-the-vertex-it-ends-at = Sélectionnez le sommet de fin
# c5f967bd
engine-calls-pick-the-face-it-ends-at = Sélectionnez la face de fin
# dde6a92c
engine-calls-pick-the-body-it-ends-at = Sélectionnez le corps de fin
# 5694a790
engine-calls-pick-the-profile-to-turn = Sélectionnez le profil de la révolution
# 383ac748
engine-calls-pick-the-axis-to-turn-about = Sélectionnez l'axe de révolution
# b39b3418
engine-calls-pick-the-profile-to-sweep = Sélectionnez le profil à balayer
# 29bdfc6c
engine-calls-no-solid-body-is-under-the = Aucun corps volumique sous les perçages
# 5fec6713
engine-calls-size-is-not-an-iso-metric = { $size } n'est pas une taille métrique ISO
# ef98b651
engine-calls-click-on-the-face-where-each = Cliquez sur une face pour placer chaque perçage
# 0c69caa8
engine-calls-pick-the-face-the-holes-go = Sélectionnez la face pour les perçages
# 53f89aa4
engine-calls-the-holes-go-on = qui reçoivent les perçages
# 85e38313
engine-calls-holes-go-on-a-flat-face = Sélectionnez une face plane pour les perçages
# b1a0ad2b
engine-calls-there-is-no-solid-to-chamfer = Il n'y a aucun solide à chanfreiner
# 74c78a19
engine-calls-there-is-no-solid-to-round = Il n'y a aucun solide à arrondir
# 6858cf11
engine-calls-it-chamfers-no-edges-pick-some = Sélectionnez des arêtes à chanfreiner
# 5b84ee42
engine-calls-it-rounds-no-edges-pick-some = Sélectionnez des arêtes à arrondir
# ae271579
engine-calls-the-part-has-nothing-built-yet = La pièce ne contient encore aucune géométrie
# 13f423c8
engine-calls-its-param-cannot-follow-a-variable = { $param } ne peut pas utiliser une variable. Tapez un nombre.
