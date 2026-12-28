### ui/assembly-edit.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# a0d85c86
ui-assembly-edit-count-components = { $count ->
    [one] { $count } componente
   *[other] { $count } componenti
}
# f511e2ce
ui-assembly-edit-distance-along-axis = Distanza lungo { $axis }
# 7962813e
ui-assembly-edit-angle-about-axis = Angolo attorno a { $axis }
# 150772d4
ui-assembly-edit-circular-component-pattern = Ripetizione circolare di componenti
# e40d75c4
ui-assembly-edit-linear-component-pattern = Ripetizione lineare di componenti
# 9ea73c90
ui-assembly-edit-pick-an-axis-to-turn-about = Seleziona un asse attorno a cui ruotare
# 915b6f54
ui-assembly-edit-pick-a-direction = Seleziona una direzione
# 8dffaf8c
ui-assembly-edit-pick-the-components-to-copy = Seleziona i componenti da copiare
# b211c114
ui-assembly-edit-pick-direction-2-or-turn-it = Seleziona la Direzione 2, oppure disattivala
# 2f8b91e4
ui-assembly-edit-change-what-it-cannot-make = Modifica l'impostazione che ha causato l'errore
# cd38b8b4
ui-assembly-edit-the-angle-must-be-more-than = L'angolo deve essere maggiore di 0°
# 72ef2aa2
ui-assembly-edit-the-spacing-must-be-more-than = La spaziatura deve essere maggiore di 0
# 6106b3a0
ui-assembly-edit-the-angle-is-360-at-the = L'angolo deve essere al massimo 360°
# 8f688fac
ui-assembly-edit-the-count-is-a-whole-number = Il numero di istanze deve essere un numero intero da 2 a 1000
# 5476da09
ui-assembly-edit-mate-two-different-components-pick-on = Accoppia richiede due componenti diversi. Selezionane un altro.
# 3ef44cb2
ui-assembly-edit-these-cannot-be-mated = Questi elementi non si possono accoppiare
# f22d134e
ui-assembly-edit-pick-another-entity-in-place-of = Seleziona un'altra entità per sostituire quella mancante
# 07c1d8fa
ui-assembly-edit-pick-the-two-entities-it-mates = Seleziona le due entità da accoppiare
# dfc173f5
ui-assembly-edit-pick-a-second-entity-on-another = Seleziona una seconda entità su un altro componente
# 9b92973c
ui-assembly-edit-working-out-what-these-take = Ricerca degli accoppiamenti applicabili…
# 0f6925fc
ui-assembly-edit-a-distance-cannot-be-negative = Una distanza non può essere negativa
# fb054c1e
ui-assembly-edit-an-angle-is-between-0-and = Un angolo deve essere compreso tra 0° e 180°
# c7a93976
ui-assembly-edit-the-value-must-be-between = { $what ->
    [angle] L'angolo deve essere compreso tra { $least } e { $most }
   *[distance] La distanza deve essere compresa tra { $least } e { $most }
}
# 7ed5b297
ui-assembly-edit-the-value-must-be-at-least = { $what ->
    [angle] L'angolo deve essere almeno { $least }
   *[distance] La distanza deve essere almeno { $least }
}
# dd212a4e
ui-assembly-edit-the-value-must-be-at-most = { $what ->
    [angle] L'angolo deve essere al massimo { $most }
   *[distance] La distanza deve essere al massimo { $most }
}
# 34f9f231
ui-assembly-edit-least-to-most = Da { $least } a { $most }
# 76627497
ui-assembly-edit-from-least = Da { $least }
# 043d94f4
ui-assembly-edit-up-to-most = Fino a { $most }
# 9bbaf27a
ui-assembly-edit-edit-mate-an-entity-it-took = Modifica accoppiamento: un'entità selezionata non esiste più sulla sua parte · Selezionane un'altra per sostituirla
# 365fa611
ui-assembly-edit-mate-pick-a-face-edge-vertex = Accoppiamento: seleziona una faccia, uno spigolo, un vertice o un piano di un componente, oppure un componente nell'albero per bloccarlo
# cc2fca16
ui-assembly-edit-mate-pick-a-face-edge-vertex-2 = Accoppiamento: seleziona una faccia, uno spigolo, un vertice o un piano di un altro componente, oppure uno dei piani dell'assieme
# fca93c22
ui-assembly-edit-mate-working-out-what-these-take = Accoppiamento: ricerca di quelli applicabili…
# 337f1802
ui-assembly-edit-pick-another-entity-to-replace-one = seleziona un'altra entità per sostituirne una selezionata
# 2f56a4cb
ui-assembly-edit-a-flips-the-alignment = { $a } inverte l'allineamento
# 987180b3
ui-assembly-edit-c-cancels = { $c } annulla
# f4d0805e
ui-assembly-edit-redundant-the-other-mates-already-hold = Ridondante. Gli altri accoppiamenti lo definiscono già.
# 35859112
ui-assembly-edit-both-components-are-fixed = Impossibile spostare uno dei componenti, perché entrambi sono fissi. Rendine prima uno mobile.
# 8c65088d
ui-assembly-edit-over-defines-the-assembly-the-other = Sovradefinisce l'assieme. È in conflitto con gli altri accoppiamenti.
# 40e1bf69
ui-assembly-edit-over-defines-the-assembly-it-fights = Sovradefinisce l'assieme. È in conflitto con { $join }.
# 1aecf7e5
ui-assembly-edit-cannot-be-solved-message = Impossibile risolvere: { $message }
# 6ec21d68
ui-assembly-edit-one-missing = manca { $one }
# 92f4158c
ui-assembly-edit-count-parts-missing = { $count } parti mancanti
# 7d93188d
ui-assembly-edit-one-broken = { $one } interrotto
# 771ce6d7
ui-assembly-edit-count-mates-broken = { $count } accoppiamenti interrotti
# 0fa8cf9d
ui-assembly-edit-display-name-fails-at-line-l = Errore in { $display_name } alla riga { $l }
# 3fc53b3c
ui-assembly-edit-display-name-fails = errore in { $display_name }
# c4e02f51
ui-assembly-edit-count-components-fail = errore in { $count } componenti
# d5b3d4cd
ui-assembly-edit-under-defined-dof-free = Sottodefinito · { $dof } liberi
# 9f404833
ui-assembly-edit-over-defined-join = Sovradefinito · { $join }
# 386b844f
ui-assembly-edit-not-solved-message = Non risolto · { $message }
# 6be36ca4
ui-assembly-edit-missing = Mancante
# 1246fc93
ui-assembly-edit-fixed = Fisso
# ace2fbe8
ui-assembly-edit-floating-over-defined = Mobile · sovradefinito
# df4003fc
ui-assembly-edit-floating-dof-free = Mobile · { $dof ->
    [one] { $dof } GDL libero
   *[other] { $dof } GDL liberi
}
# 0ffa9928
ui-assembly-edit-floating-held-by-its-mates = Mobile · posizionato dai suoi accoppiamenti
# 0dc60937
ui-assembly-edit-mate = Accoppiamento
# f1c8c486
ui-assembly-edit-display-name-preview = { $display_name } · Anteprima
# 5648a599
ui-assembly-edit-picking-entities = Selezione delle entità
# c66523fc
ui-assembly-edit-plane = Piano
# 32b73cae
ui-assembly-edit-axis = Asse
# 2fc0c524
ui-assembly-edit-point = Punto
# 72f9393f
ui-assembly-edit-of = Di
# 57fd7a0c
ui-assembly-edit-picked = Selezione
# 42bec375
ui-assembly-edit-mate-takes-it-as-it-takes = Puoi usarlo in un accoppiamento come una faccia, uno spigolo o un vertice
# 71bf9093
ui-assembly-edit-reference = Riferimento
# baaddf70
ui-assembly-edit-type = Tipo
# c1ea3f5e
ui-assembly-edit-between = Tra
# 0102fe58
ui-assembly-edit-component-and-component2 = { $component } e { $component2 }
# 1968034b
ui-assembly-edit-angle = Angolo
# b7bdf7a2
ui-assembly-edit-distance = Distanza
# 9d597870
ui-assembly-edit-alignment = Allineamento
# a3b50c47
ui-assembly-edit-state = Stato
# 435c7831
ui-assembly-edit-suppressed = Soppresso
# be3bac2c
ui-assembly-edit-holds = Soddisfatto
# 6ebee118
ui-assembly-edit-redundant = Ridondante
# e7cec2a2
ui-assembly-edit-broken-message = Interrotto. { UPPER_FIRST($message) }.
# 1c97494a
ui-assembly-edit-mate-display-name-suppressed = Accoppiamento · { $display_name } · soppresso
# ffc739fb
ui-assembly-edit-mate-display-name = Accoppiamento · { $display_name }
# 40634b94
ui-assembly-edit-double-click-in-the-tree-also = Puoi anche fare doppio clic nell'albero per modificarlo
# 9f718fdb
ui-assembly-edit-edit-mate = Modifica accoppiamento
# 7f5aef35
ui-assembly-edit-unsuppress = Annulla soppressione
# 60b19987
ui-assembly-edit-suppress = Sopprimi
# 8570a2e1
ui-assembly-edit-part = Parte
# 50009ce1
ui-assembly-edit-file = File
# 9eaf5c84
ui-assembly-edit-this-assemblys = Di questo assieme
# 2720a003
ui-assembly-edit-f-not-found = { $f } (non trovato)
# dc937b59
ui-assembly-edit-none = Nessuno
# 6ba2a0e0
ui-assembly-edit-shown = Visibile
# 7e6fefff
ui-assembly-edit-hidden = Nascosto
# a2a08c91
ui-assembly-edit-with-other = con { $other }
# 1942b319
ui-assembly-edit-with-suppressed = { $with } · soppresso
# adb85cf2
ui-assembly-edit-none-yet = Ancora nessuno
# 7b9a9a0f
ui-assembly-edit-locate = Individua…
# 0fe3c549
ui-assembly-edit-open-part = Apri parte
# 2b8b8cc8
ui-assembly-edit-open-assembly = Apri assieme
# 1a693c00
ui-assembly-edit-float = Rendi mobile
# 21f1595b
ui-assembly-edit-fix = Fissa
# 15693cbf
ui-assembly-edit-component-else-hidden = Componente · { $else }{ $hidden }
# 56dd6d83
ui-assembly-edit-floating = Mobile
# b9c18182
ui-assembly-edit-hidden-2 = {" "}· nascosto
# 381d286d
ui-assembly-edit-locate-finds-its-parts-file = Usa Individua… per trovare il file della parte
# 85aadec4
ui-assembly-edit-double-click-its-row-to-open = Fai doppio clic sulla riga per aprire la parte
# 9dc9a55d
ui-assembly-edit-double-click-to-open-the-assembly = Fai doppio clic sulla riga per aprire l'assieme
# ce54f0e2
ui-assembly-edit-component = Componente
# db5606c9
ui-assembly-edit-mates = Accoppiamenti
# 8d444ce0
ui-assembly-edit-isolate = Isola
# 57fd7a0c
ui-assembly-edit-selected = Selezione
# 0b3ce4ee
ui-assembly-edit-shift-click-adds-esc-clears = Maiusc-clic aggiunge · Esc deseleziona
# a150ce22
ui-assembly-edit-components = Componenti
# e8da2403
ui-assembly-edit-assembly-empty = Assieme · vuoto
# f692a9d3
ui-assembly-edit-parts-saved-to-a-file-go = Inserisci parti salvate in un file
# 1dd14ef8
ui-assembly-edit-insert-components = Inserisci componenti
# 9813fafb
ui-assembly-edit-definition = Definizione
# d1e90a55
ui-assembly-edit-n-fixed-fixed = { $n } · fissi: { $fixed }
# 86aa4056
ui-assembly-edit-n-fixed-and-suppressed = { $n } · fissi: { $fixed } · soppressi: { $suppressed }
# f4256187
ui-assembly-edit-count-suppressed-suppressed = { $count } · soppressi: { $suppressed }
# 8885d998
ui-assembly-edit-assembly-components-mates = Assieme · { $components ->
    [one] { $components } componente
   *[other] { $components } componenti
} · { $mates ->
    [one] { $mates } accoppiamento
   *[other] { $mates } accoppiamenti
}
# 5139f1d9
ui-assembly-edit-select-a-component-or-a-mate = Seleziona un componente o un accoppiamento per vederlo qui
# 920e413c
ui-assembly-edit-status = Stato
# fd550560
ui-assembly-edit-whole = Intero
# d3382f4b
ui-assembly-edit-flat-face-a = Faccia piana { $a }
# 3fc0eb5a
ui-assembly-edit-flat-face = Faccia piana
# d041c597
ui-assembly-edit-round-face-radius = Faccia circolare Ø{ $radius }
# d45544d6
ui-assembly-edit-tapered-face = Faccia rastremata
# 664c570b
ui-assembly-edit-round-edge-radius = Spigolo circolare Ø{ $radius }
# 2f86956b
ui-assembly-edit-edge-along-trim-start-matches = Spigolo parallelo a { $trim_start_matches }
# 88422335
ui-assembly-edit-straight-edge = Spigolo rettilineo
# aaabb660
ui-assembly-edit-vertex = Vertice
# 0a14752a
ui-assembly-edit-ball-radius = Sfera Ø{ $radius }
# fc853d2d
ui-assembly-edit-label-a-of-first-b-of = { $label }: { $a } di { $first } ↔ { $b } di { $second }
# ab6b0899
ui-assembly-edit-over-defines = Sovradefinisce
# 1de301d3
ui-assembly-edit-re-attach = Riaggancia
