### ui/pdm-tree-view.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c926c2c5
ui-pdm-tree-view-opening = Wird geöffnet…
# 23e39291
ui-pdm-tree-view-saving = Wird gespeichert…
# a1f421df
ui-pdm-tree-view-measuring = Wird gemessen…
# 960f23be
ui-pdm-tree-view-uploading-p = Wird hochgeladen: { $p } %
# c3f93413
ui-pdm-tree-view-committing = Wird committet…
# c6de6f45
ui-pdm-tree-view-adding = Wird hinzugefügt…
# f4ce994c
ui-pdm-tree-view-speed-about-left-left = { $speed } · noch etwa { $left }
# d1aa4585
ui-pdm-tree-view-speed-working-out-the-time = { $speed } · Restzeit wird berechnet
# 49a30fcc
ui-pdm-tree-view-about-left-left = Noch etwa { $left }
# edc63b5c
ui-pdm-tree-view-working-out-the-time-left = Restzeit wird berechnet…
# e3ebaa16
ui-pdm-tree-view-not-found = Nicht gefunden
# 8b7874d8
ui-pdm-tree-view-added-as-v1 = Als v1 hinzugefügt
# 66b87354
ui-pdm-tree-view-refused = Abgelehnt
# 008dbeea
ui-pdm-tree-view-waits = Wartet
# 331551b0
ui-pdm-tree-view-pending = Ausstehend
# 18fdd549
ui-pdm-tree-view-new = Neu
# 85c3dd2d
ui-pdm-tree-view-committed-as-vn = Als v{ $n } committet
# c699aa00
ui-pdm-tree-view-no-changes = Keine Änderungen
# a5aea365
ui-pdm-tree-view-uses-latest-changes-kept = Verwendet die neueste Version · Ihre Änderungen bleiben erhalten
# 7e8cd205
ui-pdm-tree-view-title = Titel
# d7d23214
ui-pdm-tree-view-part-number = Teilenummer
# b3a62761
ui-pdm-tree-view-everything-under-it-goes-here = Alles darunter wird zu diesem Projekt hinzugefügt, außer Sie ändern die jeweilige Zeile
# 31925720
ui-pdm-tree-view-as-user = Wie { $user }
# 4410e028
ui-pdm-tree-view-chosen-for-it-select-project = Sie haben dieses Projekt gewählt. Wählen Sie { $project }, um wieder dasselbe Projekt wie { $user } zu verwenden.
# 1a1e3246
ui-pdm-tree-view-it-waits-for-what-it-uses = Wartet auf ein verwendetes Objekt, das nicht gesendet werden konnte
# bffc6db8
ui-pdm-tree-view-what-will-be-accepted = { $what } wird übernommen
# 7b9a9a0f
ui-pdm-tree-view-locate = Suchen…
# 7f50d3f2
ui-pdm-tree-view-label-is-not-in-imbrex-yet = { $label } ist noch nicht in { -pdm } und muss daher hinzugefügt werden
# 85fdd09a
ui-pdm-tree-view-user-uses-the-latest-version-of = { $user } verwendet die neueste Version von { $label } und damit diese Änderung, sobald Sie sie committen
# 88a83df6
ui-pdm-tree-view-has-a-note-of-its-own = Hat eine eigene Notiz
# 10cfa07b
ui-pdm-tree-view-syncing-to-imbrex-added-of = Synchronisierung mit { -pdm }: { $added } von { $new }
# 7a8d5c8f
ui-pdm-tree-view-top-and-what-changed-in-it = { $top } und die geänderten Objekte, die es verwendet
# 95077d0b
ui-pdm-tree-view-all-modified-parts-utilised-by = Jedes geänderte Teil, das { $kind ->
    [drawing] die Zeichnung
    *[assembly] die Baugruppe
} verwendet, wird mit committet. Entfernen Sie ein Häkchen, um eines auszulassen.
# 8b889bb1
ui-pdm-tree-view-top-and-its-models = { $top } und zugehörige Modelle
# bea768d4
ui-pdm-tree-view-top-and-its-components = { $top } und zugehörige Komponenten
# 99bad26f
ui-pdm-tree-view-count-parts = { $count ->
    [one] { $count } Teil.
   *[other] { $count } Teile.
}
# d23bfa1d
ui-pdm-tree-view-assemblies-totalling-parts = { $assemblies ->
    [one] { $assemblies } Baugruppe
   *[other] { $assemblies } Baugruppen
} mit insgesamt { $parts ->
    [one] { $parts } Teil
   *[other] { $parts } Teilen
}.
# 82a9c46f
ui-pdm-tree-view-commit = Commit
# 917e92bb
ui-pdm-tree-view-add-to-imbrex = Zu { -pdm } hinzufügen
# e171b081
ui-pdm-tree-view-a-new-item-goes-into-the-drawing = Jedes neue Objekt wird zum Projekt der Zeichnung oder Baugruppe hinzugefügt, die es verwendet. Sie können das Projekt in seiner Zeile ändern.
# cdf2e288
ui-pdm-tree-view-a-new-item-goes-into-the-assembly = Jedes neue Objekt wird zum Projekt der Baugruppe hinzugefügt, die es verwendet. Sie können das Projekt in seiner Zeile ändern.
# d801e166
ui-pdm-tree-view-hide-unchanged = Unveränderte ausblenden
# 652bcc3a
ui-pdm-tree-view-item = Objekt
# 98595978
ui-pdm-tree-view-project = Projekt
# dd167905
ui-pdm-tree-view-version = Version
# dcc90593
ui-pdm-tree-view-goes-as = Hinzugefügt als
# 33af8ac9
ui-pdm-tree-view-name-was-not-went-why = { $name } wurde nicht { $went ->
    [committed] committet
   *[added] hinzugefügt
}: { $why }
# aaaa97cb
ui-pdm-tree-view-your-work-is-saved-closing-this = Ihre Arbeit ist gespeichert. Wenn Sie dies schließen, läuft der Rest weiter, und Sie werden benachrichtigt, wenn alles fertig ist.
# 7d9eb7ac
ui-pdm-tree-view-close = Schließen
# 6703f121
ui-pdm-tree-view-committing-at-of-new = Wird committet: { $at } von { $new }…
# d621f0b1
ui-pdm-tree-view-adding-at-of-new = Wird hinzugefügt: { $at } von { $new }…
# a81dcc9d
ui-pdm-tree-view-adding-wait-for-it = Wird hinzugefügt. Warten Sie, bis es fertig ist.
# ce85437c
ui-pdm-tree-view-what-went-stays = Die committeten Objekte bleiben erhalten
# 23860008
ui-pdm-tree-view-what-was-added-stays = Die hinzugefügten Objekte bleiben erhalten
# 6b4eef0e
ui-pdm-tree-view-what-went-stays-what-uses = Die committeten Objekte bleiben erhalten. Objekte, die ein fehlgeschlagenes verwenden, warten darauf.
# 3b8877df
ui-pdm-tree-view-what-was-added-stays-what = Die hinzugefügten Objekte bleiben erhalten. Objekte, die ein fehlgeschlagenes verwenden, warten darauf.
# df0fe9e0
ui-pdm-tree-view-try-again = Erneut versuchen
# 9ee96ed6
ui-pdm-tree-view-commit-c = { $c } committen
# 70545d16
ui-pdm-tree-view-add-a = { $a } hinzufügen
# 23a65080
ui-pdm-tree-view-commit-c-add-a = { $c } committen, { $a } hinzufügen
# adfb5eba
ui-pdm-tree-view-add-count-items = { $count ->
    [one] { $count } Objekt hinzufügen
   *[other] { $count } Objekte hinzufügen
}
# 3f1cf8ce
ui-pdm-tree-view-nothing-goes-until-all-of-it = Zuerst die fehlenden Teile suchen
# 38de37be
ui-pdm-tree-view-go-to-configurations = Zu den Konfigurationen
# 26306d20
ui-pdm-tree-view-commit-message = Commit-Nachricht
# 1bcbf1dc
ui-pdm-tree-view-what-changed = Was sich geändert hat
# 4f63b37f
ui-pdm-tree-view-select-an-item-to-add-a = Objekt auswählen, um ihm eine Notiz hinzuzufügen.
# 2876b5d2
ui-pdm-tree-view-new-to-imbrex = Neu in { -pdm }
# c9ea7b30
ui-pdm-tree-view-what-changed-since-vn = Änderungen seit v{ $n }
# e093a7a9
ui-pdm-tree-view-added-from-its-file = Aus seiner Datei hinzugefügt
# 3fa7af9d
ui-pdm-tree-view-commit-message-optional = Commit-Nachricht (optional)
# af0d27a4
ui-pdm-tree-view-anything-that-applies-to-name = Notizen, die nur für { $name } gelten
# 128793ee
ui-pdm-tree-view-keep-the-locks = Sperren behalten
