### features/dressup.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 765cb39b
features-dressup-all-of-n = { $n ->
    [1] il suo spigolo
   *[other] tutti i suoi { $n } spigoli
}
# 330cf4a8
features-dressup-on-body = {" "}su { $body }
# 3d81eb87
features-dressup-the-radius-does-not-fit = il raggio non è compatibile
# 71415429
features-dressup-the-radius-mm-does-not-fit = Con un raggio di { $radius } mm non è possibile raccordare { $edges }{ $on }.
# c8dad8ea
features-dressup-a-radius-mm-fillet-makes-a-broken = Un raccordo di { $radius } mm non è possibile qui{ $on }. Prova un altro raggio, meno spigoli oppure gli spigoli oltre l'angolo in cui l'arrotondamento si ferma.
# 9758fcce
features-dressup-the-size-does-not-fit = la misura non è compatibile
# 54c80fd2
features-dressup-the-size-mm-chamfer-does-not-fit = Con uno smusso di { $size } mm non è possibile smussare { $edges }{ $on }.
# 4b98a990
features-dressup-no-edges = nessuno spigolo
# 326fbe2f
features-dressup-the-edge-it-rounds = Uno spigolo selezionato
# 326fbe2f
features-dressup-the-edge-it-chamfers = Uno spigolo selezionato
# e75f6113
features-dressup-missing-geometry = geometria mancante
# e00c2267
features-dressup-something-it-was-given-is-gone = Una faccia o uno spigolo selezionato non esiste più.
# 975999e9
features-dressup-sheet-metal = lamiera
# 49ac0b6c
features-dressup-on-sheet-metal-a-tool-goes = Sulla lamiera, seleziona gli spigoli corti nello spessore da { $tool ->
    [fillet] raccordare
   *[chamfer] smussare
}. Lungo la faccia, la lamiera non sarebbe più sviluppabile.
# b79e617b
features-dressup-that-tool-would-not-stay-square = { $tool ->
    [fillet] Questo raccordo
    *[chamfer] Questo smusso
} non sarebbe perpendicolare alla lamiera, quindi il corpo non potrebbe più essere sviluppato
# 63d3cd29
features-dressup-no-radius = nessun raggio
# e50ce47e
features-dressup-a-fillets-radius-must-be-more = Il raggio del raccordo deve essere maggiore di 0
# b64ce0bc
features-dressup-each-edge-needs-its-radii = Ogni spigolo richiede un raggio
# 5b84ee42
features-dressup-it-rounds-no-edges-pick-some = Seleziona gli spigoli da raccordare
# d0b5b7be
features-dressup-on-sheet-metal-a-fillet-keeps = Sulla lamiera, un raccordo deve avere lo stesso raggio per tutta la lunghezza
# 30014048
features-dressup-does-not-build = impossibile da costruire
# 84b4a5df
features-dressup-the-fillet-could-not-be-built = Impossibile costruire il raccordo
# ebab12f8
features-dressup-no-size = nessuna misura
# ccb6e9ad
features-dressup-a-chamfers-size-must-be-more = La dimensione dello smusso deve essere maggiore di 0
# 9b756000
features-dressup-a-chamfers-angle-is-less-than = L'angolo dello smusso deve essere minore di 90°
# 6858cf11
features-dressup-it-chamfers-no-edges-pick-some = Seleziona gli spigoli da smussare
# 04af2199
features-dressup-the-chamfer-could-not-be-built = Impossibile costruire lo smusso
# f7fc4877
features-dressup-no-corner-to-round = nessuno spigolo vivo da raccordare
# f0b27f23
features-dressup-the-faces-meet-smoothly-along-so = Le facce si raccordano senza spigolo lungo { $edges }{ $on }. Seleziona spigoli in cui le facce si incontrano ad angolo.
