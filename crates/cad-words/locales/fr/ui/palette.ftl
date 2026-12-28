### ui/palette.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 162bc8b4
ui-palette-items-in-imbrex = Éléments dans { -pdm }
# 95816226
ui-palette-opens-a-version-the-item = ↵ ouvre · ⌥↵ ouvre une version · ⌘↵ affiche l'élément
# b269dc4e
ui-palette-commands = Commandes
# 402bd6bf
ui-palette-open-title-s-item-page = Ouvrir la page de l'élément { $title }
# cb552d37
ui-palette-nothing-here-is-called-text = Aucun résultat pour « { $text } »
# f37cf202
ui-palette-type-a-command = Saisissez une commande
# ffc62a5d
ui-palette-search-all-of-org-in-the = Rechercher dans tout { $org } dans l'onglet { -pdm }
# 5301ad2c
ui-palette-n-commands = { $commands ->
    [one] { $commands } commande
   *[other] { $commands } commandes
}
# d6887ef4
ui-palette-n-items-n-commands = { $items ->
    [one] { $items } élément
   *[other] { $items } éléments
} · { $commands ->
    [one] { $commands } commande
   *[other] { $commands } commandes
}
