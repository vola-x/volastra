### ui/pdm-interfaces.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 3a642d39
ui-pdm-interfaces-add-part-first = Ajoutez d'abord { $part } à { -pdm }. Cette pièce en utilise { $item }.
# 93d8f4fb
ui-pdm-interfaces-commit-part-first = La version de { $item } utilisée par cette pièce n'est dans aucune version de { $part }. Mettez { $item } à jour dans cette pièce, ou validez d'abord { $part }.
# d84a5c25
ui-pdm-interfaces-it-changed-commit-again = La pièce a changé pendant son envoi. Validez-la à nouveau.
# 2f0641b0
ui-pdm-interfaces-uses-items = utilise { $items }
# d4b9888c
ui-pdm-interfaces-item-changed-since = { $item } (v{ $number }, modifié depuis)
# 5efa4cb2
ui-pdm-interfaces-must-be-updated = sa copie de { $items } doit être mise à jour
# 41a5a063
ui-pdm-interfaces-update-items-in-title = Mettre à jour { $items } dans { $title }
# e9018a2d
ui-pdm-interfaces-has-changed-since = { $part } a changé depuis. Modifiez { $title } dans un assemblage avec { $part }, cliquez sur Mettre à jour, puis validez.
# 5ebce9a6
ui-pdm-interfaces-no-longer-offers = { $part } n'a plus { $items } dans son interface. Ajoutez-le à nouveau et validez { $part }, ou rompez le lien dans { $title } et validez celui-ci.
# 58b88cd2
ui-pdm-interfaces-interface-used-by = interface utilisée par { $title }
# 1b85bf62
ui-pdm-interfaces-n-released-parts-use-the-old = { $n ->
    [one] { $n } pièce publiée utilise l'ancienne interface
    *[other] { $n } pièces publiées utilisent l'ancienne interface
}
# 3172d150
ui-pdm-interfaces-parts-use-the-old-interface = { $n ->
    [one] { $n } pièce publiée utilise l'ancienne interface de { $part }
   *[other] { $n } pièces publiées utilisent l'ancienne interface de { $part }
}
# a932fa62
ui-pdm-interfaces-update-and-release-them-too = { $n ->
    [one] La pièce ne correspond peut-être plus à { $part }. Si elle doit correspondre, mettez-la à jour et publiez-la aussi.
    *[other] Les pièces ne correspondent peut-être plus à { $part }. Si elles doivent correspondre, mettez-les à jour et publiez-les aussi.
}
# b276eb4e
ui-pdm-interfaces-part-at-revision = { $title } { $revision }
# 778802a2
ui-pdm-interfaces-n-parts-in-other-projects = { $n ->
    [one] { $n } pièce dans un projet dont vous n'êtes pas membre
   *[other] { $n } pièces dans des projets dont vous n'êtes pas membre
}
