### ui/pdm-tree.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 5832b077
ui-pdm-tree-label-is-what-is-being-committed = { $label } ist das Objekt, das Sie committen, und kann deshalb nicht ausgelassen werden
# 3f02cdba
ui-pdm-tree-label-uses-new-which-is-not = { $label } verwendet { $new }, das noch nicht in { -pdm } ist und deshalb ebenfalls committet werden muss
# 576b3a4f
ui-pdm-tree-no-add-to-imbrex-is-open = Das Fenster „Zu { -pdm } hinzufügen“ ist nicht geöffnet
# 32efb6bf
ui-pdm-tree-wait-for-going-to-finish = Warten, bis { $going } fertig ist
# 50ce1cc4
ui-pdm-tree-going-and-what-it-uses-are = { $going } und die verwendeten Objekte werden { $what ->
    [committed] committet
    *[added] zu { -pdm } hinzugefügt
}. { $then ->
    [commit] Committen Sie { $name }, wenn das fertig ist.
    *[add] Fügen Sie { $name } hinzu, wenn das fertig ist.
}
# fba9b270
ui-pdm-tree-show-progress = Fortschritt zeigen
# 33d853b7
ui-pdm-tree-imbrex-is-offline = { -pdm } ist offline
# 5f7668ed
ui-pdm-tree-vn-no-changes = v{ $n }, keine Änderungen
# c3ff845c
ui-pdm-tree-rev-label-as-it-is = Rev. { $label }, nicht geändert
# 3dca99fd
ui-pdm-tree-vn-as-it-is = v{ $n }, nicht geändert
# 99f905fd
ui-pdm-tree-as-it-is = Nicht geändert
# eaa8d0ee
ui-pdm-tree-count-changes = { $count ->
    [one] { $count } Änderung
   *[other] { $count } Änderungen
}
# 28925565
ui-pdm-tree-saved-changes = gespeicherte Änderungen
# fcd62139
ui-pdm-tree-vn-changes = v{ $v } · { $changes }
# 3a81f2b9
ui-pdm-tree-new-version-changes = Neue Version · { $changes }
# 5e589942
ui-pdm-tree-reading-what-changed-in-name = Es wird geprüft, was sich in { $name } geändert hat. Warten Sie einen Moment.
# 8f487955
ui-pdm-tree-could-not-read-whether-name-changed = Es konnte nicht geprüft werden, ob { $name } geändert wurde: { NO_STOP($why) }. Schließen Sie dies und committen Sie erneut.
# 41fb4f6c
ui-pdm-tree-could-not-read-whether-name-offline = Es konnte nicht geprüft werden, ob { $name } geändert wurde: { NO_STOP($why) }. Committen Sie, wenn { -pdm } wieder verfügbar ist.
# 80ec8c65
ui-pdm-tree-nothing-to-commit-no-changes-since = Nichts zu committen. Seit der letzten Version gibt es keine Änderungen.
# be9fac6e
ui-pdm-tree-label-cannot-be-found-on-this = { $label } konnte auf diesem Computer nicht gefunden werden. Suchen Sie die Datei oder löschen Sie sie aus { $user } und fügen Sie dann hinzu.
# ff5ab2eb
ui-pdm-tree-give-each-new-item-a-title = Für jedes neue Objekt einen Titel eingeben
# 7b03821d
ui-pdm-tree-make-body-of-part-its-own = { $title } verwendet { $body } aus { $part } einzeln, deshalb muss es ein eigenes Teil sein. Öffnen Sie { $part } und wählen Sie „Rolle › Eigenes Teil“ für { $body }.
# 99d3050f
ui-pdm-tree-give-each-configuration-its-own = Jeder Konfiguration in { $titles } eine eigene Teilenummer geben
# 9c4a3d4d
ui-pdm-tree-checking-the-part-numbers-with = Teilenummern werden mit { -pdm } abgeglichen…
# e08ab371
ui-pdm-tree-a-and-b-are-both-given = { $a } und { $b } haben dieselbe Teilenummer '{ $n }'. Jede Teilenummer muss eindeutig sein.
# 0479bdb6
ui-pdm-tree-write-a-commit-message-each = Commit-Nachricht schreiben
# 13ac2afd
ui-pdm-tree-no-parts-configurations-need-a = Keine Konfiguration braucht eine Teilenummer
# 10ce9d4b
ui-pdm-tree-that-part-has-no-file = Dieses Teil hat keine Datei, die geöffnet werden kann
# 7822257d
ui-pdm-tree-reading-the-drawings-models-done = Die Modelle in der Zeichnung werden gelesen: { $done } von { $all }
# de3d7268
ui-pdm-tree-checking-part-numbers-done-of = Teilenummern werden geprüft: { $done } von { $all }
# c261ae1f
ui-pdm-tree-select-an-item = Objekt auswählen
# dd18e6f0
ui-pdm-tree-select-a-project = Projekt auswählen
# b3f2b7bf
ui-pdm-tree-select-the-part-to-locate = Das zu suchende Teil auswählen
# 5ecc2937
ui-pdm-tree-label-is-found-already = { $label } wurde bereits gefunden
# 5c3723a3
ui-pdm-tree-label-is-inside-a-sub-assembly = { $label } liegt in einer Unterbaugruppe. Öffnen Sie diese und suchen Sie es dort.
# b447ef12
ui-pdm-tree-it-was-never-saved-to = Dieses Objekt wurde nie in einer Datei gespeichert
# f5aae739
ui-pdm-tree-it-could-not-be-opened = Dieses Objekt konnte nicht geöffnet werden
# 5cfcb6a8
ui-pdm-tree-count-items-were-committed = { $count ->
    [one] { $count } Objekt wurde committet.
   *[other] { $count } Objekte wurden committet.
}
# 8111c809
ui-pdm-tree-count-items-were-added = { $count ->
    [one] { $count } Objekt wurde hinzugefügt.
   *[other] { $count } Objekte wurden hinzugefügt.
}
# 333f8704
ui-pdm-tree-count-items-were-committed-and = { $count ->
    [one] { $count } Objekt wurde committet und { $added } hinzugefügt.
   *[other] { $count } Objekte wurden committet und { $added } hinzugefügt.
}
# e508c690
ui-pdm-tree-top-and-what-changed-in-it = { $top } und die geänderten verwendeten Objekte wurden committet
# f6436229
ui-pdm-tree-top-and-its-models-were-added = { $top } und zugehörige Modelle wurden zu { -pdm } hinzugefügt
# 0d78811d
ui-pdm-tree-top-and-its-components-were-added = { $top } und zugehörige Komponenten wurden zu { -pdm } hinzugefügt
