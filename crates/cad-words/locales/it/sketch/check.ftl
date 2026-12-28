### sketch/check.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# fe55bd22
sketch-check-overlap = sovrapposizione
# 54d5dbf0
sketch-check-gap = interruzione
# f23447ee
sketch-check-open-end = estremità aperta
# f38c764c
sketch-check-branch = diramazione
# ebab12f8
sketch-check-no-size = dimensione nulla
# d916ba52
sketch-check-crossing = incrocio
# 983f43b0
sketch-check-a-gap-of-units-keeps-its = un'interruzione di { $units } lascia aperto il contorno
# 8d9d54f6
sketch-check-it-has-no-closed-outline = non ha un contorno chiuso
# defbdf10
sketch-check-no-solid-why-close-it-in = Nessun solido: { $why }. Chiudi il contorno nello schizzo, oppure crea una superficie (U).
# 97190480
sketch-check-no-solid-its-lines-are-all = Non può creare un solido, perché tutte le linee sono di costruzione. Nello schizzo, selezionale e fai clic su Costruzione.
# ab7e286c
sketch-check-it-has-a-curve-of-no = Una curva non ha una lunghezza e può impedire la creazione del solido. Eliminala nello schizzo.
# f471f4e1
sketch-check-curves-of-it-lie-on-each = Alcune curve si sovrappongono e possono impedire la creazione del solido. Eliminane una nello schizzo.
# a82ba66f
sketch-check-count-curves-of-no-size = { $count ->
    [one] { $count } curva senza lunghezza
    *[other] { $count } curve senza lunghezza
}
# 99171b53
sketch-check-count-overlaps = { $count ->
    [one] { $count } sovrapposizione
   *[other] { $count } sovrapposizioni
}
# 075cfc92
sketch-check-count-gaps = { $count ->
    [one] { $count } interruzione
   *[other] { $count } interruzioni
}
# 9c368578
sketch-check-count-open-ends = { $count ->
    [one] { $count } estremità aperta
   *[other] { $count } estremità aperte
}
# 0429f8c6
sketch-check-count-self-intersections = { $count ->
    [one] { $count } autointersezione
   *[other] { $count } autointersezioni
}
# d5d3fa1f
sketch-check-count-branches = { $count ->
    [one] { $count } diramazione
   *[other] { $count } diramazioni
}
# 007db460
sketch-check-first-then = { $first } · { $then }
# cff462bb
sketch-check-its-outline-is-open-ends = il contorno è aperto ({ $ends })
# 7c61bb1e
sketch-check-its-open-curves-ends-are = Le curve aperte ({ $ends }) vengono ignorate. Si usa solo il contorno chiuso.
