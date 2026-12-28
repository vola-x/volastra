### ui/pdm-interfaces.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 3a642d39
ui-pdm-interfaces-add-part-first = Fügen Sie zuerst { $part } zu { -pdm } hinzu. Dieses Teil verwendet daraus { $item }.
# 93d8f4fb
ui-pdm-interfaces-commit-part-first = Die von diesem Teil verwendete Version von { $item } ist in keiner Version von { $part }. Aktualisieren Sie { $item } in diesem Teil oder committen Sie zuerst { $part }.
# d84a5c25
ui-pdm-interfaces-it-changed-commit-again = Das Teil wurde während des Sendens geändert. Committen Sie es erneut.
# 2f0641b0
ui-pdm-interfaces-uses-items = verwendet { $items }
# d4b9888c
ui-pdm-interfaces-item-changed-since = { $item } (v{ $number }, seither geändert)
# 5efa4cb2
ui-pdm-interfaces-must-be-updated = seine Kopie von { $items } muss aktualisiert werden
# 41a5a063
ui-pdm-interfaces-update-items-in-title = { $items } in { $title } aktualisieren
# e9018a2d
ui-pdm-interfaces-has-changed-since = { $part } hat sich seitdem geändert. Bearbeiten Sie { $title } in einer Baugruppe mit { $part }, klicken Sie auf „Aktualisieren“ und committen Sie es dann.
# 5ebce9a6
ui-pdm-interfaces-no-longer-offers = { $part } hat { $items } nicht mehr in seiner Schnittstelle. Fügen Sie es wieder hinzu und committen Sie { $part }, oder trennen Sie die Verbindung in { $title } und committen Sie das.
# 58b88cd2
ui-pdm-interfaces-interface-used-by = Schnittstelle, verwendet von { $title }
# 1b85bf62
ui-pdm-interfaces-n-released-parts-use-the-old = { $n ->
    [one] { $n } freigegebenes Teil verwendet die alte Schnittstelle
    *[other] { $n } freigegebene Teile verwenden die alte Schnittstelle
}
# 3172d150
ui-pdm-interfaces-parts-use-the-old-interface = { $n ->
    [one] { $n } freigegebenes Teil verwendet die alte Schnittstelle von { $part }
   *[other] { $n } freigegebene Teile verwenden die alte Schnittstelle von { $part }
}
# a932fa62
ui-pdm-interfaces-update-and-release-them-too = { $n ->
    [one] Das Teil passt möglicherweise nicht mehr zu { $part }. Wenn es passen muss, aktualisieren Sie es und geben Sie es ebenfalls frei.
    *[other] Die Teile passen möglicherweise nicht mehr zu { $part }. Wenn sie passen müssen, aktualisieren Sie sie und geben Sie sie ebenfalls frei.
}
# b276eb4e
ui-pdm-interfaces-part-at-revision = { $title } { $revision }
# 778802a2
ui-pdm-interfaces-n-parts-in-other-projects = { $n ->
    [one] { $n } Teil in einem Projekt, in dem Sie nicht Mitglied sind
   *[other] { $n } Teile in Projekten, in denen Sie nicht Mitglied sind
}
