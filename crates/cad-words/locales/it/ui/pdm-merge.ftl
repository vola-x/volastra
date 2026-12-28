### ui/pdm-merge.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 192be7ad
ui-pdm-merge-only-parts-can-be-merged = In { -pdm } si possono unire solo parti, assiemi e disegni
# c0d751c6
ui-pdm-merge-finish-or-cancel-the-merge = Completa o annulla prima l'unione
# 100a9602
ui-pdm-merge-commit-your-changes-first = Esegui prima il commit delle modifiche
# a5bb808f
ui-pdm-merge-there-is-no-such-branch = Questo ramo non esiste
# 61cfa674
ui-pdm-merge-the-other-branches-have-nothing-new = Gli altri rami non hanno modifiche che questo non abbia già
# f8ad6aa1
ui-pdm-merge-it-has-nothing-new = Quel ramo non ha modifiche che l'altro non abbia già
# af490b78
ui-pdm-merge-locked-by-name = { $name } lo ha bloccato
# e23dc449
ui-pdm-merge-you-have-it-locked-on-device = È bloccato da te su { $device }
# 53116d7b
ui-pdm-merge-they-have-no-version-in-common = I due rami non hanno una versione in comune
# e062949e
ui-pdm-merge-the-branch-did-not-open = Impossibile aprire il ramo
# a31edf58
ui-pdm-merge-nothing-is-being-merged = Nessuna unione in corso
# 740c132f
ui-pdm-merge-that-is-no-conflict = Non è un conflitto
# c9313303
ui-pdm-merge-it-cannot-be-both = Seleziona uno dei due rami
# 4572e202
ui-pdm-merge-still-building = Ricostruzione ancora in corso
# f11b95e2
ui-pdm-merge-undo-what-you-changed-since = Annulla prima le modifiche successive all'unione
# 72e166d9
ui-pdm-merge-the-branches-were-not-merged = I rami non sono stati uniti
# 642e8c92
ui-pdm-merge-name-has-uncommitted-changes = { $name } ha modifiche senza commit. Non verranno unite.
# 11038ccd
ui-pdm-merge-your-uncommitted-changes = Le modifiche senza commit non sono incluse
# 1079201c
ui-pdm-merge-display-states = Stati di visualizzazione
# 39bbb719
ui-pdm-merge-groups = Gruppi
# c4d6bb20
ui-pdm-merge-folders = Cartelle
# a238410a
ui-pdm-merge-saved-sections = Sezioni salvate
# 86e63929
ui-pdm-merge-reference-images = Immagini di riferimento
# 726cafc0
ui-pdm-merge-not-merged = Non unito
# f1eb52b0
ui-pdm-merge-name-keeps-its-own = Questo elemento non è stato modificato in { $name }. Per modificarlo, modifica la parte dopo aver completato l'unione.
# ad854f05
ui-pdm-merge-name-keeps-its-own-assembly = Questo elemento non è stato modificato in { $name }. Per modificarlo, modifica l'assieme dopo aver completato l'unione.
# 55347c97
ui-pdm-merge-merge-from-into = Unisci { $from } in { $into }
# 35f35126
ui-pdm-merge-merge-the-other-way-round = Unisci nell'altra direzione
# 83bad49f
ui-pdm-merge-merge-the-other-way-round-clears = Unisce nell'altra direzione. Le tue scelte vengono cancellate.
# 78361cd4
ui-pdm-merge-count-conflicts-left = 
    { $count ->
        [one] 1 conflitto rimasto
       *[other] { $count } conflitti rimasti
    }
# fb235646
ui-pdm-merge-previous-conflict = Conflitto precedente
# 2cffe623
ui-pdm-merge-next-conflict = Conflitto successivo
# 75e5d298
ui-pdm-merge-every-conflict-is-resolved = Tutti i conflitti sono risolti
# 74074607
ui-pdm-merge-there-are-no-conflicts = Non ci sono conflitti
# 530ae171
ui-pdm-merge-label-does-not-build = Impossibile costruire { $label }
# 8211b88a
ui-pdm-merge-label-cannot-be-met = Impossibile risolvere { $label }
# 19766ed6
ui-pdm-merge-cancel = Annulla
# c5e4ef87
ui-pdm-merge-finish-merge = Completa unione
# 377e7d7a
ui-pdm-merge-shows-the-merged-part = Mostra la parte unita, da controllare prima del commit
# 86846de5
ui-pdm-merge-shows-the-merged-assembly = Mostra l'assieme unito, da controllare prima del commit
# 9540ef65
ui-pdm-merge-shows-the-merged-drawing = Mostra il disegno unito, da controllare prima del commit
# 8dd9455f
ui-pdm-merge-count-conflicts-stay-as-in = { $count ->
    [one] Il conflitto non risolto resterà com'è in { $into }
    *[other] I { $count } conflitti non risolti resteranno come sono in { $into }
}
# 66f8ad68
ui-pdm-merge-comparing-the-branches = Confronto dei rami…
# e0dc9d19
ui-pdm-merge-this-model-could-not-be-shown = Impossibile mostrare questo modello
# d1d40fd2
ui-pdm-merge-for-each-conflict-select = Per ogni conflitto, seleziona il lato da mantenere
# 990e2e97
ui-pdm-merge-select-finish-merge-to-check = Usa Completa unione per controllare la parte ed eseguirne il commit
# 2d993989
ui-pdm-merge-select-finish-to-check-the-assembly = Usa Completa unione per controllare l'assieme ed eseguirne il commit
# 302e5890
ui-pdm-merge-select-finish-to-check-the-drawing = Usa Completa unione per controllare il disegno ed eseguirne il commit
# 9e471124
ui-pdm-merge-select-finish-to-fix-the-mates = Usa Completa unione per correggere gli accoppiamenti
# 45dd35c2
ui-pdm-merge-select-finish-to-fix-the-script = Usa Completa unione per correggere lo script
# a8bf655f
ui-pdm-merge-select-finish-merge-to-fix = Usa Completa unione per correggere le funzioni che non è stato possibile costruire
# 68503f62
ui-pdm-merge-only-show-changes = Mostra solo le modifiche
# 759c5cab
ui-pdm-merge-count-changes = 
    { $count ->
        [0] Nessuna modifica
        [one] 1 modifica
       *[other] { $count } modifiche
    }
# 7f3e2980
ui-pdm-merge-n-of-count-changes = 
    { $count ->
        [one] { $n } di 1 modifica
       *[other] { $n } di { $count } modifiche
    }
# 55b2c320
ui-pdm-merge-previous-change = Modifica precedente
# 7888235a
ui-pdm-merge-next-change = Modifica successiva
# 1f49633a
ui-pdm-merge-there-is-no-such-configuration = Questa configurazione non esiste
# 43a96f99
ui-pdm-merge-something-does-not-build = Impossibile costruire una funzione in questa versione
# 41750e9b
ui-pdm-merge-added-in-branch = Aggiunta in { $branch }
# ff5190b0
ui-pdm-merge-branch-has-no-name = { $branch } non ha { $name }
# 78bdb87f
ui-pdm-merge-something-does-not-build-in = Impossibile costruire una funzione in { $name }
# 3d2269b3
ui-pdm-merge-a-mate-cannot-be-met = Questo elemento ha un accoppiamento che non può essere risolto
# ff73725d
ui-pdm-merge-a-mate-cannot-be-met-in = { $name } ha un accoppiamento che non può essere risolto
# c7ed2c7c
ui-pdm-merge-suppressed-in-name = Soppressa in { $name }
# ac39628c
ui-pdm-merge-in-name = In { $name }
# 2792fb2a
ui-pdm-merge-in-count-configurations = 
    { $count ->
        [one] In 1 configurazione
       *[other] In { $count } configurazioni
    }
# 77d96fde
ui-pdm-merge-also-in-names = Anche in { $names }
# bd0a0620
ui-pdm-merge-merged = Unito
# da8a86a9
ui-pdm-merge-before-both = Prima di entrambi
# 1d15d190
ui-pdm-merge-show-before = Mostra prima
# 587e6bec
ui-pdm-merge-show-merged = Mostra unito
# 10dee879
ui-pdm-merge-building = Costruzione…
# 6aec566e
ui-pdm-merge-v-number = v{ $number }
# fcfc274e
ui-pdm-merge-v-number-who = v{ $number } · { $who }
# 08b04193
ui-pdm-merge-you = Tu
# db46ff50
ui-pdm-merge-count-unchanged-lines = { $count ->
    [one] { $count } riga invariata
   *[other] { $count } righe invariate
}
# 49286a79
ui-pdm-merge-other-changes = Altre modifiche
# 5e331e54
ui-pdm-merge-deleted-with-its-component = Eliminato perché un componente che usa è stato eliminato
# 2dcf0cfd
ui-pdm-merge-deleted-with-what-it-is-made-from = Eliminato perché il foglio o la vista a cui appartiene è stato eliminato
# db5606c9
ui-pdm-merge-mates = Accoppiamenti
# 7d92bf75
ui-pdm-merge-taken-from-branch = Preso da { $branch }
# e3ad4e15
ui-pdm-merge-take-label-from-branch = Usa { $label } da { $branch }
# 30bb6ae6
ui-pdm-merge-delete-label-as-branch-does = Elimina { $label }, come in { $branch }
# d36070f5
ui-pdm-merge-take-these-lines-from-branch = Prendi queste righe da { $branch }
# 5cd09cc8
ui-pdm-merge-delete-these-lines-as-branch-does = Elimina queste righe, come in { $branch }
# 0a8b36da
ui-pdm-merge-use-both = Usa entrambe
# e64ba340
ui-pdm-merge-keeps-what-each-branch-changed = Mantiene le modifiche di entrambi i rami
# db4e3ff5
ui-pdm-merge-keeps-the-lines-of-both-branches = Mantiene le righe di entrambi i rami
# 7cc525e3
ui-pdm-merge-after-line-n = Dopo la riga { $n }
# 450b6701
ui-pdm-merge-not-resolved = Non risolto
# 522c1e55
ui-pdm-merge-the-lines-as-they-were = Le righe prima che uno dei due rami le modificasse
# 95701771
ui-pdm-merge-the-script-fails-at-line = Errore dello script alla riga { $line }
# 2eee3504
ui-pdm-merge-the-script-fails-why = Lo script genera un errore: { $why }
# 18fdd549
ui-pdm-merge-new = Nuovo
# 2a6141e4
ui-pdm-merge-changed = Modificato
# 99f905fd
ui-pdm-merge-not-changed = Non modificato
# b48ff39c
ui-pdm-merge-deleted = Eliminato
# b11c9047
ui-pdm-merge-moved = Spostato
# 42c71f89
ui-pdm-merge-used-by-what-it-added = Usato da una funzione aggiunta da questo ramo
# 60dccb94
ui-pdm-merge-used-by-a-view-it-added = Usato da una vista aggiunta da questo ramo
# d05316e0
ui-pdm-merge-does-not-build = Impossibile costruire
# b05b67de
ui-pdm-merge-cannot-be-met = Impossibile risolvere
# 3d7142cc
ui-pdm-merge-used-by-a-mate = Usato da un accoppiamento o da una ripetizione
# 3ee87d98
ui-pdm-merge-count-settings-changed = 
    { $count ->
        [one] 1 impostazione modificata
       *[other] { $count } impostazioni modificate
    }
# ddf86128
ui-pdm-merge-keep-or-delete = Mantieni o elimina
# c159e746
ui-pdm-merge-kept = Mantenuto
# 15b82f40
ui-pdm-merge-was-to-now = { $was } → { $now }
# a33c609f
ui-pdm-merge-one-or-other = { $one } o { $other }
# db51abd3
ui-pdm-merge-one-or-deleted = { $one } o eliminato
# 34fec069
ui-pdm-merge-one-or-changed = { $one } o modificato
# 7136b624
ui-pdm-merge-label-value = { $label }: { $value }
# dc937b59
ui-pdm-merge-none = Nessuno
# 13001175
ui-pdm-merge-on = Attivo
# ca7981b4
ui-pdm-merge-off = Disattivo
# dcd1d522
ui-pdm-merge-name = Nome
# 74a883a0
ui-pdm-merge-settings = Impostazioni
# 435c7831
ui-pdm-merge-suppressed = Soppressione
# f42bf7be
ui-pdm-merge-curves-and-relations = Curve e relazioni
# 99f24fe0
ui-pdm-merge-curve-positions = Posizioni delle curve
# 6bb690e9
ui-pdm-merge-sketch-plane = Piano dello schizzo
# 6fe0661c
ui-pdm-merge-radius = Raggio
# 54a71934
ui-pdm-merge-diameter = Diametro
# 1968034b
ui-pdm-merge-angle = Angolo
# b7bdf7a2
ui-pdm-merge-distance = Distanza
# 616cb218
ui-pdm-merge-material = Materiale
# a6c7a84b
ui-pdm-merge-finish = Finitura
# 10a0c5f8
ui-pdm-merge-mass = Massa
# d7d23214
ui-pdm-merge-part-number = Numero di parte
# 526e0087
ui-pdm-merge-description = Descrizione
# 14736a2e
ui-pdm-merge-role = Ruolo
# 576e767f
ui-pdm-merge-the-part = La parte
# 6b4b2cd2
ui-pdm-merge-timeline-order = Ordine nella cronologia
# a0b08360
ui-pdm-merge-default-configuration = Configurazione predefinita
# 6449dc7a
ui-pdm-merge-property-template = Template di proprietà
# 7b98cad5
ui-pdm-merge-bend-rule = Regola di piegatura
# f20d3c1c
ui-pdm-merge-sheet-limits = Limiti della lamiera
# de9daed9
ui-pdm-merge-part-setting = Impostazione della parte
# b7a2989d
ui-pdm-merge-the-assembly = L'assieme
# 6b0ba4ba
ui-pdm-merge-assembly-setting = Impostazione dell'assieme
# 8570a2e1
ui-pdm-merge-part = Parte
# dd167905
ui-pdm-merge-version = Versione
# 4abf09ee
ui-pdm-merge-latest-release = Ultimo rilascio
# b39504d6
ui-pdm-merge-name-and-version = { $name } · { $version }
# 6ccaa641
ui-pdm-merge-body = Corpo
# a52ace42
ui-pdm-merge-all-bodies = Tutti
# b332c349
ui-pdm-merge-configuration = Configurazione
# 21b111cb
ui-pdm-merge-the-parts-default = Predefinita
# 1246fc93
ui-pdm-merge-fixed = Fisso
# 9622d285
ui-pdm-merge-flexible = Flessibile
# 6d031af1
ui-pdm-merge-position = Posizione
# 963db69b
ui-pdm-merge-mesh-quality = Qualità della mesh
# a7248eeb
ui-pdm-merge-normal = Normale
# 6c582b62
ui-pdm-merge-fast = Rapida
# baaddf70
ui-pdm-merge-mate-type = Tipo
# 27cd9eed
ui-pdm-merge-first-selection = Prima selezione
# b7e7e7a2
ui-pdm-merge-second-selection = Seconda selezione
# 9d597870
ui-pdm-merge-alignment = Allineamento
# 370c4c1e
ui-pdm-merge-aligned = Allineato
# cfc82f7d
ui-pdm-merge-anti-aligned = Opposto
# 2449d137
ui-pdm-merge-flip = Inverti
# 6bc1f5be
ui-pdm-merge-align-axes = Allinea assi
# dffb64dc
ui-pdm-merge-limits = Limiti
# a150ce22
ui-pdm-merge-components = Componenti
# 9c8a9579
ui-pdm-merge-direction = Direzione
# 62a822a5
ui-pdm-merge-spacing = Spaziatura
# aa8c181a
ui-pdm-merge-instances = Istanze
# 6de3e48d
ui-pdm-merge-equal-spacing = Spaziatura uniforme
# 672f26f7
ui-pdm-merge-instances-to-skip = Istanze da saltare
# d9240c5c
ui-pdm-merge-direction-2 = Direzione 2
# 8a753b7c
ui-pdm-merge-direction-2-instances-and-spacing = Istanze direzione 2
# 8e55e4d5
ui-pdm-merge-flip-direction-2 = Inverti direzione 2
# fe4a51ae
ui-pdm-merge-the-assemblys-own = Questo assieme
# a0fa4c87
ui-pdm-merge-merge-dots = Unisci…
# f2e6b261
ui-pdm-merge-merge-into-name = Unisci in { $into }
# 0a2d79e5
ui-pdm-merge-merged-in-v-number = Unito in v{ $number }
# 0183e973
ui-pdm-merge-name-will-be-locked-to-you = { $name } verrà bloccato a tuo nome
# cbd08abb
ui-pdm-merge-merge-name-into = Unisci { $name } in
# 4be7788f
ui-pdm-merge-merged-name = { $name } unito
# a7bde9fb
ui-pdm-merge-check-the-part-then-commit = Controlla la parte, poi esegui il commit delle modifiche
# e170e12b
ui-pdm-merge-check-the-drawing-then-commit = Controlla il disegno, poi esegui il commit delle modifiche
# 6438e8fd
ui-pdm-merge-check-the-assembly-then-commit = Controlla l'assieme, poi esegui il commit delle modifiche
# a5ee2cad
ui-pdm-merge-count-mates-cannot-be-met = { $count ->
    [one] 1 accoppiamento non può essere risolto
    *[other] { $count } accoppiamenti non possono essere risolti
}
# 7efd6534
ui-pdm-merge-count-features-do-not-build = { $count ->
    [one] Impossibile costruire 1 funzione
    *[other] Impossibile costruire { $count } funzioni
}
# 92742396
ui-pdm-merge-count-conflicts-not-resolved = 
    { $count ->
        [one] 1 conflitto non è risolto
       *[other] { $count } conflitti non sono risolti
    }
# 6c84d80b
ui-pdm-merge-back-to-merge = Torna all'unione
# 2411f0eb
ui-pdm-merge-merging-name = Unione di { $name }
# 8851aaa7
ui-pdm-merge-merge = Unisci
# 66abc485
ui-pdm-merge-drawing-properties = Proprietà del disegno
# da80b1d5
ui-pdm-merge-revisions = Revisioni
# 35045eff
ui-pdm-merge-paper = Formato
# f102986b
ui-pdm-merge-scale = Scala
# 4207b141
ui-pdm-merge-sheet-template = Template del foglio
# d70eed35
ui-pdm-merge-title-block = Cartiglio
# 54bf0ebb
ui-pdm-merge-sheet = Foglio
# 5e2c614c
ui-pdm-merge-model = Modello
# 6df24367
ui-pdm-merge-cut-line = Linea di sezione
# 569fad39
ui-pdm-merge-detail-circle = Cerchio di dettaglio
# 57b5e2fc
ui-pdm-merge-rotation = Rotazione
# 1c19af83
ui-pdm-merge-hidden-lines = Linee nascoste
# 6b876992
ui-pdm-merge-tangent-edges = Spigoli tangenti
# 0e66373f
ui-pdm-merge-label = Etichetta
# fbecf643
ui-pdm-merge-components-shown = Componenti mostrati
# 3626e7fd
ui-pdm-merge-styles = Stili
# 0f9b002d
ui-pdm-merge-sketch = Schizzo
# f41104e5
ui-pdm-merge-display-state = Stato di visualizzazione
# c3d5dfb1
ui-pdm-merge-exploded-view = Vista esplosa
# 7e6fefff
ui-pdm-merge-hidden = Nascosto
# a424e33d
ui-pdm-merge-locked = Bloccato
# 99a02711
ui-pdm-merge-dimensions-and-notes-added = Quote e note aggiunte
# 31b511bd
ui-pdm-merge-kind-and-text = { $kind } { $text }
# ef669154
ui-pdm-merge-standard = Standard
# 54be5f95
ui-pdm-merge-projection = Proiezione
# 9fb6669a
ui-pdm-merge-units = Unità
# 1319c2e7
ui-pdm-merge-mass-units = Unità di massa
# 74672912
ui-pdm-merge-decimals = Decimali
# 0412b88a
ui-pdm-merge-decimals-of-angles = Decimali degli angoli
# bc2ca703
ui-pdm-merge-dimension-text = Testo delle quote
# ae43692b
ui-pdm-merge-properties = Proprietà
