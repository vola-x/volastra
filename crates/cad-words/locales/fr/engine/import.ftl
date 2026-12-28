### engine/import.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# e1002daf
engine-import-choose-a-file-first = Choisissez d'abord un fichier
# 09b34965
engine-import-path-is-not-there-any-more = { $path } n'existe plus
# ee95bf39
engine-import-path-is-over-2-gb = { $path } dépasse 2 Go, la taille maximale d'un fichier importable. Exportez-le à nouveau avec moins de corps, ou en plusieurs fichiers.
# f2484d06
engine-import-a-reference-is-gone = une référence n'existe plus
# e0b1cbf6
engine-import-references-are-gone = des références n'existent plus
# 4d032c57
engine-import-a-body-it-deletes-is-gone = un corps à supprimer n'existe plus
# 878f3950
engine-import-listed-are-gone = { $count ->
    [one] { $listed } n'existe plus. Aucune fonction antérieure ne crée cet élément.
    *[other] { $listed } n'existent plus. Aucune fonction antérieure ne les crée.
}
# 34a15bcd
engine-import-its-body-was-deleted = son corps a été supprimé
# 9ad4d7da
engine-import-it-builds-on-b-which-by = Cette fonction utilise { $body }, que { $feature } supprime plus haut dans l'arbre.
# 1518685f
engine-import-its-body-is-gone = son corps n'existe plus
# ff35d030
engine-import-its-edges-were-on-key-gone = Les arêtes utilisées étaient sur { $key }, qui n'est plus dans le fichier mis à jour. Modifiez la fonction et sélectionnez-les à nouveau.
# 24c77e89
engine-import-it-was-built-on-key-gone = Cette fonction utilise { $key }, qui n'est plus dans le fichier mis à jour. Modifiez-la et sélectionnez un autre élément.
# a436f4db
engine-import-its-body-was-unticked = son corps a été décoché
# c9de1980
engine-import-its-edges-were-on-key-unticked = Les arêtes utilisées étaient sur { $key }, qui est maintenant décoché dans { $maker }.
# d05cdce6
engine-import-it-was-built-on-key-unticked = Cette fonction utilise { $key }, qui est maintenant décoché dans { $maker }.
# 18b15615
engine-import-its-what-on-body-was-not = Une géométrie utilisée sur { $body } ({ $what }) est introuvable dans le fichier mis à jour ({ $reason }). Modifiez la fonction et sélectionnez-la à nouveau.
# a338366b
engine-import-its-what-on-body-was-not-sketch = Une géométrie utilisée sur { $body } ({ $what }) est introuvable dans le fichier mis à jour ({ $reason }). Modifiez l'esquisse et sélectionnez-la à nouveau.
# ed1f7c5d
engine-import-faces-on = { $n ->
    [one] { $n } face
   *[other] { $n } faces
} sur { $bodies }
# c67559a8
engine-import-edges-on = { $n ->
    [one] { $n } arête
   *[other] { $n } arêtes
} sur { $bodies }
# 12bd07aa
engine-import-vertices-on = { $n ->
    [one] { $n } sommet
   *[other] { $n } sommets
} sur { $bodies }
# eb46875d
engine-import-count-of-its-references-were-not = { $count } références sont introuvables dans le fichier mis à jour ({ $listed }). Modifiez la fonction et sélectionnez-les à nouveau.
# 1bdf4fd6
engine-import-count-of-its-references-were-not-sketch = { $count } références sont introuvables dans le fichier mis à jour ({ $listed }). Modifiez l'esquisse et sélectionnez-les à nouveau.
# 2008e76d
engine-import-pick-the-file-to-import = Choisissez le fichier à importer
# 71d1f65a
engine-import-that-is-not-an-import = Ce n'est pas un Import
# 67bdf46e
engine-import-label-cannot-become-another-feature-make = { $label } ne peut pas devenir une autre fonction. Créez-en plutôt une nouvelle.
# e174bc7c
engine-import-path-is-not-in-dir-any = { $path } n'est plus dans { $dir }
# 29a01d3d
engine-import-key-is-not-in-the-file = { $key } n'est plus dans le fichier
# 8b83e705
engine-import-the-kind-could-not-be-measured = impossible de mesurer { $kind ->
    [edge] l'arête
    [vertex] le sommet
   *[face] la face
}
# 418c11e8
engine-import-key-could-not-be-read = impossible de lire { $key }
