### drawing/lib.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ebfbe221
drawing-lib-a-value-needs-a-name = { $value ->
    [folder] Indiquez un nom de dossier
    [sheet] Indiquez un nom de feuille
    [view] Indiquez un nom de vue
    [block] Indiquez un nom de bloc
    [field] Indiquez un nom de champ
   *[style] Indiquez un nom de style
}
# cafe93d9
drawing-lib-there-is-already-a-kind-called = { $kind ->
    [folder] Un dossier nommé { $name } existe déjà
    [sheet] Une feuille nommée { $name } existe déjà
    [view] Une vue nommée { $name } existe déjà
    [block] Un bloc nommé { $name } existe déjà
    [field] Un champ nommé { $name } existe déjà
    [style] Un style nommé { $name } existe déjà
   *[other] Le nom { $name } est déjà utilisé ({ $kind })
}
# 70d09fc2
drawing-lib-no-kind-called-name = Introuvable : { $kind } { $name }
# 658d4fb4
drawing-lib-it-is-gone = Cet élément n'existe plus
