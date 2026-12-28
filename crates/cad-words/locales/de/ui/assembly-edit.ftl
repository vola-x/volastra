### ui/assembly-edit.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# a0d85c86
ui-assembly-edit-count-components = { $count ->
    [one] { $count } Komponente
   *[other] { $count } Komponenten
}
# f511e2ce
ui-assembly-edit-distance-along-axis = Abstand entlang { $axis }
# 7962813e
ui-assembly-edit-angle-about-axis = Winkel um { $axis }
# 150772d4
ui-assembly-edit-circular-component-pattern = Kreisförmiges Komponentenmuster
# e40d75c4
ui-assembly-edit-linear-component-pattern = Lineares Komponentenmuster
# 9ea73c90
ui-assembly-edit-pick-an-axis-to-turn-about = Drehachse auswählen
# 915b6f54
ui-assembly-edit-pick-a-direction = Richtung auswählen
# 8dffaf8c
ui-assembly-edit-pick-the-components-to-copy = Zu kopierende Komponenten auswählen
# b211c114
ui-assembly-edit-pick-direction-2-or-turn-it = Richtung 2 auswählen oder ausschalten
# 2f8b91e4
ui-assembly-edit-change-what-it-cannot-make = Einstellung ändern, die den Fehler verursacht hat
# cd38b8b4
ui-assembly-edit-the-angle-must-be-more-than = Der Winkel muss größer als 0° sein
# 72ef2aa2
ui-assembly-edit-the-spacing-must-be-more-than = Der Abstand muss größer als 0 sein
# 6106b3a0
ui-assembly-edit-the-angle-is-360-at-the = Der Winkel darf höchstens 360° betragen
# 8f688fac
ui-assembly-edit-the-count-is-a-whole-number = Die Anzahl der Instanzen muss eine ganze Zahl von 2 bis 1000 sein
# 5476da09
ui-assembly-edit-mate-two-different-components-pick-on = „Verknüpfung“ braucht zwei verschiedene Komponenten. Wählen Sie eine andere aus.
# 3ef44cb2
ui-assembly-edit-these-cannot-be-mated = Diese lassen sich nicht verknüpfen
# f22d134e
ui-assembly-edit-pick-another-entity-in-place-of = Anderes Element auswählen, um das fehlende zu ersetzen
# 07c1d8fa
ui-assembly-edit-pick-the-two-entities-it-mates = Die beiden zu verknüpfenden Elemente auswählen
# dfc173f5
ui-assembly-edit-pick-a-second-entity-on-another = Zweites Element an einer anderen Komponente auswählen
# 9b92973c
ui-assembly-edit-working-out-what-these-take = Passende Verknüpfungen werden gesucht…
# 0f6925fc
ui-assembly-edit-a-distance-cannot-be-negative = Ein Abstand kann nicht negativ sein
# fb054c1e
ui-assembly-edit-an-angle-is-between-0-and = Ein Winkel muss zwischen 0° und 180° liegen
# c7a93976
ui-assembly-edit-the-value-must-be-between = { $what ->
    [angle] Der Winkel muss zwischen { $least } und { $most } liegen
   *[distance] Der Abstand muss zwischen { $least } und { $most } liegen
}
# 7ed5b297
ui-assembly-edit-the-value-must-be-at-least = { $what ->
    [angle] Der Winkel muss mindestens { $least } betragen
   *[distance] Der Abstand muss mindestens { $least } betragen
}
# dd212a4e
ui-assembly-edit-the-value-must-be-at-most = { $what ->
    [angle] Der Winkel darf höchstens { $most } betragen
   *[distance] Der Abstand darf höchstens { $most } betragen
}
# 34f9f231
ui-assembly-edit-least-to-most = { $least } bis { $most }
# 76627497
ui-assembly-edit-from-least = Ab { $least }
# 043d94f4
ui-assembly-edit-up-to-most = Bis { $most }
# 9bbaf27a
ui-assembly-edit-edit-mate-an-entity-it-took = Verknüpfung bearbeiten: Ein ausgewähltes Element existiert an seinem Teil nicht mehr · Ein anderes auswählen, um es zu ersetzen
# 365fa611
ui-assembly-edit-mate-pick-a-face-edge-vertex = Verknüpfen: Fläche, Kante, Eckpunkt oder Ebene einer Komponente auswählen, oder eine Komponente im Baum, um sie zu sperren
# cc2fca16
ui-assembly-edit-mate-pick-a-face-edge-vertex-2 = Verknüpfen: Fläche, Kante, Eckpunkt oder Ebene einer anderen Komponente oder eine Ebene der Baugruppe auswählen
# fca93c22
ui-assembly-edit-mate-working-out-what-these-take = Verknüpfen: Passende Verknüpfungen werden gesucht…
# 337f1802
ui-assembly-edit-pick-another-entity-to-replace-one = anderes Element auswählen, um ein ausgewähltes zu ersetzen
# 2f56a4cb
ui-assembly-edit-a-flips-the-alignment = { $a } kehrt die Ausrichtung um
# 987180b3
ui-assembly-edit-c-cancels = { $c } bricht ab
# f4d0805e
ui-assembly-edit-redundant-the-other-mates-already-hold = Redundant. Die anderen Verknüpfungen legen das bereits fest.
# 35859112
ui-assembly-edit-both-components-are-fixed = Keine der beiden Komponenten kann verschoben werden, weil beide fixiert sind. Lösen Sie zuerst eine davon.
# 8c65088d
ui-assembly-edit-over-defines-the-assembly-the-other = Überbestimmt die Baugruppe. Sie widerspricht den anderen Verknüpfungen.
# 40e1bf69
ui-assembly-edit-over-defines-the-assembly-it-fights = Überbestimmt die Baugruppe. Sie widerspricht { $join }.
# 1aecf7e5
ui-assembly-edit-cannot-be-solved-message = Lösen nicht möglich: { $message }
# 6ec21d68
ui-assembly-edit-one-missing = { $one } fehlt
# 92f4158c
ui-assembly-edit-count-parts-missing = { $count } Teile fehlen
# 7d93188d
ui-assembly-edit-one-broken = { $one } fehlerhaft
# 771ce6d7
ui-assembly-edit-count-mates-broken = { $count } Verknüpfungen fehlerhaft
# 0fa8cf9d
ui-assembly-edit-display-name-fails-at-line-l = { $display_name } ist in Zeile { $l } fehlgeschlagen
# 3fc53b3c
ui-assembly-edit-display-name-fails = Fehler in { $display_name }
# c4e02f51
ui-assembly-edit-count-components-fail = Fehler in { $count } Komponenten
# d5b3d4cd
ui-assembly-edit-under-defined-dof-free = Unterbestimmt · { $dof } frei beweglich
# 9f404833
ui-assembly-edit-over-defined-join = Überbestimmt · { $join }
# 386b844f
ui-assembly-edit-not-solved-message = Nicht gelöst · { $message }
# 6be36ca4
ui-assembly-edit-missing = Fehlt
# 1246fc93
ui-assembly-edit-fixed = Fixiert
# ace2fbe8
ui-assembly-edit-floating-over-defined = Beweglich · überbestimmt
# df4003fc
ui-assembly-edit-floating-dof-free = Beweglich · { $dof } frei
# 0ffa9928
ui-assembly-edit-floating-held-by-its-mates = Beweglich · durch Verknüpfungen positioniert
# 0dc60937
ui-assembly-edit-mate = Verknüpfung
# f1c8c486
ui-assembly-edit-display-name-preview = { $display_name } · Vorschau
# 5648a599
ui-assembly-edit-picking-entities = Elemente werden ausgewählt
# c66523fc
ui-assembly-edit-plane = Ebene
# 32b73cae
ui-assembly-edit-axis = Achse
# 2fc0c524
ui-assembly-edit-point = Punkt
# 72f9393f
ui-assembly-edit-of = Von
# 57fd7a0c
ui-assembly-edit-picked = Ausgewählt
# 42bec375
ui-assembly-edit-mate-takes-it-as-it-takes = Sie können damit verknüpfen wie mit einer Fläche, einer Kante oder einem Eckpunkt
# 71bf9093
ui-assembly-edit-reference = Referenz
# baaddf70
ui-assembly-edit-type = Typ
# c1ea3f5e
ui-assembly-edit-between = Zwischen
# 0102fe58
ui-assembly-edit-component-and-component2 = { $component } und { $component2 }
# 1968034b
ui-assembly-edit-angle = Winkel
# b7bdf7a2
ui-assembly-edit-distance = Abstand
# 9d597870
ui-assembly-edit-alignment = Ausrichtung
# a3b50c47
ui-assembly-edit-state = Zustand
# 435c7831
ui-assembly-edit-suppressed = Unterdrückt
# be3bac2c
ui-assembly-edit-holds = Erfüllt
# 6ebee118
ui-assembly-edit-redundant = Redundant
# e7cec2a2
ui-assembly-edit-broken-message = Fehlerhaft. { UPPER_FIRST($message) }.
# 1c97494a
ui-assembly-edit-mate-display-name-suppressed = Verknüpfung · { $display_name } · unterdrückt
# ffc739fb
ui-assembly-edit-mate-display-name = Verknüpfung · { $display_name }
# 40634b94
ui-assembly-edit-double-click-in-the-tree-also = Sie können auch im Baum doppelklicken, um zu bearbeiten
# 9f718fdb
ui-assembly-edit-edit-mate = Verknüpfung bearbeiten
# 7f5aef35
ui-assembly-edit-unsuppress = Unterdrückung aufheben
# 60b19987
ui-assembly-edit-suppress = Unterdrücken
# 8570a2e1
ui-assembly-edit-part = Teil
# 50009ce1
ui-assembly-edit-file = Datei
# 9eaf5c84
ui-assembly-edit-this-assemblys = In dieser Baugruppe
# 2720a003
ui-assembly-edit-f-not-found = { $f } (nicht gefunden)
# dc937b59
ui-assembly-edit-none = Keine
# 6ba2a0e0
ui-assembly-edit-shown = Eingeblendet
# 7e6fefff
ui-assembly-edit-hidden = Ausgeblendet
# a2a08c91
ui-assembly-edit-with-other = mit { $other }
# 1942b319
ui-assembly-edit-with-suppressed = { $with } · unterdrückt
# adb85cf2
ui-assembly-edit-none-yet = Noch keine
# 7b9a9a0f
ui-assembly-edit-locate = Suchen…
# 0fe3c549
ui-assembly-edit-open-part = Teil öffnen
# 2b8b8cc8
ui-assembly-edit-open-assembly = Baugruppe öffnen
# 1a693c00
ui-assembly-edit-float = Lösen
# 21f1595b
ui-assembly-edit-fix = Fixieren
# 15693cbf
ui-assembly-edit-component-else-hidden = Komponente · { $else }{ $hidden }
# 56dd6d83
ui-assembly-edit-floating = Beweglich
# b9c18182
ui-assembly-edit-hidden-2 = {" "}· ausgeblendet
# 381d286d
ui-assembly-edit-locate-finds-its-parts-file = „Suchen…“ verwenden, um die Datei des Teils zu finden
# 85aadec4
ui-assembly-edit-double-click-its-row-to-open = Zeile doppelklicken, um das Teil zu öffnen
# 9dc9a55d
ui-assembly-edit-double-click-to-open-the-assembly = Zeile doppelklicken, um die Baugruppe zu öffnen
# ce54f0e2
ui-assembly-edit-component = Komponente
# db5606c9
ui-assembly-edit-mates = Verknüpfungen
# 8d444ce0
ui-assembly-edit-isolate = Isolieren
# 57fd7a0c
ui-assembly-edit-selected = Ausgewählt
# 0b3ce4ee
ui-assembly-edit-shift-click-adds-esc-clears = Umschalt-Klick fügt hinzu · Esc hebt auf
# a150ce22
ui-assembly-edit-components = Komponenten
# e8da2403
ui-assembly-edit-assembly-empty = Baugruppe · leer
# f692a9d3
ui-assembly-edit-parts-saved-to-a-file-go = In einer Datei gespeicherte Teile einfügen
# 1dd14ef8
ui-assembly-edit-insert-components = Komponenten einfügen
# 9813fafb
ui-assembly-edit-definition = Bestimmtheit
# d1e90a55
ui-assembly-edit-n-fixed-fixed = { $n } · { $fixed } fixiert
# 86aa4056
ui-assembly-edit-n-fixed-and-suppressed = { $n } · { $fixed } fixiert · { $suppressed } unterdrückt
# f4256187
ui-assembly-edit-count-suppressed-suppressed = { $count } · { $suppressed } unterdrückt
# 8885d998
ui-assembly-edit-assembly-components-mates = Baugruppe · { $components ->
    [one] { $components } Komponente
   *[other] { $components } Komponenten
} · { $mates ->
    [one] { $mates } Verknüpfung
   *[other] { $mates } Verknüpfungen
}
# 5139f1d9
ui-assembly-edit-select-a-component-or-a-mate = Komponente oder Verknüpfung auswählen, um sie hier zu sehen
# 920e413c
ui-assembly-edit-status = Status
# fd550560
ui-assembly-edit-whole = Ganz
# d3382f4b
ui-assembly-edit-flat-face-a = Ebene Fläche { $a }
# 3fc0eb5a
ui-assembly-edit-flat-face = Ebene Fläche
# d041c597
ui-assembly-edit-round-face-radius = Runde Fläche Ø{ $radius }
# d45544d6
ui-assembly-edit-tapered-face = Konische Fläche
# 664c570b
ui-assembly-edit-round-edge-radius = Runde Kante Ø{ $radius }
# 2f86956b
ui-assembly-edit-edge-along-trim-start-matches = Kante entlang { $trim_start_matches }
# 88422335
ui-assembly-edit-straight-edge = Gerade Kante
# aaabb660
ui-assembly-edit-vertex = Eckpunkt
# 0a14752a
ui-assembly-edit-ball-radius = Kugel Ø{ $radius }
# fc853d2d
ui-assembly-edit-label-a-of-first-b-of = { $label }: { $a } von { $first } ↔ { $b } von { $second }
# ab6b0899
ui-assembly-edit-over-defines = Überbestimmt
# 1de301d3
ui-assembly-edit-re-attach = Neu zuordnen
