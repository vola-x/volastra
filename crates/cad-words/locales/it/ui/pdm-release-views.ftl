### ui/pdm-release-views.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8e6417c4
ui-pdm-release-views-name-approved = { $name } ha approvato
# 958a495c
ui-pdm-release-views-approvals-of-approvers-needed-waiting = { $approvals } di { $approvers_needed }{ $waiting }
# 48a42727
ui-pdm-release-views-waiting-for-you = {" "}· in attesa di te
# e2d9e35f
ui-pdm-release-views-waiting = {" "}· in attesa
# f33deea9
ui-pdm-release-views-released = Rilasciato
# d4614f44
ui-pdm-release-views-by-name = {" "}da { $name }
# 309dafe8
ui-pdm-release-views-releasing-baking-every-configuration = Rilascio in corso · Costruzione di ogni configurazione
# a246f51f
ui-pdm-release-views-not-released-why = Non rilasciato: { $why }
# 79f4c529
ui-pdm-release-views-not-released = Non rilasciato
# 70c5f213
ui-pdm-release-views-stays-revision = resta { $revision }
# ea179a42
ui-pdm-release-views-name-submitted-now = Inviato da { $name }: { $now }
# a12335d6
ui-pdm-release-views-open-review = Apri verifica
# 5a879471
ui-pdm-release-views-compare-all-with-previous = Confronta tutto con la versione precedente
# b6a0b94a
ui-pdm-release-views-you-approve-these-exact-versions = Stai approvando esattamente queste versioni.
# c570c5ba
ui-pdm-release-views-prototype = Prototipo
# 13a7c655
ui-pdm-release-views-production = Produzione
# e020e3c6
ui-pdm-release-views-release = Rilascio
# 1709305c
ui-pdm-release-views-level = Livello
# b20ee2a8
ui-pdm-release-views-planning = Pianificazione…
# c4faf3a2
ui-pdm-release-views-what-this-release-is-for = Lo scopo di questo rilascio
# 8652cb47
ui-pdm-release-views-a-level-word-release-in-project = Un rilascio { $level_word } in { $project } richiede { $approvers ->
    [1] un approvatore
    [2] due approvatori
    [3] tre approvatori
    *[other] { $approvers } approvatori
}. Puoi seguirlo in In attesa della mia verifica › Inviate da me.
# e22b88f8
ui-pdm-release-views-releases-in-project-need-no-approval = { $releases } in { $project } non richiedono approvazione. Un rilascio non può essere annullato.
# 87c4108b
ui-pdm-release-views-prototypes = I prototipi
# 817471fb
ui-pdm-release-views-production-releases = I rilasci di produzione
# 53d1173e
ui-pdm-release-views-release-count-items-to-level = { $count ->
    [1] Rilascia in { $level }
   *[other] Rilascia { $count } elementi in { $level }
}
# 49195f55
ui-pdm-release-views-submitting = Invio in corso…
# 52f878ed
ui-pdm-release-views-esc = Esc
# 652bcc3a
ui-pdm-release-views-item = Elemento
# dd167905
ui-pdm-release-views-version = Versione
# fe18013d
ui-pdm-release-views-now = Ora
# d4843a81
ui-pdm-release-views-becomes = Diventa
# e7ce9976
ui-pdm-release-views-outputs = Output
# 6fccbb63
ui-pdm-release-views-needs-production = richiede Produzione
# df546ce6
ui-pdm-release-views-type-it = digita una revisione
# deba0788
ui-pdm-release-views-pdf-pictures = PDF · immagini
# 5956d461
ui-pdm-release-views-step-pictures = STEP · immagini
# e182dac2
ui-pdm-release-views-since-label-change-words = Da { $label }: { $change_words }
# 747f5980
ui-pdm-release-views-since-label-lines-words = Da { $label }: { $lines_words }
# d51df3d1
ui-pdm-release-views-since-label-reading = Da { $label }: lettura in corso…
# 397b6927
ui-pdm-release-views-since-label-not-read = Impossibile leggere le modifiche dopo { $label }
# daf25e8c
ui-pdm-release-views-each-goes-on-main-as-its = Ognuna diventa l'ultima revisione di produzione del suo elemento su main.
# 98a84893
ui-pdm-release-views-an-earlier-version = una versione precedente
# 66a92b66
ui-pdm-release-views-prototype-releases-stay-on-their-branches = I rilasci di prototipo restano sui propri rami.
# ede2bed4
ui-pdm-release-views-fixed-ready-to-submit = Corretto. Pronto per l'invio.
# a946c82b
ui-pdm-release-views-before-you-release = Prima del rilascio
# 45466e0d
ui-pdm-release-views-n-problems-to-fix-before-submitting = { $n ->
    [one] { $n } problema da risolvere prima dell'invio
   *[other] { $n } problemi da risolvere prima dell'invio
}
# a8283ade
ui-pdm-release-views-undo = Annulla
# 4b313109
ui-pdm-release-views-title-is-only-released-as-a = { $title } è rilasciato solo come Prototipo ({ $label })
# c9b17aaf
ui-pdm-release-views-a-production-release-can-only-use = Un rilascio di produzione può usare solo parti di produzione, quindi anche { $title } richiede una revisione di produzione.
# 065f73ae
ui-pdm-release-views-release-revision-clone = Rilascia revisione ‘{ $clone }’
# c94ce2bc
ui-pdm-release-views-use-another-part = Usa un'altra parte…
# b4e9ba00
ui-pdm-release-views-name-is-editing-title = { $name } sta modificando { $title }
# 3a534cbf
ui-pdm-release-views-recent-edits-wont-be-used-in = Le modifiche recenti non saranno incluse in questo rilascio.
# fabb65fc
ui-pdm-release-views-ask-who-to-commit = Chiedi il commit a { $who }
# 46c42ad5
ui-pdm-release-views-title-is-in-another-release-waiting = { $title } è in un altro rilascio in attesa di verifica
# d7e8f53e
ui-pdm-release-views-it-can-be-in-no-other = Questo elemento non può essere in un altro rilascio finché quello non viene approvato o respinto.
# 98ddffcb
ui-pdm-release-views-two-versions-of-title-are-used = Sono usate due versioni di { $title }
# 64b8a5f5
ui-pdm-release-views-pin-one-in-what-uses-it = Fissa una sola versione ovunque sia usato, esegui il commit, poi rilascia.
# d1aca939
ui-pdm-release-views-title-needs-its-revision-typed = Digita una revisione per { $title }
# 695d276d
ui-pdm-release-views-its-scheme-is-free-text = Le revisioni di questo elemento vengono digitate a mano.
# d5a95f4c
ui-pdm-release-views-show-in-table = Mostra in tabella
# 05b628cd
ui-pdm-release-views-title-cannot-be-released = Impossibile rilasciare { $title }
# d80a9171
ui-pdm-release-views-n-of-approvers-needed-approved-else = Approvazioni: { $n } di { $approvers_needed }{ $else }
# d531db8d
ui-pdm-release-views-admins-only = {" "}· Solo amministratori
# 348e9a13
ui-pdm-release-views-an-admin-must-approve-it = Un admin deve approvarlo.
# 9207ec80
ui-pdm-release-views-an-approver-must-approve-it = Un approvatore deve approvarlo.
# bbc97e7e
ui-pdm-release-views-reject = Respingi…
# 3e170035
ui-pdm-release-views-approve-all-count = Approva tutti ({ $count })
# f4cb9099
ui-pdm-release-views-releasing = Rilascio in corso
# aea4a04a
ui-pdm-release-views-rejected = Respinto
# 7a10f750
ui-pdm-release-views-review-rel = Verifica · { $rel }
# 07b72010
ui-pdm-release-views-v-number-revision = v{ $number } → { $revision }
# ac2f67bc
ui-pdm-release-views-compared-with-label-v-n = confronto con { $label } (v{ $n })
# a6fb8dfd
ui-pdm-release-views-index-of-count = { $index } di { $count }
# 6726a7a7
ui-pdm-release-views-nothing-changed = nessuna modifica
# 6f883c40
ui-pdm-release-views-variables-changed = variabili modificate
# fb092f2b
ui-pdm-release-views-bodies-changed = corpi modificati
# 828a541e
ui-pdm-release-views-label-is-this-version-nothing-changed = { $label } è questa versione, quindi nulla è cambiato
# 7db86acb
ui-pdm-release-views-reading-what-changed = Lettura delle modifiche…
# 8d59b050
ui-pdm-release-views-not-read-e = Impossibile leggere: { $e }
# b301ea16
ui-pdm-release-views-its-script-lines-words = Script: { $lines_words }
# 0ba2a573
ui-pdm-release-views-nothing-changed-2 = Nessuna modifica
# 5989adcc
ui-pdm-release-views-no-feature-added-changed-removed-or = Nessuna funzione è stata aggiunta, modificata, rimossa o spostata
# 0faef4cc
ui-pdm-release-views-no-component-or-mate-changed = Nessun componente o accoppiamento è stato aggiunto, modificato o rimosso
# 5697d03d
ui-pdm-release-views-features = Funzioni
# f3c27a1c
ui-pdm-release-views-components-and-mates = Componenti e accoppiamenti
# 4ded3a5b
ui-pdm-release-views-compare-in-detail = Confronta nel dettaglio
# 7e8cd205
ui-pdm-release-views-title = Titolo
# d7d23214
ui-pdm-release-views-part-number = Numero di parte
# 10a0c5f8
ui-pdm-release-views-mass = Massa
# a86d3856
ui-pdm-release-views-n-items = { $n ->
    [one] { $n } elemento
   *[other] { $n } elementi
}
# 9e6151ac
ui-pdm-release-views-uses = Usa
# a6ec5cb1
ui-pdm-release-views-bl-v-bn = { $bl } · v{ $bn }
# 250ea80a
ui-pdm-release-views-before-none = Prima revisione
# 8d4dd0bd
ui-pdm-release-views-revision-v-number = { $revision } · v{ $number }
# e008b052
ui-pdm-release-views-compared-with-bl = Confronto con { $bl }
# cb7c41c7
ui-pdm-release-views-their = L'autore
# 725937f8
ui-pdm-release-views-who-s-message = Messaggio di { $who }
# cff9d12f
ui-pdm-release-views-reject-rel = Respingi { $rel }
# 16437132
ui-pdm-release-views-count-back-to-draft-name-is = { $count } di nuovo in Bozza. { $name } riceverà una notifica con il tuo commento.
# 6f0d2feb
ui-pdm-release-views-why-it-is-rejected = Motivo del rifiuto
# ab604a36
ui-pdm-release-views-reject-2 = Respingi
# a0c06756
ui-pdm-release-views-the-item = L'elemento
# aac1d4eb
ui-pdm-release-views-make-title-revision-obsolete = Rendere obsoleto { $title } { $revision }?
# cf5f6178
ui-pdm-release-views-this-cannot-be-undone-revision-stays = Questa azione non può essere annullata. { $revision } resta nella cronologia, barrata, e chiunque la usi può vedere il motivo.
# e43e0e55
ui-pdm-release-views-why-it-is-obsolete = Motivo dell'obsolescenza
# 9e924c21
ui-pdm-release-views-make-obsolete = Rendi obsoleto
# 01664350
ui-pdm-release-views-rejected-to-string = Respinto{ $to_string }
# ab90b118
ui-pdm-release-views-stays = resta
# b5f63d59
ui-pdm-release-views-title-b-is-v-number-label = {" "}{ $title } { $b } è v{ $number }; { $label } è stato rilasciato da { $from }.
# 9c2ffa61
ui-pdm-release-views-n-items-go = { $n ->
    [1] L'elemento torna
    [2] Entrambi gli elementi tornano
    [3] Tutti e tre gli elementi tornano
    [4] Tutti e quattro gli elementi tornano
    [5] Tutti e cinque gli elementi tornano
    [6] Tutti e sei gli elementi tornano
    [7] Tutti e sette gli elementi tornano
    [8] Tutti e otto gli elementi tornano
    [9] Tutti e nove gli elementi tornano
    [10] Tutti e dieci gli elementi tornano
   *[other] Tutti i { $n } elementi tornano
}
# b2095495
ui-pdm-release-views-n-features-change = { $n } { $change ->
    [added] aggiunte
    [changed] modificate
    [removed] rimosse
   *[moved] spostate
}
# e430cdb0
ui-pdm-release-views-release-top-title = Rilascia { $top_title }
# b2fa6083
ui-pdm-release-views-release-top-title-and-its-models = Rilascia { $top_title } e i suoi modelli
# 689d2de9
ui-pdm-release-views-release-top-title-and-its-components = Rilascia { $top_title } e i suoi componenti
# fc7bc3e8
ui-pdm-release-views-release-message = Messaggio di rilascio
# d801e166
ui-pdm-release-views-hide-unchanged = Nascondi invariati
# 5a42720b
ui-pdm-release-views-send-count-for-review = Invia in verifica ({ $count })
# 1d19171d
ui-pdm-release-views-release-to-level = Rilascia in { $level }
# 6f36056a
ui-pdm-release-views-as-above = Come sopra
# 79f076ab
ui-pdm-release-views-kept = mantenuti
# 46856ab6
ui-pdm-release-views-a-problem-to-fix-see-below = C'è un problema da correggere. Vedi sotto.
# 88a83df6
ui-pdm-release-views-has-a-note-of-its-own = Ha una nota propria
# 4f63b37f
ui-pdm-release-views-select-an-item-to-add-a = Seleziona un elemento per aggiungere una nota.
# a8e53fec
ui-pdm-release-views-what-goes-into-rev-b = Incluso nella Rev { $b }
# 4ae7065f
ui-pdm-release-views-what-goes-into-its-revision = Incluso nella revisione
# 56a51f02
ui-pdm-release-views-vn-message = v{ $n } · { $message }
# 74c17112
ui-pdm-release-views-and-the-versions-before-them = e le versioni precedenti
# aa231770
ui-pdm-release-views-release-message-optional = Messaggio di rilascio (facoltativo)
# 9f55927b
ui-pdm-release-views-anything-that-applies-to-title = Note che riguardano solo { $title }
# 25f91f60
ui-pdm-release-views-who-s-message-for-title = Messaggio di { $who } per { $title }
