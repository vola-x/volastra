### ui/pdm-release.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b16263
ui-pdm-release-not-in-imbrex-yet-add-to = Dies ist noch nicht in { -pdm }. Verwenden Sie zuerst „Zu { -pdm } hinzufügen“ und geben Sie es dann frei.
# 1a0978f9
ui-pdm-release-commit-your-changes-first-a-release = Committen Sie zuerst Ihre Änderungen. Nur committete Versionen können freigegeben werden.
# eed0b1a2
ui-pdm-release-that-item-is-not-known-yet = Dieses Objekt wird noch geladen
# 097989a2
ui-pdm-release-nothing-to-release = Es gibt nichts freizugeben
# 083393a6
ui-pdm-release-the-plan-is-not-ready-yet = Die Liste der Objekte wird noch geladen
# 2241483c
ui-pdm-release-away-releases-wait = { $away }. Bis der Server wieder erreichbar ist, sind keine Freigaben möglich.
# ec7fed0d
ui-pdm-release-their-branches-are-unlocked-lock-one = { $n ->
    [1] {" "}Der Zweig ist entsperrt. Sperren Sie ihn, um weiterzuarbeiten.
    *[other] {" "}Die Zweige sind entsperrt. Sperren Sie einen, um weiterzuarbeiten.
}
# 082f48e4
ui-pdm-release-released-name = { $name } freigegeben
# a36f9835
ui-pdm-release-its-outputs-are-made-on-this = Die Dateien für diese Freigabe werden auf diesem Computer erstellt.{ $unlocked }
# 213f51c6
ui-pdm-release-name-waits-for-review = { $name } wartet auf Prüfung
# 4ab77f05
ui-pdm-release-its-approvers-needed-approvers-are-told = Die { $approvers_needed } Genehmiger wurden benachrichtigt. Sie können die Prüfung unter „Wartet auf meine Prüfung › Von mir eingereicht“ verfolgen.{ $unlocked }
# 82b71c95
ui-pdm-release-releasing-name = { $name } wird freigegeben
# 56d631a2
ui-pdm-release-the-geometry-of-each-configuration-and = Zuerst wird auf diesem Computer die Geometrie jeder Konfiguration und jedes Satzes von Argumenten aufgebaut. Nichts wird freigegeben, bevor alles aufgebaut ist. Den Fortschritt sehen Sie in der Freigabewarteschlange.{ $unlocked }
# 99a34b81
ui-pdm-release-nothing-waits-for-your-review = Es warten keine Freigaben auf Ihre Prüfung
# be7695a3
ui-pdm-release-review-title-revision = Prüfung · { $title } { $revision }
# 72c4fb47
ui-pdm-release-no-review-is-open = Es ist keine Prüfung geöffnet
# 2c177e78
ui-pdm-release-which-release = Es wurde keine Freigabe angegeben
# 10092fab
ui-pdm-release-approved-name-is-released = Genehmigt. { $name } wurde freigegeben.
# 1d535215
ui-pdm-release-approved-name-is-released-once-its = Genehmigt. { $name } wird freigegeben, sobald alle Konfigurationen aufgebaut sind.
# 2f5a7d3c
ui-pdm-release-approved-name-waits-for-u32-more = Genehmigt. { $name } braucht noch die Genehmigung von { $u32 } weiteren.
# c90d02c8
ui-pdm-release-say-why-whoever-submitted-it-reads = Grund angeben. Die Person, die dies eingereicht hat, wird ihn sehen.
# bc87aa1c
ui-pdm-release-rejected-rel = { $rel } abgelehnt
# 3fc720c9
ui-pdm-release-name-is-told-with-your-comment = { $name } wird mit Ihrem Kommentar benachrichtigt. Die Objekte gehen zurück auf „Entwurf“.
# bd0c89f0
ui-pdm-release-which-item = Es wurde kein Objekt angegeben
# f11357f9
ui-pdm-release-which-revision = Es wurde keine Revision angegeben
# f802993c
ui-pdm-release-label-is-obsolete = { $label } ist veraltet
# 7d53eb0d
ui-pdm-release-the-next-revision-supersedes-it = Die nächste Revision ersetzt sie.
# dfcb1e72
ui-pdm-release-nothing-to-release-it-with = Es gibt keine andere Freigabe, zu der dies hinzugefügt werden kann
# 4436829c
ui-pdm-release-replace-it-in-the-assembly-commit = Ersetzen Sie es in der Baugruppe, committen Sie diese und geben Sie dann frei. Eine Freigabe enthält alles, was die Baugruppe verwendet.
# cbbd7574
ui-pdm-release-name-is-editing-it = { $name } bearbeitet es
# 10c88132
ui-pdm-release-only-released-as-a-prototype-label = nur als Prototyp freigegeben ({ $label })
# d6991ec3
ui-pdm-release-in-another-release-waiting-for-review = in einer anderen Freigabe, die auf Prüfung wartet
# 0bb44c3d
ui-pdm-release-two-versions-of-it-are-used = zwei Versionen davon werden verwendet
# cd131175
ui-pdm-release-its-revision-is-typed = die Revision muss eingegeben werden
# ac89e7fe
ui-pdm-release-n-required-are-not-set = { $n ->
    [one] { $n } erforderlicher Wert ist nicht gesetzt
   *[other] { $n } erforderliche Werte sind nicht gesetzt
}
# ffd6b152
ui-pdm-release-n-part-are-given-to-bodies = { $n ->
    [one] { $n } Teilenummer wird von Körpern mit verschiedenen Formen verwendet
    *[other] { $n } Teilenummern werden von Körpern mit verschiedenen Formen verwendet
}
# 7eacbec2
ui-pdm-release-its-script-must-be-fixed = das Skript muss korrigiert werden
# 005231cc
ui-pdm-release-trim-end-matches-fix-the-script = { $trim_end_matches }. Korrigieren Sie das Skript, committen Sie und geben Sie diese Version frei.
# 746d2393
ui-pdm-release-join-and-more-more = { $join } und { $more } weitere
# d8c06a58
ui-pdm-release-join-and-last = { $join } und { $last }
# b6a2e63d
ui-pdm-release-given-to-one-within-whose-shape = Verwendet von { $one }{ $within }, mit jeweils unterschiedlicher Form. Geben Sie jeder Konfiguration eine eigene Teilenummer.
# 08abc801
ui-pdm-release-given-to-bodies-within-which-are = Verwendet von { $bodies }{ $within }, die verschiedene Formen haben. Geben Sie jedem eine eigene Teilenummer.
# 4895f731
ui-pdm-release-not-set = Nicht gesetzt
# d7fa70a5
ui-pdm-release-not-set-in-count-of-u32 = In { $count } von { $u32 } Konfigurationen nicht gesetzt: { $names }
# 4094ceb1
ui-pdm-release-release-to-production = Für Produktion freigeben…
# e845e648
ui-pdm-release-release = Freigeben…
# dffb5500
ui-pdm-release-in-configurations = {" "}in { $configurations }
# 3158db91
ui-pdm-release-part-cannot-be-released = { $part } kann nicht freigegeben werden. { $count ->
    [one] Grund
   *[other] Gründe
}: { $reasons }
# fc0c1df2
ui-pdm-release-why-fix-commit-then-release = { $why }. { $fix ->
    [bodies] Geben Sie jedem eine eigene Teilenummer
    *[configurations] Geben Sie jeder Konfiguration eine eigene Teilenummer
}, committen Sie und geben Sie dann frei.
# 3d7f2ad3
ui-pdm-release-part-number-already-exists-within = { $more ->
    [0] Die Teilenummer „{ $first }“ gibt es in { -pdm } bereits. Sie muss eindeutig sein.
   *[other] Die Teilenummern „{ $first }“ und { $more } weitere gibt es in { -pdm } bereits. Sie müssen eindeutig sein.
}
# ecf63598
ui-pdm-release-names-share-the-part-number = { $names } haben dieselbe Teilenummer { $number }
# 121090a1
ui-pdm-release-count-part-numbers-are-shared-by = { $count } Teilenummern werden von mehr als einer Konfiguration verwendet
# 375bff0c
ui-pdm-release-names-share-it-give-each = { $names } haben dieselbe Nummer. Geben Sie jeder Konfiguration eine eigene Teilenummer, committen Sie und geben Sie diese Version frei.
# acc289d8
ui-pdm-release-item-configuration = { $item } › { $configuration }
# 8130024c
ui-pdm-release-first-needs-a-part-number = { $more ->
    [0] { $first } braucht eine Teilenummer. Jede muss in { -pdm } eindeutig sein.
    [1] { $first } und { $second } brauchen eine Teilenummer. Jede muss in { -pdm } eindeutig sein.
   *[other] { $first } und { $more } weitere brauchen eine Teilenummer. Jede muss in { -pdm } eindeutig sein.
}
# eaac5545
ui-pdm-release-first-needs-a-base-number = { $more ->
    [0] { $first } braucht eine Basisnummer. Fügen Sie dem Skript eine base_number-Zeile hinzu.
   *[other] { $first } und { $more } weitere brauchen eine Basisnummer. Fügen Sie jedem Skript eine base_number-Zeile hinzu.
}
# 78adfa61
ui-pdm-release-give-each-configuration-of-item = Geben Sie jeder Konfiguration von { $item } eine eigene Teilenummer. { $names } haben alle '{ $number }'.
# 75c6c0d7
ui-pdm-release-give-each-body-of-item = Geben Sie jedem Körper von { $item } eine eigene Teilenummer. { $why }
# 1a4ea026
ui-pdm-release-it-stays-as-it-is = Dieses Objekt wird nicht freigegeben und kann deshalb keine Nachricht haben
