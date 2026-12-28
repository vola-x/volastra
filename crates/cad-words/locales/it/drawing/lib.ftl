### drawing/lib.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ebfbe221
drawing-lib-a-value-needs-a-name = { $value ->
    [folder] Una cartella richiede un nome
    [sheet] Un foglio richiede un nome
    [view] Una vista richiede un nome
    [block] Un blocco richiede un nome
    [field] Un campo richiede un nome
   *[style] Uno stile richiede un nome
}
# cafe93d9
drawing-lib-there-is-already-a-kind-called = { $kind ->
    [folder] Esiste già una cartella chiamata { $name }
   *[other] Esiste già uno { $kind } chiamato { $name }
}
# 70d09fc2
drawing-lib-no-kind-called-name = Non esiste: { $kind } { $name }
# 658d4fb4
drawing-lib-it-is-gone = Questo elemento non esiste più
