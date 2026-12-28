### ui/palette.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 162bc8b4
ui-palette-items-in-imbrex = Elementi in { -pdm }
# 95816226
ui-palette-opens-a-version-the-item = ↵ apre · ⌥↵ apre una versione · ⌘↵ mostra l'elemento
# b269dc4e
ui-palette-commands = Comandi
# 402bd6bf
ui-palette-open-title-s-item-page = Apri la pagina dell'elemento { $title }
# cb552d37
ui-palette-nothing-here-is-called-text = Nessun risultato per “{ $text }”
# f37cf202
ui-palette-type-a-command = Digita un comando
# ffc62a5d
ui-palette-search-all-of-org-in-the = Cerca in tutta { $org } nella scheda { -pdm }
# 5301ad2c
ui-palette-n-commands = { $commands ->
    [one] { $commands } comando
   *[other] { $commands } comandi
}
# d6887ef4
ui-palette-n-items-n-commands = { $items ->
    [one] { $items } elemento
   *[other] { $items } elementi
} · { $commands ->
    [one] { $commands } comando
   *[other] { $commands } comandi
}
