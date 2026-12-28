### core/materials.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d16ae2a5
core-materials-a-value-needs-a-name = { $value ->
    [material] Un matériau
    [finish] Une finition
   *[category] Une catégorie
} doit avoir un nom
# 189c7e51
core-materials-value-is-built-in-it-can = { $value } est intégré. Vous pouvez le modifier, mais pas le renommer.
# 59a7bb37
core-materials-value-is-built-in-it-can-2 = { $value } est intégré. Vous pouvez le modifier, mais pas le supprimer.
# f4e81788
core-materials-there-is-already-a-kind-called = Il existe déjà { $kind ->
    [material] un matériau
    [finish] une finition
   *[category] une catégorie
} du nom de { $name }
# e921ee85
core-materials-no-kind-called-name = { $kind ->
    [material] Il n'y a pas de matériau appelé
    [finish] Il n'y a pas de finition appelée
    *[category] Il n'y a pas de catégorie appelée
} { $name }
# d21b1486
core-materials-no-category-value = Il n'y a pas de catégorie appelée { $value }
# b30d7850
core-materials-there-is-already-a-category-called = Il y a déjà une catégorie appelée { $value }
# 5ca61023
core-materials-value-is-a-category-of-the = { $value } appartient à l'autre section
# 589c50fb
core-materials-value-cannot-go-inside-itself = Impossible de déplacer { $value } dans lui-même
# ef12529f
core-materials-category-is-a-category-of-of = { $category } est une catégorie de { $of ->
    [material] matériaux
   *[finish] finitions
}, et non de { $not ->
    [material] matériaux
   *[finish] finitions
}
# b6f90358
core-materials-a-bend-table-needs-a-name = Une table de pliage doit avoir un nom
# b639c2d4
core-materials-there-is-a-bend-table-called = Il y a déjà une table de pliage appelée { $name }
# 6750dbdf
core-materials-there-is-a-template-called-name = Il y a déjà un gabarit appelé { $name }
# dc937b59
core-materials-fixed-none = Aucun
# 848123d1
core-materials-fixed-raw = Brut
# 2d253d3e
core-materials-walls-and-infill = { $walls ->
    [one] { $walls } paroi
   *[other] { $walls } parois
}, remplissage { $infill } %
# 65b5af52
core-materials-percent-density = Densité { $percent } %
# 8a029384
core-materials-version-of = { $material }, { $version }
# d258bdcc
core-materials-the-library-has-a-kind-called = La bibliothèque contient déjà { $kind ->
    [finish] une finition
   *[material] un matériau
} du nom de { $name }. Renommez d'abord { $kind ->
    [finish] cette finition
   *[material] ce matériau
}.
# 946cf5f5
core-materials-category-metals = Métaux
# 774e3c9f
core-materials-category-ferrous = Ferreux
# 3453fb81
core-materials-category-non-ferrous = Non ferreux
# faee7507
core-materials-category-plastics = Plastiques
# b59c32d8
core-materials-category-woods = Bois
# 94b375d3
core-materials-category-foams = Mousses
# 6d0d264e
core-materials-category-composites = Composites
# 099c20a8
core-materials-category-stone = Pierre et plâtre
# f97e9da0
core-materials-category-other = Autres
# bae267f6
core-materials-category-printing = Impression 3D
# 9bcd4f6e
core-materials-category-aircraft = Modèles réduits d'avions
# 3da17d6f
core-materials-category-paints = Peintures
# f4b451c9
core-materials-category-platings = Revêtements métalliques
# 110cd5b8
core-materials-category-conversion = Anodisation et oxydes
