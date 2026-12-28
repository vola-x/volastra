### engine/calls.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 64b5cfee
engine-calls-it-needs-its-id-type-one = Digita un valore per { $id }
# 56ff59d2
engine-calls-tool-has-no-input = { $count ->
    [0] { $tool } non ha un input chiamato { $id }. Questo strumento non ha input.
    *[other] { $tool } non ha un input chiamato { $id }. Usa uno di questi: { $ids }.
}
# 0a6a389e
engine-calls-tool-has-no-number = { $count ->
    [0] { $tool } non ha un numero chiamato { $id }. Questo strumento non ha numeri.
    *[other] { $tool } non ha un numero chiamato { $id }. Usa uno di questi: { $ids }.
}
# dcf486b1
engine-calls-tool-has-no-option = { $count ->
    [0] { $tool } non ha un'opzione chiamata { $id }. Questo strumento non ha opzioni.
    *[other] { $tool } non ha un'opzione chiamata { $id }. Usa una di queste: { $ids }.
}
# 092cd3a9
engine-calls-tool-option-takes = { $id } di { $tool } non può essere { $value }. Usa uno di questi: { $ids }.
# a86ef25c
engine-calls-pick-the-surfaces-to-knit = Seleziona le superfici da cucire
# 79ac71b5
engine-calls-there-are-no-bodies-to-delete = Non ci sono corpi da eliminare
# 5c5abce3
engine-calls-pick-the-bodies-to-delete = Seleziona i corpi da eliminare
# af40bff2
engine-calls-there-is-no-solid-to-shell = Non c'è nessun solido da svuotare
# 9c91eab3
engine-calls-to-open = da aprire
# e68e8c30
engine-calls-to-keep-solid = da mantenere piene
# f725d3d1
engine-calls-for-the-walls-to-follow = che le pareti devono seguire
# ab8717e6
engine-calls-pick-faces-of-the-body-it-opens = Seleziona le facce del corpo da svuotare
# 1e190280
engine-calls-there-is-no-solid-to-draft = Non c'è nessun solido da sformare
# 06eac4a7
engine-calls-to-draft = da sformare
# 0ab6219f
engine-calls-pick-the-neutral-plane = Seleziona il piano neutro
# 9a62fc8d
engine-calls-for-the-neutral-plane = per il piano neutro
# 3c25eda3
engine-calls-there-are-no-bodies-to-combine = Non ci sono corpi da combinare
# ad0aee52
engine-calls-pick-the-main-body = Seleziona il corpo principale
# 78ad5899
engine-calls-there-is-nothing-to-mirror = Non c'è nulla da specchiare
# 3ae9e2b0
engine-calls-pick-the-plane-to-mirror-about = Seleziona il piano rispetto a cui specchiare
# a813eef7
engine-calls-there-is-nothing-to-copy = Non c'è nulla da copiare
# 050991d3
engine-calls-pick-the-direction = Seleziona la direzione
# 7b503fe2
engine-calls-pick-direction-2 = Seleziona la Direzione 2
# 5e1f672e
engine-calls-pick-the-axis = Seleziona l'asse
# 023445e3
engine-calls-there-are-no-bodies-to-move = Non ci sono corpi da spostare
# 2eab6aff
engine-calls-the-faces-and-edges-to-move = le facce e gli spigoli da spostare
# b5422ad3
engine-calls-pick-the-bodies-to-move-or = Seleziona i corpi da spostare o copiare
# d563cc11
engine-calls-pick-what-it-moves-along-an = Seleziona uno spigolo, un asse o un piano lungo cui spostare
# 2ed03a82
engine-calls-pick-the-point-it-moves-from = Seleziona il punto da cui spostare
# c844e134
engine-calls-pick-the-point-it-moves-to = Seleziona il punto in cui spostare
# 827973c6
engine-calls-pick-faces-and-edges-of-one = Seleziona facce e spigoli di un solo corpo
# 7c3a1a2d
engine-calls-pick-what = Seleziona { $what }
# 0db22d46
engine-calls-there-are-no-bodies-to-scale = Non ci sono corpi da scalare
# 34a82480
engine-calls-the-faces-and-edges-to-scale = le facce e gli spigoli da scalare
# 857af4b5
engine-calls-pick-the-bodies-to-scale = Seleziona i corpi da scalare
# 4838668e
engine-calls-pick-the-point-it-scales-about = Seleziona il punto attorno a cui scalare
# a3680015
engine-calls-pick-the-profile-to-extrude = Seleziona il profilo da estrudere
# e883533e
engine-calls-pick-the-plane-it-starts-on = Seleziona il piano di partenza
# 01b92ff3
engine-calls-pick-the-vertex-it-ends-at = Seleziona il vertice finale
# c5f967bd
engine-calls-pick-the-face-it-ends-at = Seleziona la faccia finale
# dde6a92c
engine-calls-pick-the-body-it-ends-at = Seleziona il corpo finale
# 5694a790
engine-calls-pick-the-profile-to-turn = Seleziona il profilo della rivoluzione
# 383ac748
engine-calls-pick-the-axis-to-turn-about = Seleziona l'asse di rotazione
# b39b3418
engine-calls-pick-the-profile-to-sweep = Seleziona il profilo dello sweep
# 29bdfc6c
engine-calls-no-solid-body-is-under-the = Sotto i fori non c'è alcun corpo solido
# 5fec6713
engine-calls-size-is-not-an-iso-metric = { $size } non è una misura ISO metrica
# ef98b651
engine-calls-click-on-the-face-where-each = Fai clic su una faccia per posizionare ogni foro
# 0c69caa8
engine-calls-pick-the-face-the-holes-go = Seleziona la faccia per i fori
# 53f89aa4
engine-calls-the-holes-go-on = su cui vanno i fori
# 85e38313
engine-calls-holes-go-on-a-flat-face = Seleziona una faccia piana per i fori
# b1a0ad2b
engine-calls-there-is-no-solid-to-chamfer = Non c'è nessun solido da smussare
# 74c78a19
engine-calls-there-is-no-solid-to-round = Non c'è nessun solido da raccordare
# 6858cf11
engine-calls-it-chamfers-no-edges-pick-some = Seleziona gli spigoli da smussare
# 5b84ee42
engine-calls-it-rounds-no-edges-pick-some = Seleziona gli spigoli da raccordare
# ae271579
engine-calls-the-part-has-nothing-built-yet = La parte non ha ancora nulla di costruito
# 13f423c8
engine-calls-its-param-cannot-follow-a-variable = { $param } non può usare una variabile. Digita un numero.
