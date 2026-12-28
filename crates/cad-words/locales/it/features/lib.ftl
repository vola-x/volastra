### features/lib.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 53055f2c
features-lib-its-end-is-no-length = La fine non usa una distanza
# 95bf8100
features-lib-an-extrude-of-0-mm-makes = La profondità di un'estrusione deve essere maggiore di 0 mm
# 9abb2092
features-lib-a-radius-of-value-mm-is = Il raggio deve essere maggiore di 0, ma è { $value } mm
# 6efee061
features-lib-a-chamfer-of-value-mm-is = Lo smusso deve essere maggiore di 0, ma è { $value } mm
# 789cbafd
features-lib-walls-value-mm-thick-are-no = Lo spessore di parete deve essere maggiore di 0, ma è { $value } mm
# 318bef17
features-lib-a-draft-of-value-is-no = L'angolo di sformo deve essere maggiore di 0°, ma è { $value }°
# 19562fb7
features-lib-it-goes-through-all-it-has = Un foro Passante non ha una profondità
# dee1e23c
features-lib-a-hole-value-mm-deep-is = La profondità del foro deve essere maggiore di 0, ma è { $value } mm
# cc6a7493
features-lib-it-has-no-second-direction = Questa funzione non ha una seconda direzione
# 17d5ecb0
features-lib-instances-0-mm-apart-are-one = Istanze a 0 mm di distanza sarebbero nella stessa posizione
# 96c6e550
features-lib-a-turn-of-value-is-no = L'angolo deve essere maggiore di 0°, ma è { $value }°
# 6f3ed007
features-lib-it-moves-along-nothing-it-has = Non è selezionato nulla lungo cui spostare, quindi non c'è una distanza
# 7bcaecd2
features-lib-it-turns-nothing-it-has-no = Questa funzione non ruota, quindi non ha un angolo
# 4e1d43d1
features-lib-p-cannot-follow-a-variable = { $p } non può seguire una variabile
# f6eaa2c2
features-lib-it-scales-along-no-line-through = Non c'è una linea lungo cui scalare
# b32d7e8d
features-lib-it-turns-about-no-line-through = Non c'è una linea attorno a cui ruotare
# 082b1fcb
features-lib-its-second-end-is-no-length = La seconda fine non usa una distanza
# ea96a34b
features-lib-its-end-is-no-offset = La fine non usa un offset
# 9640cfcb
features-lib-its-second-end-is-no-offset = La seconda fine non usa un offset
# 45cbdc4f
features-lib-its-start-is-no-offset = L'inizio non usa un offset
# d8fb65c4
features-lib-it-has-no-draft = Questa funzione non ha uno sformo
# 42d1b6b5
features-lib-it-has-no-wall = Questa funzione non ha una parete sottile
# 9e279d95
features-lib-it-turns-one-way-it-has = Questa rivoluzione va in una sola direzione, quindi non ha un secondo angolo
# 6b058798
features-lib-a-revolve-of-value-is-no = L'angolo di rivoluzione deve essere maggiore di 0°, ma è { $value }°
# 1e1e43e3
features-lib-a-size-of-value-is-less = La dimensione deve essere 0 o più, non { $value }. Con 0 si usa il valore della lamiera.
# bd0c2d15
features-lib-p-is-not-a-dimension = { $p } non è una quota
# 1d65ada3
features-lib-the-sketch-cannot-be-solved-with = Impossibile risolvere lo schizzo con una quota di { $value }{ $unit }
# dd559879
features-lib-an-argument-must-be-a-number = Un argomento deve essere un numero
# 95e9e082
features-lib-a-pattern-can-make-at-most = Una ripetizione può creare al massimo { $assembly } componenti. Riduci il numero o copia meno componenti.
# 72ef2aa2
features-lib-its-spacing-must-be-more-than = La spaziatura deve essere maggiore di 0
# 345658de
features-lib-a-pattern-round-an-axis-has = Una ripetizione circolare non ha una spaziatura
# 7f2b2131
features-lib-its-angle-must-be-more-than = L'angolo deve essere maggiore di 0° e al massimo 360°
# 225070e6
features-lib-a-pattern-along-a-direction-has = Una ripetizione lineare non ha un angolo
# 327dc787
features-lib-a-pattern-of-one-direction-has = Questa ripetizione non ha una direzione 2
# d02b980e
features-lib-value-instances-is-no-count = Il numero di istanze deve essere un numero intero, non { $value }
# e0ecef9f
features-lib-something-it-uses-failed = un elemento che usa non è riuscito
# 13e8ec47
features-lib-what-it-builds-on-did-not = Impossibile costruire una funzione usata
# 926ab21e
features-lib-suppressed-with-what-it-reads = soppresso, perché qualcosa che usa è soppresso
# cb0b8d79
features-lib-what-it-is-on-or-takes = Una funzione che usa è soppressa
# 94616286
features-lib-its-sketch-did-not-build-message = Impossibile costruire lo schizzo: { $message }
# e75f6113
features-lib-missing-geometry = geometria mancante
# e00c2267
features-lib-something-it-was-given-is-gone = Una faccia o uno spigolo selezionato non esiste più.
# adce33d1
features-lib-name-only-deletes-surfaces-delete-a = { $name } elimina solo superfici. Elimina un pezzo di un solido per { $to ->
    [mirror] specchiare
   *[pattern] ripetere
} il taglio.
# e043671f
features-lib-name-only-splits-the-body-delete = { $name } si limita a dividere il corpo. Elimina un suo pezzo per { $to ->
    [mirror] specchiare
   *[pattern] ripetere
} il taglio.
# 3c3398d1
features-lib-name-takes-nothing-off-the-main = { $name } non rimuove nulla dal corpo principale, quindi non c'è nulla da { $to ->
    [mirror] specchiare
    *[pattern] ripetere
}.
# 4a11621c
features-lib-takes-nothing-away = nulla rimosso
# b9aa0c0f
features-lib-a-curve-edge-or-point-it = Una curva, uno spigolo o un punto selezionato non esiste più.
# 571b5698
features-lib-a-curve-or-edge-it-was = Una curva o uno spigolo usato non esiste più.
# c5d2d310
features-lib-a-sketch-it-uses-did-not = Impossibile costruire uno schizzo usato da questa funzione. { UPPER_FIRST($message) }
# e241b9e9
features-lib-empty-sketch = schizzo vuoto
# 2d0f46ad
features-lib-its-sketch-has-nothing-to-extrude = Lo schizzo non contiene nulla da estrudere
# 2cc72613
features-lib-a-surface-extrude-takes-the-whole = Un'estrusione di superficie usa l'intero schizzo, non le regioni
# 651706dd
features-lib-a-surface-revolve-takes-the-whole = Una rivoluzione di superficie usa l'intero schizzo, non le regioni
# 02e21a20
features-lib-a-surface-sweep-takes-the-whole = Uno sweep di superficie usa l'intero schizzo, non le regioni
# ce0b01e1
features-lib-a-surface-base-flange-takes-the = Una flangia base di superficie usa l'intero schizzo, non le regioni
