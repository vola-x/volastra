### ui/palette.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 162bc8b4
ui-palette-items-in-imbrex = Objekte in { -pdm }
# 95816226
ui-palette-opens-a-version-the-item = ↵ öffnet · ⌥↵ öffnet eine Version · ⌘↵ zeigt das Objekt
# b269dc4e
ui-palette-commands = Befehle
# 402bd6bf
ui-palette-open-title-s-item-page = Objektseite von { $title } öffnen
# cb552d37
ui-palette-nothing-here-is-called-text = Für „{ $text }“ wurde nichts gefunden
# f37cf202
ui-palette-type-a-command = Befehl eingeben
# ffc62a5d
ui-palette-search-all-of-org-in-the = Ganz { $org } im Tab { -pdm } durchsuchen
# 5301ad2c
ui-palette-n-commands = { $commands ->
    [one] { $commands } Befehl
   *[other] { $commands } Befehle
}
# d6887ef4
ui-palette-n-items-n-commands = { $items ->
    [one] { $items } Objekt
   *[other] { $items } Objekte
} · { $commands ->
    [one] { $commands } Befehl
   *[other] { $commands } Befehle
}
