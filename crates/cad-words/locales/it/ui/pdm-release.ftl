### ui/pdm-release.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b16263
ui-pdm-release-not-in-imbrex-yet-add-to = Questo elemento non è ancora in { -pdm }. Usa prima Aggiungi a { -pdm }, poi rilascialo.
# 1a0978f9
ui-pdm-release-commit-your-changes-first-a-release = Esegui prima il commit delle tue modifiche. Si possono rilasciare solo versioni con commit eseguito.
# eed0b1a2
ui-pdm-release-that-item-is-not-known-yet = Questo elemento è ancora in caricamento
# 097989a2
ui-pdm-release-nothing-to-release = Non c'è nulla da rilasciare
# 083393a6
ui-pdm-release-the-plan-is-not-ready-yet = L'elenco degli elementi è ancora in caricamento
# 2241483c
ui-pdm-release-away-releases-wait = { $away }. I rilasci non sono disponibili finché il server non torna raggiungibile.
# ec7fed0d
ui-pdm-release-their-branches-are-unlocked-lock-one = { $n ->
    [1] {" "}Il suo ramo è sbloccato. Bloccalo per continuare a lavorare.
    *[other] {" "}I loro rami sono sbloccati. Bloccane uno per continuare a lavorare.
}
# 082f48e4
ui-pdm-release-released-name = Rilascio di { $name } completato
# a36f9835
ui-pdm-release-its-outputs-are-made-on-this = I file per questo rilascio sono in fase di creazione su questo computer.{ $unlocked }
# 213f51c6
ui-pdm-release-name-waits-for-review = { $name } è in attesa di verifica
# 4ab77f05
ui-pdm-release-its-approvers-needed-approvers-are-told = I { $approvers_needed } approvatori hanno ricevuto una notifica. Puoi seguire la verifica in In attesa della mia verifica › Inviate da me.{ $unlocked }
# 82b71c95
ui-pdm-release-releasing-name = Rilascio di { $name } in corso
# 56d631a2
ui-pdm-release-the-geometry-of-each-configuration-and = Prima viene costruita su questo computer la geometria di ogni configurazione e di ogni insieme di argomenti. Nulla viene rilasciato finché non è stato costruito tutto. Puoi seguire l'avanzamento nella coda dei rilasci.{ $unlocked }
# 99a34b81
ui-pdm-release-nothing-waits-for-your-review = Non ci sono rilasci in attesa della tua verifica
# be7695a3
ui-pdm-release-review-title-revision = Verifica · { $title } { $revision }
# 72c4fb47
ui-pdm-release-no-review-is-open = Nessuna verifica aperta
# 2c177e78
ui-pdm-release-which-release = Non è stato indicato un rilascio
# 10092fab
ui-pdm-release-approved-name-is-released = Approvato. { $name } è stato rilasciato.
# 1d535215
ui-pdm-release-approved-name-is-released-once-its = Approvato. { $name } verrà rilasciato quando tutte le sue configurazioni saranno state costruite.
# 2f5a7d3c
ui-pdm-release-approved-name-waits-for-u32-more = Approvato. { $name } richiede ancora l'approvazione di altri { $u32 }.
# c90d02c8
ui-pdm-release-say-why-whoever-submitted-it-reads = Indica un motivo. Chi ha inviato questo rilascio lo vedrà.
# bc87aa1c
ui-pdm-release-rejected-rel = Respinto: { $rel }
# 3fc720c9
ui-pdm-release-name-is-told-with-your-comment = { $name } riceverà una notifica con il tuo commento. Gli elementi tornano in Bozza.
# bd0c89f0
ui-pdm-release-which-item = Non è stato indicato un elemento
# f11357f9
ui-pdm-release-which-revision = Non è stata indicata una revisione
# f802993c
ui-pdm-release-label-is-obsolete = La revisione { $label } è obsoleta
# 7d53eb0d
ui-pdm-release-the-next-revision-supersedes-it = La revisione successiva la sostituisce.
# dfcb1e72
ui-pdm-release-nothing-to-release-it-with = Non c'è un altro rilascio a cui aggiungere questo elemento
# 4436829c
ui-pdm-release-replace-it-in-the-assembly-commit = Sostituiscilo nell'assieme ed eseguine il commit, poi rilascia. Un rilascio include tutto ciò che l'assieme usa.
# cbbd7574
ui-pdm-release-name-is-editing-it = { $name } lo sta modificando
# 10c88132
ui-pdm-release-only-released-as-a-prototype-label = rilasciato solo come Prototipo ({ $label })
# d6991ec3
ui-pdm-release-in-another-release-waiting-for-review = in un altro rilascio in attesa di verifica
# 0bb44c3d
ui-pdm-release-two-versions-of-it-are-used = ne sono usate due versioni
# cd131175
ui-pdm-release-its-revision-is-typed = la sua revisione deve essere digitata
# ac89e7fe
ui-pdm-release-n-required-are-not-set = { $n ->
    [one] { $n } valore obbligatorio non è impostato
   *[other] { $n } valori obbligatori non sono impostati
}
# ffd6b152
ui-pdm-release-n-part-are-given-to-bodies = { $n ->
    [one] { $n } numero di parte è usato da corpi con forme diverse
    *[other] { $n } numeri di parte sono usati da corpi con forme diverse
}
# 7eacbec2
ui-pdm-release-its-script-must-be-fixed = il suo script va corretto
# 005231cc
ui-pdm-release-trim-end-matches-fix-the-script = { $trim_end_matches }. Correggi lo script, esegui il commit e rilascia quella versione.
# 746d2393
ui-pdm-release-join-and-more-more = { $join } e altri { $more }
# d8c06a58
ui-pdm-release-join-and-last = { $join } e { $last }
# b6a2e63d
ui-pdm-release-given-to-one-within-whose-shape = Usato da { $one }{ $within }, che ha una forma diversa in ognuna. Assegna a ogni configurazione un numero di parte proprio.
# 08abc801
ui-pdm-release-given-to-bodies-within-which-are = Usato da { $bodies }{ $within }, che hanno forme diverse. Assegna a ognuno un numero di parte proprio.
# 4895f731
ui-pdm-release-not-set = Non impostato
# d7fa70a5
ui-pdm-release-not-set-in-count-of-u32 = Non impostato in { $count } di { $u32 } configurazioni: { $names }
# 4094ceb1
ui-pdm-release-release-to-production = Rilascia in Produzione…
# e845e648
ui-pdm-release-release = Rilascia…
# dffb5500
ui-pdm-release-in-configurations = {" "}in { $configurations }
# 3158db91
ui-pdm-release-part-cannot-be-released = Impossibile rilasciare { $part }. { $count ->
    [one] Motivo
   *[other] Motivi
}: { $reasons }
# fc0c1df2
ui-pdm-release-why-fix-commit-then-release = { $why }. { $fix ->
    [bodies] Assegna a ognuno un numero di parte proprio
    *[configurations] Assegna a ogni configurazione un numero di parte proprio
}, esegui il commit, poi rilascia.
# 3d7f2ad3
ui-pdm-release-part-number-already-exists-within = { $more ->
    [0] Il numero di parte '{ $first }' esiste già in { -pdm }. Deve essere univoco.
   *[other] I numeri di parte '{ $first }' e altri { $more } esistono già in { -pdm }. Devono essere univoci.
}
# ecf63598
ui-pdm-release-names-share-the-part-number = { $names } hanno lo stesso numero di parte, { $number }
# 121090a1
ui-pdm-release-count-part-numbers-are-shared-by = { $count } numeri di parte sono usati da più di una configurazione
# 375bff0c
ui-pdm-release-names-share-it-give-each = { $names } hanno lo stesso numero. Assegna a ogni configurazione un numero di parte proprio, esegui il commit e rilascia quella versione.
# acc289d8
ui-pdm-release-item-configuration = { $item } › { $configuration }
# 8130024c
ui-pdm-release-first-needs-a-part-number = { $more ->
    [0] A { $first } serve un numero di parte. Ogni numero deve essere univoco in { -pdm }.
    [1] A { $first } e { $second } serve un numero di parte. Ogni numero deve essere univoco in { -pdm }.
   *[other] A { $first } e altri { $more } serve un numero di parte. Ogni numero deve essere univoco in { -pdm }.
}
# eaac5545
ui-pdm-release-first-needs-a-base-number = { $more ->
    [0] A { $first } serve un numero di base. Aggiungi una riga base_number al suo script.
   *[other] A { $first } e altri { $more } serve un numero di base. Aggiungi una riga base_number a ogni script.
}
# 78adfa61
ui-pdm-release-give-each-configuration-of-item = Assegna a ogni configurazione di { $item } un numero di parte proprio. { $names } hanno tutte '{ $number }'.
# 75c6c0d7
ui-pdm-release-give-each-body-of-item = Assegna a ogni corpo di { $item } un numero di parte proprio. { $why }
# 1a4ea026
ui-pdm-release-it-stays-as-it-is = Questo elemento non è in fase di rilascio, quindi non può avere un messaggio
