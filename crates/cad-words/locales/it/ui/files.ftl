### ui/files.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 9c178317
ui-files-part-assembly-drawing-and-algo = {"."}{ $part }, .{ $assembly }, .{ $drawing } e .{ $algo }
# 172378bb
ui-files-path-was-saved-by-an-earlier = { $path } è stato salvato da una versione precedente di { -app } e non può essere aperto. Questa versione apre file { $extensions_said }.
# d19d149a
ui-files-open-path-first = Impossibile usare { $path } qui. Apri prima il file e salvalo, quindi usa il file salvato.
# fa3f3da1
ui-files-this-engine-saves-extensions-said-files = I file vengono salvati come { $extensions_said }. Chiama il file { $kind }.
# dcebdb40
ui-files-one-is-already-there = { $one } esiste già
# 01066413
ui-files-first-and-count-more-are-already = { $count ->
    [one] { $first } e { $count } altro file esistono già
    *[other] { $first } e { $count } altri file esistono già
}
# 7ee873bc
ui-files-the-file-is-already-there = Esiste già un file con quel nome
# e8185df5
ui-files-path-changed-on-disk-since-you = { $path } è stato modificato da un altro programma dopo che l'hai { $opened ->
    [saved] salvato
    *[opened] aperto
}
# 7bd01619
ui-files-in-place-replace-writes-over-them = In { $place }. Sostituisci { $n ->
    [one] lo sovrascrive
    *[other] li sovrascrive
}. Usa Salva con nome… per scegliere un'altra posizione.
# dcc563d4
ui-files-another-program-or-another-volastra-wrote = Un altro programma o un'altra finestra di { -app } ha modificato questo file. Sostituisci sovrascrive quelle modifiche, Salva con nome… conserva entrambe.
# ecc206d9
ui-files-nothing-can-be-saved-while-the = Non si può salvare nulla finché il motore non è in esecuzione
# 344ad75d
ui-files-failed-to-process-features = { $total ->
    [one] Impossibile elaborare 1 funzione su 1
   *[other] Impossibile elaborare { $failed } funzioni su { $total }
}
# 631019f3
ui-files-feature-geometry-was-imported-but = La geometria delle funzioni è stata importata, ma non è modificabile.
# 9bfd4b5c
ui-files-some-feature-geometry-was-imported = Una parte della geometria delle funzioni è stata importata, ma non è modificabile. Il resto non è stato importato.
# 439326b2
ui-files-geometry-was-not-imported = { $n ->
    [one] La geometria della funzione non è stata importata.
   *[other] La geometria delle funzioni non è stata importata.
}
# 5b6245fd
ui-files-some-bodies-may-be-wrong = Alcuni corpi in { $file } potrebbero essere errati
# a29e2981
ui-files-check-the-bodies-listed = Alcune forme non corrispondono al file originale. Controlla i corpi elencati in "Dettagli".
# ffdd7319
ui-files-body-does-not-match = { $body }: la forma non corrisponde al file originale
# eaa1aabf
ui-files-row-step-why = { $row } ("{ $step }" nel file originale): { $why }
# 06604be5
ui-files-step-not-imported-because = { $step }: elemento non importato, perché { $why }
# d4913b0a
ui-files-failed-to-import-relations = { $n ->
    [one] Impossibile importare 1 relazione o quota di schizzo
   *[other] Impossibile importare { $n } relazioni o quote di schizzo
}
# bf50030a
ui-files-sketch-geometry-is-correct-but = La geometria dello schizzo è corretta, ma alcune sue parti potrebbero essere libere di muoversi.
# 50635c51
ui-files-failed-to-import-linked-copies = { $n ->
    [one] Impossibile importare 1 copia collegata
   *[other] Impossibile importare { $n } copie collegate
}
# 7e776766
ui-files-some-linked-copies-are-not = Alcuni tipi di copia collegata non sono supportati.
# ef205183
ui-files-name-why = { $name }: { $why }
# c4089613
ui-files-failed-to-import-parts = { $n ->
    [one] Impossibile importare 1 parte
   *[other] Impossibile importare { $n } parti
}
# 32f03a43
ui-files-the-other-parts-are-in-place = Le altre parti sono nella posizione originale.
# 27b3c634
ui-files-failed-to-import-joints = { $total ->
    [one] Impossibile importare 1 giunto su 1
   *[other] Impossibile importare { $failed } giunti su { $total }
}
# d5791416
ui-files-parts-are-in-place-but-some = Le parti sono nella posizione originale, ma alcune possono muoversi più liberamente.
# 85088314
ui-files-constraints-were-not-imported = I vincoli in { $file } non sono stati importati
# c8146992
ui-files-parts-are-in-place-but-free = Le parti sono nella posizione originale, ma possono muoversi liberamente.
# bc6813a0
ui-files-parts-are-geometry-only = { $n ->
    [one] È stata importata solo la geometria di 1 parte
   *[other] È stata importata solo la geometria di { $n } parti
}
# 77156867
ui-files-they-have-no-features = { $n ->
    [one] Questa parte non ha funzioni modificabili.
   *[other] Queste parti non hanno funzioni modificabili.
}
# 55c83892
ui-files-not-all-of-file-could-be = Impossibile leggere parte di { $file }
# 96c9a8be
ui-files-something-in-it-did-not-come = Impossibile caricare parte del file. Controlla il modello prima di salvare sopra il file.
# 1e7c97b5
ui-files-locate-needs-a-path-here = Individua richiede un percorso: {"{"}"path": "…"{"}"}
# 1509f561
ui-files-save = Salva
# ed077f3d
ui-files-open = Apri
# b229562e
ui-files-the-panel-panel-did-not-open = macOS non ha potuto aprire la finestra { $panel }. Riprova.
# 7de44524
ui-files-recent-shows-all-computer-or-pdm = Recenti deve essere all, computer o pdm, non { $which }
# aaa405b4
ui-files-there-are-no-recent-files = Nessun file recente
# 6d99e051
ui-files-open-a-part-or-a-drawing = Apri una parte o un disegno per salvarlo
# 9ba2c501
ui-files-what-was-not-saved-e = Impossibile salvare { $what }: { $e }
# 2459f433
ui-files-a-toast = Una notifica
# cb3c9914
ui-files-nothing-to-save = Non c'è nulla da salvare
# 476eb883
ui-files-name-edited = { $name } — Modificato
# 1d9d3f1b
ui-files-open-needs-a-path-here = Apri richiede un percorso: {"{"}"path": "…"{"}"}
# 60549738
ui-files-path-could-not-be-opened-it = Impossibile aprire { $path }. Non si trova in { $to_string } e potrebbe essere stato spostato o eliminato.
# e3ebaa16
ui-files-not-found = Non trovato
# e18118e6
ui-files-opening-path = Apertura di { $path }…
# b5ad741a
ui-files-reading-path = Lettura di { $path }
# e3e367c7
ui-files-not-sent-to-an-engine-yet = non è ancora stato inviato a un motore
# f2059cd3
ui-files-read-in-the-first-engine-which = è in lettura dal motore principale, che deve restare in esecuzione
# d0e63058
ui-files-its-engine-holds-other-documents = il suo motore ha altri documenti aperti
# f8081323
ui-files-its-engine-has-stopped-already = il suo motore si è già interrotto
# 0c4b94de
ui-files-name-could-not-be-opened = Impossibile aprire { $name }
# 9de9cbb3
ui-files-name-could-not-be-opened-message = Impossibile aprire { $name }: { $message }
# b8c62486
ui-files-importing-path = Importazione di { $path }…
# 321f179c
ui-files-imported = Importato
# 4b3ec98b
ui-files-importing-path-2 = Importazione di { $path }
# d643ff17
ui-files-path-could-not-be-read-as = Impossibile leggere { $path } come STEP
# 5b523ced
ui-files-recovered-label = Recuperato { $label }
# 2b880e38
ui-files-opened-label = Aperto { $label }
# a092bcc3
ui-files-opened-path = Aperto { $path }
# cb82c880
ui-files-close-label = Chiudi { $label }
# 660d24e0
ui-files-the-copy-was-not-saved-why = Impossibile salvare la copia: { $why }
# 53c60675
ui-files-saved-a-copy-as-path-this = Copia salvata come { $path }. In questa scheda è ancora aperto l'elemento originale.
# 91402e35
ui-files-path-could-not-be-opened = Impossibile aprire { $path }
# 67567c9a
ui-files-path-could-not-be-opened-message = Impossibile aprire { $path }: { $message }
# da160f8f
ui-files-what-was-not-saved = Impossibile salvare { $what }
# 5e2935cb
ui-files-what-was-not-saved-message = Impossibile salvare { $what }: { $message }
# 35c5fe43
ui-files-not-saved-yet = Non ancora salvato
# 367b04eb
ui-files-only-imbrex-writes-in-that-folder = Impossibile salvare in questa cartella. Usa Commit per conservare le modifiche in { -pdm }.
# 521f6daf
ui-files-path-is-open-in-another-tab = { $path } è aperto in un'altra scheda. Usa un altro nome oppure chiudi prima quella scheda.
# 10e560e1
ui-files-target-was-not-saved = Impossibile salvare { $target }
# 09b99fdc
ui-files-debug-touch-file-needs-a-path = debug.touch_file richiede un percorso
# 9fedd082
ui-files-path-is-not-a-scratch-file = { $path } non è un file di prova
# 7f46cd09
ui-files-target-changed-on-disk = { $target } è cambiato su disco
# b15af524
ui-files-save-as-needs-a-path-here = Salva con nome richiede un percorso: {"{"}"path": "…"{"}"}
# 79591182
ui-files-that-part-is-not-open = La parte non è aperta
# 59b332d9
ui-files-saving-a-copy-as-to = Salvataggio di una copia come { $to }…
# f1f1f303
ui-files-saving-shown = Salvataggio di { $shown }…
# ad38473e
ui-files-saved-target = Salvato { $target }
# 2f053f57
ui-files-saved-p = Salvato { $p }
# e46134ad
ui-files-no-close = non c'è un Chiudi
# 87a41db9
ui-files-not-sent-to-imbrex-its-part = Non inviato a { -pdm }, perché la sua parte non è stata salvata
# 6453303f
ui-files-saved-a-copy-as-path = Copia salvata come { $path }
# 759bf276
ui-files-name-is-not-a-part-or = { $name } non è una parte né un assieme
# cc4fc790
ui-files-a-copy-is-of-a-part = Salva una copia richiede una parte o un assieme e un percorso
