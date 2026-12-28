### engine/import.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# e1002daf
engine-import-choose-a-file-first = Scegli prima un file
# 09b34965
engine-import-path-is-not-there-any-more = { $path } non esiste più
# ee95bf39
engine-import-path-is-over-2-gb = { $path } supera i 2 GB, la dimensione massima di un file importabile. Esportalo di nuovo con meno corpi o in più file.
# f2484d06
engine-import-a-reference-is-gone = un riferimento non esiste più
# e0b1cbf6
engine-import-references-are-gone = alcuni riferimenti non esistono più
# 4d032c57
engine-import-a-body-it-deletes-is-gone = un corpo da eliminare non esiste più
# 878f3950
engine-import-listed-are-gone = { $count ->
    [one] { $listed } non esiste più. Nessuna funzione precedente crea questo elemento.
    *[other] { $listed } non esistono più. Nessuna funzione precedente li crea.
}
# 34a15bcd
engine-import-its-body-was-deleted = il suo corpo è stato eliminato
# 9ad4d7da
engine-import-it-builds-on-b-which-by = Questa funzione usa { $body }, che { $feature } elimina prima nell'albero.
# 1518685f
engine-import-its-body-is-gone = il suo corpo non esiste più
# ff35d030
engine-import-its-edges-were-on-key-gone = Gli spigoli usati erano su { $key }, che non è più nel file aggiornato. Modifica la funzione e selezionali di nuovo.
# 24c77e89
engine-import-it-was-built-on-key-gone = Questa funzione usa { $key }, che non è più nel file aggiornato. Modificala e seleziona un altro elemento.
# a436f4db
engine-import-its-body-was-unticked = il suo corpo è stato deselezionato
# c9de1980
engine-import-its-edges-were-on-key-unticked = Gli spigoli usati erano su { $key }, che ora è deselezionato in { $maker }.
# d05cdce6
engine-import-it-was-built-on-key-unticked = Questa funzione usa { $key }, che ora è deselezionato in { $maker }.
# 18b15615
engine-import-its-what-on-body-was-not = Una geometria usata su { $body } ({ $what }) non è stata trovata nel file aggiornato ({ $reason }). Modifica la funzione e selezionala di nuovo.
# a338366b
engine-import-its-what-on-body-was-not-sketch = Una geometria usata su { $body } ({ $what }) non è stata trovata nel file aggiornato ({ $reason }). Modifica lo schizzo e selezionala di nuovo.
# ed1f7c5d
engine-import-faces-on = { $n ->
    [one] { $n } faccia
   *[other] { $n } facce
} su { $bodies }
# c67559a8
engine-import-edges-on = { $n ->
    [one] { $n } spigolo
   *[other] { $n } spigoli
} su { $bodies }
# 12bd07aa
engine-import-vertices-on = { $n ->
    [one] { $n } vertice
   *[other] { $n } vertici
} su { $bodies }
# eb46875d
engine-import-count-of-its-references-were-not = { $count } riferimenti non sono stati trovati nel file aggiornato ({ $listed }). Modifica la funzione e selezionali di nuovo.
# 1bdf4fd6
engine-import-count-of-its-references-were-not-sketch = { $count } riferimenti non sono stati trovati nel file aggiornato ({ $listed }). Modifica lo schizzo e selezionali di nuovo.
# 2008e76d
engine-import-pick-the-file-to-import = Scegli il file da importare
# 71d1f65a
engine-import-that-is-not-an-import = Non è un'Importazione
# 67bdf46e
engine-import-label-cannot-become-another-feature-make = { $label } non può diventare un'altra funzione. Creane invece una nuova.
# e174bc7c
engine-import-path-is-not-in-dir-any = { $path } non è più in { $dir }
# 29a01d3d
engine-import-key-is-not-in-the-file = { $key } non è più nel file
# 8b83e705
engine-import-the-kind-could-not-be-measured = { $kind ->
    [edge] impossibile misurare lo spigolo
    [vertex] impossibile misurare il vertice
   *[face] impossibile misurare la faccia
}
# 418c11e8
engine-import-key-could-not-be-read = impossibile leggere { $key }
