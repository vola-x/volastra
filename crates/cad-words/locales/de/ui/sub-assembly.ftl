### ui/sub-assembly.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f88c3ff8
ui-sub-assembly-make-sub-assembly = Unterbaugruppe bilden
# 45da7ec0
ui-sub-assembly-dissolve-sub-assembly = Unterbaugruppe auflösen
# a150ce22
ui-sub-assembly-components = Komponenten
# 0c363f1a
ui-sub-assembly-sub-assembly = Unterbaugruppe
# db5606c9
ui-sub-assembly-mates = Verknüpfungen
# 50009ce1
ui-sub-assembly-file = Datei
# ce568fef
ui-sub-assembly-select-components = Komponenten auswählen
# 7f736ef9
ui-sub-assembly-select-a-sub-assembly = Unterbaugruppe auswählen
# adb85cf2
ui-sub-assembly-none-yet = Noch keine
# 568deea3
ui-sub-assembly-with-its-pattern = { $component }, { $pattern }
# dcd1d522
ui-sub-assembly-name = Name
# 5f5f6ecd
ui-sub-assembly-fixed-inside = Innen fixiert
# 177d042f
ui-sub-assembly-fixed-inside-tip = Diese Komponente bleibt fixiert. Die anderen können sich relativ zu ihr bewegen, wenn Sie die Unterbaugruppe öffnen oder flexibel machen.
# 1870a137
ui-sub-assembly-move-inside = { $n ->
    [one] 1 wird in die Unterbaugruppe verschoben
   *[other] { $n } werden in die Unterbaugruppe verschoben
}
# 8c6fcfa0
ui-sub-assembly-stay = { $n ->
    [one] 1 Verknüpfung bleibt und gilt jetzt für { $name }
    *[other] { $n } Verknüpfungen bleiben und gelten jetzt für { $name }
}
# dc937b59
ui-sub-assembly-no-mates = Keine
# 80469a6b
ui-sub-assembly-between = { $a } ↔ { $b }
# a57bc3d4
ui-sub-assembly-attach-again = Dies wieder verbinden
# 6a0e5325
ui-sub-assembly-can-move = { $n ->
    [one] { $names } bewegt sich dann nicht mehr einzeln. Soll das möglich bleiben, klicken Sie mit der rechten Maustaste auf die neue Unterbaugruppe und wählen Sie „Flexibel machen“.
   *[other] { $names } bewegen sich dann nicht mehr einzeln. Soll das möglich bleiben, klicken Sie mit der rechten Maustaste auf die neue Unterbaugruppe und wählen Sie „Flexibel machen“.
}
# 52dae46e
ui-sub-assembly-many-can-move = { $n } Komponenten bewegen sich dann nicht mehr einzeln. Soll das möglich bleiben, klicken Sie mit der rechten Maustaste auf die neue Unterbaugruppe und wählen Sie „Flexibel machen“.
# 91618230
ui-sub-assembly-still-reading = Es wird ermittelt, was verschoben wird. Warten Sie einen Moment.
# c68b9daf
ui-sub-assembly-give-it-a-name = Der Unterbaugruppe einen Namen geben
# e241dcda
ui-sub-assembly-select-at-least-two = Mindestens zwei Komponenten auswählen
# 9eebcee7
ui-sub-assembly-click-to-add-or-remove = Eine Komponente anklicken, um sie hinzuzufügen oder zu entfernen
# 7fe5e926
ui-sub-assembly-click-to-choose-another = Klicken Sie auf eine andere Unterbaugruppe, um stattdessen diese aufzulösen
# d71c06a6
ui-sub-assembly-open-an-assembly-first = Zuerst eine Baugruppe öffnen
# 05c9aa7f
ui-sub-assembly-not-open = „Unterbaugruppe bilden“ ist nicht geöffnet
# 1bb24e1a
ui-sub-assembly-not-a-component = Eine Komponente dieser Baugruppe anklicken
# 7f736ef9
ui-sub-assembly-not-a-sub-assembly = Unterbaugruppe auswählen
# 8cd66233
ui-sub-assembly-save-it-first = Speichern Sie zuerst { $name }. In der Registerkarte gibt es nicht gespeicherte Änderungen.
# 95ea6cd4
ui-sub-assembly-making = Erstellen der Unterbaugruppe
# 8d4836d6
ui-sub-assembly-dissolving = Auflösen der Unterbaugruppe
# e0592460
ui-sub-assembly-made = { $name } aus { $n } Komponenten erstellt
# d1533548
ui-sub-assembly-it-is-saved-in-the-assembly = In der Datei dieser Baugruppe gespeichert, bis Sie „In eigener Datei speichern…“ verwenden
# 6ba70318
ui-sub-assembly-dissolved = { $name } aufgelöst. { $n ->
    [one] 1 Komponente ist zurück in der Baugruppe.
   *[other] { $n } Komponenten sind zurück in der Baugruppe.
}
# b18c5714
ui-sub-assembly-come-back = { $n ->
    [one] 1 kommt zurück
   *[other] { $n } kommen zurück
}
# b85d5ce0
ui-sub-assembly-renamed = { $was } als { $is }
# 929b3cd6
ui-sub-assembly-hold-again = { $n ->
    [one] 1 Verknüpfung geht an die Komponenten zurück
    *[other] { $n } Verknüpfungen gehen an die Komponenten zurück
}
# e1afdd58
ui-sub-assembly-go-with-it = { $n ->
    [one] { $names } wird gelöscht, weil eine Ebene, eine Achse oder der Ursprung der Unterbaugruppe verwendet wird.
    *[other] { $names } werden gelöscht, weil Ebenen, Achsen oder der Ursprung der Unterbaugruppe verwendet werden.
}
# 8eeb67a7
ui-sub-assembly-to-attach-again = { $n ->
    [one] { $names } muss neu zugeordnet werden.
   *[other] { $names } müssen neu zugeordnet werden.
}
# 12ed9705
ui-sub-assembly-file-stays = { $file } bleibt auf dem Datenträger.
# a05ef794
ui-sub-assembly-file-stays-in-use = { $file } wird nicht vom Datenträger gelöscht. { $n ->
    [one] { $names } verwendet die Datei noch.
    *[other] { $names } verwenden die Datei noch.
}
