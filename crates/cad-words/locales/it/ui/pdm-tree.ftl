### ui/pdm-tree.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 5832b077
ui-pdm-tree-label-is-what-is-being-committed = { $label } è l'elemento di cui stai eseguendo il commit, quindi non può essere escluso
# 3f02cdba
ui-pdm-tree-label-uses-new-which-is-not = { $label } usa { $new }, che non è ancora in { -pdm }, quindi va eseguito il commit anche di quello
# 576b3a4f
ui-pdm-tree-no-add-to-imbrex-is-open = La finestra Aggiungi a { -pdm } non è aperta
# 32efb6bf
ui-pdm-tree-wait-for-going-to-finish = Attendi la conclusione di { $going }
# 50ce1cc4
ui-pdm-tree-going-and-what-it-uses-are = { $going } e gli elementi che usa sono in fase di { $what ->
    [committed] commit
    *[added] aggiunta a { -pdm }
}. { $then ->
    [commit] Esegui il commit di
    *[add] Aggiungi
} { $name } al termine.
# fba9b270
ui-pdm-tree-show-progress = Mostra avanzamento
# 33d853b7
ui-pdm-tree-imbrex-is-offline = { -pdm } è offline
# 5f7668ed
ui-pdm-tree-vn-no-changes = v{ $n }, nessuna modifica
# c3ff845c
ui-pdm-tree-rev-label-as-it-is = Rev { $label }, non modificato
# 3dca99fd
ui-pdm-tree-vn-as-it-is = v{ $n }, non modificato
# 99f905fd
ui-pdm-tree-as-it-is = Non modificato
# eaa8d0ee
ui-pdm-tree-count-changes = { $count ->
    [one] { $count } modifica
   *[other] { $count } modifiche
}
# 28925565
ui-pdm-tree-saved-changes = modifiche salvate
# fcd62139
ui-pdm-tree-vn-changes = v{ $v } · { $changes }
# 3a81f2b9
ui-pdm-tree-new-version-changes = Nuova versione · { $changes }
# 5e589942
ui-pdm-tree-reading-what-changed-in-name = Verifica di ciò che è cambiato in { $name }. Attendi un momento.
# 8f487955
ui-pdm-tree-could-not-read-whether-name-changed = Impossibile verificare se { $name } è cambiato: { NO_STOP($why) }. Chiudi questa finestra ed esegui di nuovo il commit.
# 41fb4f6c
ui-pdm-tree-could-not-read-whether-name-offline = Impossibile verificare se { $name } è cambiato: { NO_STOP($why) }. Esegui il commit quando { -pdm } sarà di nuovo disponibile.
# 80ec8c65
ui-pdm-tree-nothing-to-commit-no-changes-since = Nessun commit da eseguire. Non ci sono modifiche dopo l'ultima versione.
# be9fac6e
ui-pdm-tree-label-cannot-be-found-on-this = { $label } non è stato trovato su questo computer. Individualo o eliminalo da { $user }, poi esegui l'aggiunta.
# ff5ab2eb
ui-pdm-tree-give-each-new-item-a-title = Digita un titolo per ogni nuovo elemento
# 7b03821d
ui-pdm-tree-make-body-of-part-its-own = { $title } usa { $body } di { $part } separatamente, quindi deve essere una parte a sé. Apri { $part } e scegli Ruolo › Parte a sé per { $body }.
# 99d3050f
ui-pdm-tree-give-each-configuration-its-own = Assegna a ogni configurazione un proprio numero di parte in { $titles }
# 9c4a3d4d
ui-pdm-tree-checking-the-part-numbers-with = Verifica dei numeri di parte con { -pdm }…
# e08ab371
ui-pdm-tree-a-and-b-are-both-given = { $a } e { $b } hanno lo stesso numero di parte, '{ $n }'. Ogni numero di parte deve essere unico.
# 0479bdb6
ui-pdm-tree-write-a-commit-message-each = Scrivi un messaggio di commit
# 13ac2afd
ui-pdm-tree-no-parts-configurations-need-a = Nessuna configurazione richiede un numero di parte
# 10ce9d4b
ui-pdm-tree-that-part-has-no-file = Quella parte non ha un file da aprire
# 7822257d
ui-pdm-tree-reading-the-drawings-models-done = Lettura dei modelli nel disegno: { $done } di { $all }
# de3d7268
ui-pdm-tree-checking-part-numbers-done-of = Verifica dei numeri di parte: { $done } di { $all }
# c261ae1f
ui-pdm-tree-select-an-item = Seleziona un elemento
# dd18e6f0
ui-pdm-tree-select-a-project = Seleziona un progetto
# b3f2b7bf
ui-pdm-tree-select-the-part-to-locate = Seleziona la parte da individuare
# 5ecc2937
ui-pdm-tree-label-is-found-already = { $label } è già stato trovato
# 5c3723a3
ui-pdm-tree-label-is-inside-a-sub-assembly = { $label } è in un sottoassieme. Apri quel sottoassieme e individualo lì.
# b447ef12
ui-pdm-tree-it-was-never-saved-to = Questo elemento non è mai stato salvato in un file
# f5aae739
ui-pdm-tree-it-could-not-be-opened = Impossibile aprire questo elemento
# 5cfcb6a8
ui-pdm-tree-count-items-were-committed = { $count ->
    [one] Commit di { $count } elemento eseguito.
   *[other] Commit di { $count } elementi eseguito.
}
# 8111c809
ui-pdm-tree-count-items-were-added = { $count ->
    [one] Aggiunto { $count } elemento.
   *[other] Aggiunti { $count } elementi.
}
# 333f8704
ui-pdm-tree-count-items-were-committed-and = { $count ->
    [one] Commit di { $count } elemento e aggiunta di { $added } eseguiti.
   *[other] Commit di { $count } elementi e aggiunta di { $added } eseguiti.
}
# e508c690
ui-pdm-tree-top-and-what-changed-in-it = Eseguito il commit di { $top } e degli elementi modificati che usa
# f6436229
ui-pdm-tree-top-and-its-models-were-added = { $top } e i suoi modelli sono stati aggiunti a { -pdm }
# 0d78811d
ui-pdm-tree-top-and-its-components-were-added = { $top } e i suoi componenti sono stati aggiunti a { -pdm }
