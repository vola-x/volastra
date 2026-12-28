### ui/file-views.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ed077f3d
ui-file-views-open = Öffnen
# 7060e824
ui-file-views-add-model = Modell hinzufügen
# 8aa318eb
ui-file-views-insert = Einfügen
# ee867dc4
ui-file-views-locate = Suchen
# c1c1009d
ui-file-views-update = Aktualisieren
# 342ea0c2
ui-file-views-it-has-a-sketch-open-exit = Eine Skizze ist noch geöffnet. Beenden Sie die Skizze und speichern Sie dann, sonst gehen Ihre nicht gespeicherten Änderungen verloren.
# b3afd920
ui-file-views-your-changes-are-lost-if-you = Ihre Änderungen gehen verloren, wenn Sie sie nicht speichern.
# 41064124
ui-file-views-names-which-it-uses-have-changes = { $n ->
    [one] { $names } wird hier verwendet und hat auch nicht gespeicherte Änderungen. „Speichern“ speichert sie ebenfalls.
    *[other] { $names } werden hier verwendet und haben auch nicht gespeicherte Änderungen. „Speichern“ speichert sie ebenfalls.
}
# 3894e21d
ui-file-views-running-stop-running2-and-close = { $running }. { $several ->
    [yes] Alles
    *[no] Den Vorgang
} stoppen und schließen?
# dae07492
ui-file-views-closing-name-closes-its-terminal = Beim Schließen von { $name } wird auch das Terminal geschlossen.
# c3c358ff
ui-file-views-closing-name-stops-running-what-is = Das Schließen von { $name } stoppt { $several ->
    [yes] diese Vorgänge
    *[no] diesen Vorgang
}. Bisherige Ergebnisse gehen verloren.
# 52f878ed
ui-file-views-esc = Esc
# 19a3a344
ui-file-views-stop-and-close = Stoppen und schließen
# bb3c4e3b
ui-file-views-save-changes-to-name-before-closing = Änderungen an { $name } vor dem Schließen speichern?
# 1bb6a504
ui-file-views-r-closing-stops-it = { $r }. Das Schließen stoppt { $several ->
    [yes] diese Vorgänge
    *[no] diesen Vorgang
}.
# 20961bde
ui-file-views-dont-save = Nicht speichern
# 1509f561
ui-file-views-save = Speichern
# e1814615
ui-file-views-in-its-terminal = {" "}in seinem Terminal
# 001c9847
ui-file-views-save-the-changed-part-too = Auch das geänderte Teil speichern?
# 289c2eb4
ui-file-views-save-the-changed-assembly-too = Auch die geänderte Baugruppe speichern?
# 8901356c
ui-file-views-save-the-n-changed-parts-too = Auch die { $n } geänderten Teile speichern?
# 425f1ac8
ui-file-views-save-the-n-changed-files-too = Auch die { $n } geänderten Dateien speichern?
# c452bce2
ui-file-views-name-uses-assemblies-with-changes-not = { $name } verwendet { $sub ->
    [yes] { $n ->
    [one] eine Baugruppe
    *[other] Teile und Baugruppen
}
    *[no] { $n ->
    [one] ein Teil
    *[other] Teile
}
} mit nicht gespeicherten Änderungen. Speichern Sie alles, um die Baugruppe so zu behalten, wie sie jetzt ist. Wenn Sie nur die Baugruppe speichern, verwenden ihre Verknüpfungen { $sub ->
    [yes] { $n ->
    [one] die Unterbaugruppe
    *[other] die Teile
}
    *[no] die Teile
} in der zuletzt gespeicherten Fassung.
# c8c921d7
ui-file-views-assembly-only = Nur Baugruppe
# d3c54e39
ui-file-views-save-all = Alle speichern
# b5d122f5
ui-file-views-closing-the-tab-stops-running-what = Das Schließen der Registerkarte stoppt { $several ->
    [yes] diese Vorgänge
    *[no] diesen Vorgang
}, und bisherige Ergebnisse gehen verloren. Fertige Ergebnisse bleiben beim Teil. Mit „Auswerten › { $mode }“ sehen Sie sie wieder.
# 1320b017
ui-file-views-delete-label = { $label } löschen?
# b545dd16
ui-file-views-it-cant-be-undone = Das kann nicht rückgängig gemacht werden.
# e2d0a549
ui-file-views-delete = Löschen
# 95e15439
ui-file-views-replace = Ersetzen
# a4b76af5
ui-file-views-save-as = Speichern unter…
# 0366a26f
ui-file-views-delete-children = Untergeordnete löschen
# c5d50770
ui-file-views-fails = Scheitert
# 27be4511
ui-file-views-turn-on-delete-children-to-choose = Zum Auswählen „Untergeordnete löschen“ einschalten
# efabe68d
ui-file-views-sketches-stay-as-separate-rows-when = { $count ->
    [one] Wenn dies ausgeschaltet ist, bleibt { $sketches } eine eigene Zeile
    *[other] Wenn dies ausgeschaltet ist, bleiben { $sketches } eigene Zeilen
}
# b6c7bd27
ui-file-views-delete-absorbed-sketches = Absorbierte Skizzen löschen
# 360c3ed9
ui-file-views-label-is-new-it-goes-with = { $label } wurde noch nie gespeichert. Das Dokument wird mit seinem ganzen Inhalt verworfen.
# c0d7cdda
ui-file-views-label-goes-back-to-how-it = { $label } wird auf den Stand beim Öffnen zurückgesetzt.
# 0fbdccbd
ui-file-views-discard-the-changes-to-label = Änderungen an { $label } verwerfen?
# eb1a70e3
ui-file-views-discard = Verwerfen
# 9c7ddafe
ui-file-views-r-stop-it-or-them-and = { $r }. { $several ->
    [yes] Alles
    *[no] Den Vorgang
} stoppen und beenden?
# 8fc8be9a
ui-file-views-save-changes-to-unsaved-before-quitting = Änderungen an { $unsaved } vor dem Beenden speichern?
# 95f5d059
ui-file-views-save-changes-to-n-documents-before = Änderungen an { $n } Dokumenten vor dem Beenden speichern?
# cd113b6d
ui-file-views-save-your-changes-before-quitting = { $n } nicht gespeicherte Elemente vor dem Beenden speichern?
# dc20b3d5
ui-file-views-library = Bibliothek
# 23e39291
ui-file-views-saving = Wird gespeichert…
# 6c05a8d8
ui-file-views-the-engine-is-not-running-so = Der Kern läuft nicht, daher kann jetzt nichts gespeichert werden. Sie können die letzte automatische Speicherung wiederherstellen, wenn Sie { -app } wieder öffnen.
# c5ba2322
ui-file-views-quitting-stops-what-runs-what-is = Beim Beenden wird alles gestoppt, was gerade läuft. Bisherige Ergebnisse gehen verloren.
# 8f6ea93f
ui-file-views-r-quitting-stops-it-or-them = { $r }. Das Beenden stoppt { $several ->
    [yes] diese Vorgänge
    *[no] diesen Vorgang
}.
# 9acd68dc
ui-file-views-stop-and-quit = Stoppen und beenden
# 35c5fe43
ui-file-views-not-saved-yet = Noch nicht gespeichert
# cba79b91
ui-file-views-autosaved-now = automatisch gesichert { $now }
# 124bfabd
ui-file-views-recover-label = { $label } wiederherstellen?
# 2a90c9b2
ui-file-views-recover-n-documents = { $n } Dokumente wiederherstellen?
# 7cde889a
ui-file-views-volastra-stopped-before-this-work-was = { -app } wurde beendet, bevor diese Arbeit gespeichert war. Dies ist die letzte automatische Speicherung. Speichern Sie sie, um sie zu behalten.
# ccb4c324
ui-file-views-not-now = Später
# 0c5327fd
ui-file-views-recover = Wiederherstellen
# b3eb37ac
ui-file-views-quit = Beenden
# df0fe9e0
ui-file-views-try-again = Erneut versuchen
# ca5cd6e0
ui-file-views-no-body-here-is-sheet-metal = Hier gibt es keine Blechkörper
# fab38200
ui-file-views-export-label = { $label } exportieren
# 2f343666
ui-file-views-format = Format
# a150ce22
ui-file-views-components = Komponenten
# 28ab6e76
ui-file-views-all-count-where-they-are = Alle ({ $count }), in ihrer aktuellen Position
# f80ef175
ui-file-views-bodies = Körper
# 7df3b434
ui-file-views-all-all = Alle ({ $all })
# f358567e
ui-file-views-selected-picked = Ausgewählte ({ $picked })
# 7d46824c
ui-file-views-the-bodies-a-face-of-which = Nur Körper mit einer ausgewählten Fläche
# f2b783e5
ui-file-views-mesh = Netz
# 7c4fd9a5
ui-file-views-a-file-per-body = Eine Datei je Körper
# dcc846b0
ui-file-views-one-stl-per-body-named-after = Eine STL-Datei für jeden Körper, mit dem Namen des Körpers
# 955cba28
ui-file-views-bodies-exact-geometry = { $bodies ->
    [one] Ein Körper
   *[other] { $bodies } Körper
}, exakte Geometrie
# d72768e8
ui-file-views-bodies-laid-flat-1-1-in = { $bodies ->
    [one] Die Abwicklung eines Blechkörpers
    *[other] Die Abwicklungen von { $bodies } Blechkörpern
}, 1:1 in mm. Linien, Bögen und Kreise liegen auf CUT, Biegungen auf BEND_UP und BEND_DOWN.
# 6954ae47
ui-file-views-bodies-as-mesh-facets-within-units = { $bodies ->
    [one] Ein Volumenkörper
    *[other] { $bodies } Volumenkörper
} als { $mesh }, höchstens { $units } von der Oberfläche entfernt
# 58916101
ui-file-views-objects-in-their-materials-colours = Objekte in den Farben ihrer Materialien
# 58f6c170
ui-file-views-a-file-each = je eine Datei
# 65440557
ui-file-views-one-mesh = ein Netz
# 75998fd5
ui-file-views-what-writes-target-in-home-relative = { $what }. Speichert { $target } in { $home_relative }. Mit „Speichern unter…“ wählen Sie einen anderen Ordner.
# d2b245ff
ui-file-views-written-w = Geschrieben: { $w }
# 7d9eb7ac
ui-file-views-close = Schließen
# a2dd9cbb
ui-file-views-exporting = Wird exportiert…
# 36648955
ui-file-views-export = Exportieren
# abbc4dff
ui-file-views-components-where-they-are-exact-geometry = { $components ->
    [one] Eine Komponente
    *[other] { $components } Komponenten
} { $components ->
    [one] in ihrer aktuellen Position
    *[other] in ihren aktuellen Positionen
}, exakte Geometrie
# 99e80c70
ui-file-views-surface-bodies-are-left-out = . Flächenkörper sind nicht enthalten.
# 47e3f6a1
ui-file-views-in-users = in { $users }
# af07edee
ui-file-views-quality-tolerance = { $quality } { $tolerance }
