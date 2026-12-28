### ui/pdm-interfaces.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 3a642d39
ui-pdm-interfaces-add-part-first = Aggiungi prima { $part } a { -pdm }. Questa parte usa il suo { $item }.
# 93d8f4fb
ui-pdm-interfaces-commit-part-first = La versione di { $item } usata da questa parte non è in alcuna versione di { $part }. Aggiorna { $item } in questa parte oppure esegui prima il commit di { $part }.
# d84a5c25
ui-pdm-interfaces-it-changed-commit-again = La parte è cambiata durante l'invio. Esegui di nuovo il commit.
# 2f0641b0
ui-pdm-interfaces-uses-items = usa { $items }
# d4b9888c
ui-pdm-interfaces-item-changed-since = { $item } (v{ $number }, modificato in seguito)
# 5efa4cb2
ui-pdm-interfaces-must-be-updated = la sua copia di { $items } deve essere aggiornata
# 41a5a063
ui-pdm-interfaces-update-items-in-title = Aggiorna { $items } in { $title }
# e9018a2d
ui-pdm-interfaces-has-changed-since = { $part } è cambiato da allora. Modifica { $title } in un assieme con { $part }, fai clic su Aggiorna, poi esegui il commit.
# 5ebce9a6
ui-pdm-interfaces-no-longer-offers = { $part } non ha più { $items } nella sua interfaccia. Aggiungilo di nuovo ed esegui il commit di { $part } oppure interrompi il collegamento in { $title } ed esegui il commit di quello.
# 58b88cd2
ui-pdm-interfaces-interface-used-by = interfaccia usata da { $title }
# 1b85bf62
ui-pdm-interfaces-n-released-parts-use-the-old = { $n ->
    [one] { $n } parte rilasciata usa la vecchia interfaccia
    *[other] { $n } parti rilasciate usano la vecchia interfaccia
}
# 3172d150
ui-pdm-interfaces-parts-use-the-old-interface = { $n ->
    [one] { $n } parte rilasciata usa la vecchia interfaccia di { $part }
   *[other] { $n } parti rilasciate usano la vecchia interfaccia di { $part }
}
# a932fa62
ui-pdm-interfaces-update-and-release-them-too = { $n ->
    [one] La parte potrebbe non combaciare più con { $part }. Se deve combaciare, aggiorna e rilascia anche quella.
    *[other] Le parti potrebbero non combaciare più con { $part }. Se devono combaciare, aggiorna e rilascia anche quelle.
}
# b276eb4e
ui-pdm-interfaces-part-at-revision = { $title } { $revision }
# 778802a2
ui-pdm-interfaces-n-parts-in-other-projects = { $n ->
    [one] { $n } parte in un progetto di cui non fai parte
   *[other] { $n } parti in progetti di cui non fai parte
}
