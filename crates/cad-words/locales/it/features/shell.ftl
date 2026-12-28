### features/shell.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d5435770
features-shell-no-faces = nessuna faccia
# e75f6113
features-shell-missing-geometry = geometria mancante
# e00c2267
features-shell-something-it-was-given-is-gone = Una faccia o uno spigolo selezionato non esiste più.
# 30014048
features-shell-does-not-build = impossibile da costruire
# 88b25116
features-shell-no-thickness = nessuno spessore
# 21f3b5cd
features-shell-a-shell-needs-a-thickness = Uno svuotamento richiede uno spessore
# d8d2ea60
features-shell-pick-the-faces-to-open = Seleziona le facce da aprire
# d433effb
features-shell-a-shell = Uno svuotamento
# 43c0be78
features-shell-not-a-solid = non è un solido
# c427a256
features-shell-shell-works-on-a-solid-body = Svuota funziona solo su un corpo solido
# 67df7d72
features-shell-does-not-fit = non ci sta
# 54abd87d
features-shell-walls-fmt-mm-thick-do-not = Pareti spesse { $fmt } mm non stanno in questo corpo
# 4214e9a7
features-shell-the-geometry-would-not-build = impossibile costruire la geometria
# ed4d64e5
features-shell-shell-could-not-make-walls-fmt = Svuota non ha potuto creare pareti di { $fmt } mm dalle facce a forma libera di questo corpo, perché i loro offset non si incontrano
# ca97181c
features-shell-the-walls-do-not-fit-in = Le pareti non stanno in questo corpo
# 2dd64a69
features-shell-no-angle = nessun angolo
# 8d3d4266
features-shell-its-angle-is-not-a-number = L'angolo non è un numero. Controlla le variabili usate.
# 26f72338
features-shell-a-draft-needs-an-angle = Uno sformo richiede un angolo
# b4e1b307
features-shell-too-small = troppo piccolo
# a6d83b5a
features-shell-a-draft-under-0-0058-leaves = Lo sformo deve essere di almeno 0,0058°. Uno più piccolo non cambierebbe le facce.
# da0c12f8
features-shell-too-steep = troppo inclinato
# 5a75d107
features-shell-a-draft-angle-is-less-than = L'angolo di sformo deve essere minore di 89°
# 73fb558d
features-shell-pick-the-faces-to-draft = Seleziona le facce da sformare
# efa1ce84
features-shell-a-draft = Uno sformo
# f33a7c39
features-shell-draft-works-on-a-solid-body = Sformo funziona solo su un corpo solido
# 8be8d8d9
features-shell-neutral-drafted = faccia neutra selezionata
# 5524d000
features-shell-the-neutral-planes-face-is-not = Alla faccia del piano neutro stesso non si può applicare uno sformo
# 0bdb6d8f
features-shell-does-not-draft = sformo non riuscito
# 9cf35a51
features-shell-a-face-that-comes-to-a = Non si può applicare uno sformo a una faccia che termina a punta lontano dal piano neutro, come la punta di un cono
# b8accf57
features-shell-the-draft-could-not-be-built = Impossibile costruire lo sformo
# 206fa4c5
features-shell-a-face-cannot-be-drafted-about = Non si può applicare uno sformo a una faccia rispetto a questo piano neutro. È parallela al piano oppure l'angolo è troppo ripido.
# 52d56702
features-shell-these-faces-do-not-draft-a = Impossibile applicare lo sformo a queste facce. Una faccia è parallela al piano neutro oppure l'angolo è troppo ripido.
# 6cf6010a
features-shell-the-face-it-opens = Una faccia selezionata
# 6cf6010a
features-shell-the-face-it-drafts = Una faccia selezionata
# ce635c4e
features-shell-shell = svuotamento
# 29149f18
features-shell-shell-could-not-make-walls-tight = Svuota non ha potuto creare pareti spesse { $thickness } mm. { $count ->
    [one] { $count } faccia è troppo curva
    *[other] { $count } facce sono troppo curve
}, con un raggio minimo di { $radius } mm. Le pareti devono essere più sottili.
# fc519e35
features-shell-not-outward = le pareti devono andare verso l'interno
# 4be42733
features-shell-faces-kept-solid-need-walls-inward = Per mantenere piene alcune facce, le pareti devono andare verso l'interno
# 2b33f4c9
features-shell-the-face-it-keeps-solid = La faccia che mantiene piena
# e22f8ce5
features-shell-the-face-the-walls-follow = La faccia seguita dalle pareti
# 8454a33a
features-shell-on-another-body-than-the = Questa faccia è su un corpo diverso da quello delle facce aperte
# d3f7f81f
features-shell-it-is-picked-in-another-box = Questa faccia è selezionata anche in un'altra casella. Seleziona ogni faccia in una sola casella.
# 8c49b651
features-shell-the-faces-round-what-stays-solid = Le pareti non possono passare sotto le facce mantenute piene. Le facce circostanti non possono essere estese per coprirle.
# c43423ce
features-shell-a-face-it-opens-is-grown = Una faccia aperta è interessata dalle facce mantenute piene. Apri un'altra faccia.
# 1b6979bc
features-shell-the-walls-do-not-make-one = Le pareti sotto le facce mantenute piene non formano un unico solido
