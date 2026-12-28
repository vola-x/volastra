### ui/file-views.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ed077f3d
ui-file-views-open = Apri
# 7060e824
ui-file-views-add-model = Aggiungi modello
# 8aa318eb
ui-file-views-insert = Inserisci
# ee867dc4
ui-file-views-locate = Individua
# c1c1009d
ui-file-views-update = Aggiorna
# 342ea0c2
ui-file-views-it-has-a-sketch-open-exit = Uno schizzo è ancora aperto. Esci dallo schizzo, poi salva, altrimenti le modifiche non salvate andranno perse.
# b3afd920
ui-file-views-your-changes-are-lost-if-you = Le tue modifiche andranno perse se non le salvi.
# 41064124
ui-file-views-names-which-it-uses-have-changes = { $n ->
    [one] Anche { $names }, usato qui, ha modifiche non salvate. Salva salverà anche queste.
    *[other] Anche { $names }, usati qui, hanno modifiche non salvate. Salva salverà anche queste.
}
# 3894e21d
ui-file-views-running-stop-running2-and-close = { $running }. { $several ->
    [yes] Interrompere tutto
    *[no] Interrompere
} e chiudere?
# dae07492
ui-file-views-closing-name-closes-its-terminal = Chiudendo { $name } si chiude il suo Terminal.
# c3c358ff
ui-file-views-closing-name-stops-running-what-is = La chiusura di { $name } { $several ->
    [yes] li interrompe
    *[no] lo interrompe
}. I risultati ottenuti finora andranno persi.
# 52f878ed
ui-file-views-esc = Esc
# 19a3a344
ui-file-views-stop-and-close = Interrompi e chiudi
# bb3c4e3b
ui-file-views-save-changes-to-name-before-closing = Salvare le modifiche a { $name } prima di chiudere?
# 1bb6a504
ui-file-views-r-closing-stops-it = { $r }. La chiusura { $several ->
    [yes] li interrompe
    *[no] lo interrompe
}.
# 20961bde
ui-file-views-dont-save = Non salvare
# 1509f561
ui-file-views-save = Salva
# e1814615
ui-file-views-in-its-terminal = {" "}nel suo Terminal
# 001c9847
ui-file-views-save-the-changed-part-too = Salvare anche la parte modificata?
# 289c2eb4
ui-file-views-save-the-changed-assembly-too = Salvare anche l'assieme modificato?
# 8901356c
ui-file-views-save-the-n-changed-parts-too = Salvare anche le { $n } parti modificate?
# 425f1ac8
ui-file-views-save-the-n-changed-files-too = Salvare anche i { $n } file modificati?
# c452bce2
ui-file-views-name-uses-assemblies-with-changes-not = { $name } usa { $sub ->
    [yes] { $n ->
    [one] un assieme
    *[other] parti e assiemi
}
    *[no] { $n ->
    [one] una parte
    *[other] parti
}
} con modifiche non salvate. Salva tutto per mantenere l'assieme com'è ora. Se salvi solo l'assieme, i suoi accoppiamenti useranno { $sub ->
    [yes] { $n ->
    [one] quel sottoassieme com'era
    *[other] le parti com'erano
}
    *[no] le parti com'erano
} all'ultimo salvataggio.
# c8c921d7
ui-file-views-assembly-only = Solo assieme
# d3c54e39
ui-file-views-save-all = Salva tutto
# b5d122f5
ui-file-views-closing-the-tab-stops-running-what = La chiusura della scheda { $several ->
    [yes] li interrompe
    *[no] lo interrompe
} e i risultati ottenuti finora andranno persi. I risultati completati restano con la parte. Usa Valuta › { $mode } per rivederli.
# 1320b017
ui-file-views-delete-label = Eliminare { $label }?
# b545dd16
ui-file-views-it-cant-be-undone = Questa azione non può essere annullata.
# e2d0a549
ui-file-views-delete = Elimina
# 95e15439
ui-file-views-replace = Sostituisci
# a4b76af5
ui-file-views-save-as = Salva con nome…
# 0366a26f
ui-file-views-delete-children = Elimina funzioni figlie
# c5d50770
ui-file-views-fails = Andrà in errore
# 27be4511
ui-file-views-turn-on-delete-children-to-choose = Attiva Elimina funzioni figlie per scegliere
# efabe68d
ui-file-views-sketches-stay-as-separate-rows-when = { $count ->
    [one] Se questa opzione è disattivata, { $sketches } resta una riga separata
    *[other] Se questa opzione è disattivata, { $sketches } restano righe separate
}
# b6c7bd27
ui-file-views-delete-absorbed-sketches = Elimina schizzi assorbiti
# 360c3ed9
ui-file-views-label-is-new-it-goes-with = { $label } non è mai stato salvato. Verrà scartato con tutto il suo contenuto.
# c0d7cdda
ui-file-views-label-goes-back-to-how-it = { $label } tornerà com'era quando l'hai aperto.
# 0fbdccbd
ui-file-views-discard-the-changes-to-label = Scartare le modifiche a { $label }?
# eb1a70e3
ui-file-views-discard = Scarta
# 9c7ddafe
ui-file-views-r-stop-it-or-them-and = { $r }. { $several ->
    [yes] Interrompere tutto
    *[no] Interrompere
} e uscire?
# 8fc8be9a
ui-file-views-save-changes-to-unsaved-before-quitting = Salvare le modifiche a { $unsaved } prima di uscire?
# 95f5d059
ui-file-views-save-changes-to-n-documents-before = Salvare le modifiche a { $n } documenti prima di uscire?
# cd113b6d
ui-file-views-save-your-changes-before-quitting = Salvare { $n } elementi non salvati prima di uscire?
# dc20b3d5
ui-file-views-library = Libreria
# 23e39291
ui-file-views-saving = Salvataggio…
# 6c05a8d8
ui-file-views-the-engine-is-not-running-so = Il motore non è in esecuzione, quindi ora non si può salvare nulla. Potrai recuperare l'ultimo salvataggio automatico quando riaprirai { -app }.
# c5ba2322
ui-file-views-quitting-stops-what-runs-what-is = Uscendo si interrompe tutto ciò che è in esecuzione. I risultati ottenuti finora andranno persi.
# 8f6ea93f
ui-file-views-r-quitting-stops-it-or-them = { $r }. L'uscita { $several ->
    [yes] li interrompe
    *[no] lo interrompe
}.
# 9acd68dc
ui-file-views-stop-and-quit = Interrompi ed esci
# 35c5fe43
ui-file-views-not-saved-yet = Non ancora salvato
# cba79b91
ui-file-views-autosaved-now = salvataggio automatico { $now }
# 124bfabd
ui-file-views-recover-label = Recuperare { $label }?
# 2a90c9b2
ui-file-views-recover-n-documents = Recuperare { $n } documenti?
# 7cde889a
ui-file-views-volastra-stopped-before-this-work-was = { -app } si è interrotto prima che questo lavoro fosse salvato. Questo è l'ultimo salvataggio automatico. Salvalo per conservarlo.
# ccb4c324
ui-file-views-not-now = Non ora
# 0c5327fd
ui-file-views-recover = Recupera
# b3eb37ac
ui-file-views-quit = Esci
# df0fe9e0
ui-file-views-try-again = Riprova
# ca5cd6e0
ui-file-views-no-body-here-is-sheet-metal = Qui non ci sono corpi in lamiera
# fab38200
ui-file-views-export-label = Esporta { $label }
# 2f343666
ui-file-views-format = Formato
# a150ce22
ui-file-views-components = Componenti
# 28ab6e76
ui-file-views-all-count-where-they-are = Tutti ({ $count }), nella posizione corrente
# f80ef175
ui-file-views-bodies = Corpi
# 7df3b434
ui-file-views-all-all = Tutti ({ $all })
# f358567e
ui-file-views-selected-picked = Selezionati ({ $picked })
# 7d46824c
ui-file-views-the-bodies-a-face-of-which = Solo i corpi con una faccia selezionata
# f2b783e5
ui-file-views-mesh = Mesh
# 7c4fd9a5
ui-file-views-a-file-per-body = Un file per corpo
# dcc846b0
ui-file-views-one-stl-per-body-named-after = Un file STL per ogni corpo, con il nome del corpo
# 955cba28
ui-file-views-bodies-exact-geometry = { $bodies ->
    [one] Un corpo
   *[other] { $bodies } corpi
}, geometria esatta
# d72768e8
ui-file-views-bodies-laid-flat-1-1-in = { $bodies ->
    [one] Lo sviluppo di un corpo in lamiera
    *[other] Gli sviluppi di { $bodies } corpi in lamiera
}, 1:1 in mm. Linee, archi e cerchi sono su CUT, le pieghe su BEND_UP e BEND_DOWN.
# 6954ae47
ui-file-views-bodies-as-mesh-facets-within-units = { $bodies ->
    [one] Un corpo solido
    *[other] { $bodies } corpi solidi
} come { $mesh }, al massimo a { $units } dalla superficie
# 58916101
ui-file-views-objects-in-their-materials-colours = oggetti nei colori dei loro materiali
# 58f6c170
ui-file-views-a-file-each = un file ciascuno
# 65440557
ui-file-views-one-mesh = una sola mesh
# 75998fd5
ui-file-views-what-writes-target-in-home-relative = { $what }. Salva { $target } in { $home_relative }. Usa Salva con nome… per scegliere un'altra cartella.
# d2b245ff
ui-file-views-written-w = Scritto: { $w }
# 7d9eb7ac
ui-file-views-close = Chiudi
# a2dd9cbb
ui-file-views-exporting = Esportazione…
# 36648955
ui-file-views-export = Esporta
# abbc4dff
ui-file-views-components-where-they-are-exact-geometry = { $components ->
    [one] Un componente
    *[other] { $components } componenti
} { $components ->
    [one] nella posizione corrente
    *[other] nella posizione corrente
}, geometria esatta
# 99e80c70
ui-file-views-surface-bodies-are-left-out = . I corpi di superficie non sono inclusi.
# 47e3f6a1
ui-file-views-in-users = in { $users }
# af07edee
ui-file-views-quality-tolerance = { $quality } { $tolerance }
