### features/shell.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d5435770
features-shell-no-faces = aucune face
# e75f6113
features-shell-missing-geometry = géométrie manquante
# e00c2267
features-shell-something-it-was-given-is-gone = Une face ou une arête sélectionnée n'existe plus.
# 30014048
features-shell-does-not-build = n'a pas pu être construit
# 88b25116
features-shell-no-thickness = aucune épaisseur
# 21f3b5cd
features-shell-a-shell-needs-a-thickness = Une coque nécessite une épaisseur
# d8d2ea60
features-shell-pick-the-faces-to-open = Sélectionnez les faces à ouvrir
# d433effb
features-shell-a-shell = Une coque
# 43c0be78
features-shell-not-a-solid = pas un solide
# c427a256
features-shell-shell-works-on-a-solid-body = Coque ne fonctionne que sur un corps volumique
# 67df7d72
features-shell-does-not-fit = ne tient pas
# 54abd87d
features-shell-walls-fmt-mm-thick-do-not = Des parois de { $fmt } mm d'épaisseur ne tiennent pas dans ce corps
# 4214e9a7
features-shell-the-geometry-would-not-build = la géométrie n'a pas pu être construite
# ed4d64e5
features-shell-shell-could-not-make-walls-fmt = Coque n'a pas pu créer des parois de { $fmt } mm à partir des faces de forme libre de ce corps, car leurs décalages ne se rejoignent pas
# ca97181c
features-shell-the-walls-do-not-fit-in = Les parois ne tiennent pas dans ce corps
# 2dd64a69
features-shell-no-angle = aucun angle
# 8d3d4266
features-shell-its-angle-is-not-a-number = L'angle n'est pas un nombre. Vérifiez les variables utilisées.
# 26f72338
features-shell-a-draft-needs-an-angle = Une dépouille nécessite un angle
# b4e1b307
features-shell-too-small = trop petit
# a6d83b5a
features-shell-a-draft-under-0-0058-leaves = La dépouille doit être d'au moins 0,0058°. Une valeur plus petite ne changerait pas les faces.
# da0c12f8
features-shell-too-steep = trop fort
# 5a75d107
features-shell-a-draft-angle-is-less-than = L'angle de dépouille doit être inférieur à 89°
# 73fb558d
features-shell-pick-the-faces-to-draft = Sélectionnez les faces à dépouiller
# efa1ce84
features-shell-a-draft = Une dépouille
# f33a7c39
features-shell-draft-works-on-a-solid-body = Dépouille ne fonctionne que sur un corps volumique
# 8be8d8d9
features-shell-neutral-drafted = face neutre sélectionnée
# 5524d000
features-shell-the-neutral-planes-face-is-not = La face du plan neutre elle-même ne peut pas recevoir de dépouille
# 0bdb6d8f
features-shell-does-not-draft = dépouille impossible
# 9cf35a51
features-shell-a-face-that-comes-to-a = Une face qui se termine en pointe loin du plan neutre, comme la pointe d'un cône, ne peut pas recevoir de dépouille
# b8accf57
features-shell-the-draft-could-not-be-built = La dépouille n'a pas pu être construite
# 206fa4c5
features-shell-a-face-cannot-be-drafted-about = Une face ne peut pas recevoir de dépouille par rapport à ce plan neutre. Elle est parallèle au plan, ou l'angle est trop fort.
# 52d56702
features-shell-these-faces-do-not-draft-a = La dépouille de ces faces n'a pas pu être créée. Une face est parallèle au plan neutre, ou l'angle est trop fort.
# 6cf6010a
features-shell-the-face-it-opens = Une face sélectionnée
# 6cf6010a
features-shell-the-face-it-drafts = Une face sélectionnée
# ce635c4e
features-shell-shell = la coque
# 29149f18
features-shell-shell-could-not-make-walls-tight = Coque n'a pas pu créer des parois de { $thickness } mm. { $count ->
    [one] { $count } face est trop courbée
    *[other] { $count } faces sont trop courbées
}, avec un rayon minimal de { $radius } mm. Les parois doivent être plus minces que cela.
# fc519e35
features-shell-not-outward = les parois doivent aller vers l'intérieur
# 4be42733
features-shell-faces-kept-solid-need-walls-inward = Pour garder des faces pleines, les parois doivent aller vers l'intérieur
# 2b33f4c9
features-shell-the-face-it-keeps-solid = La face gardée pleine
# e22f8ce5
features-shell-the-face-the-walls-follow = La face que suivent les parois
# 8454a33a
features-shell-on-another-body-than-the = Cette face est sur un autre corps que les faces ouvertes
# d3f7f81f
features-shell-it-is-picked-in-another-box = Cette face est aussi sélectionnée dans une autre case. Sélectionnez chaque face dans une seule case.
# 8c49b651
features-shell-the-faces-round-what-stays-solid = Les parois ne peuvent pas passer sous les faces gardées pleines. Les faces environnantes ne peuvent pas être prolongées pour les couvrir.
# c43423ce
features-shell-a-face-it-opens-is-grown = Une face ouverte est touchée par les faces gardées pleines. Ouvrez une autre face.
# 1b6979bc
features-shell-the-walls-do-not-make-one = Les parois sous les faces gardées pleines ne forment pas un seul solide
