### ui/pdm-release-views.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8e6417c4
ui-pdm-release-views-name-approved = { $name } hat genehmigt
# 958a495c
ui-pdm-release-views-approvals-of-approvers-needed-waiting = { $approvals } von { $approvers_needed }{ $waiting }
# 48a42727
ui-pdm-release-views-waiting-for-you = {" "}· wartet auf Sie
# e2d9e35f
ui-pdm-release-views-waiting = {" "}· wartet
# f33deea9
ui-pdm-release-views-released = Freigegeben
# d4614f44
ui-pdm-release-views-by-name = {" "}von { $name }
# 309dafe8
ui-pdm-release-views-releasing-baking-every-configuration = Freigabe läuft · Jede Konfiguration wird aufgebaut
# a246f51f
ui-pdm-release-views-not-released-why = Nicht freigegeben: { $why }
# 79f4c529
ui-pdm-release-views-not-released = Nicht freigegeben
# 70c5f213
ui-pdm-release-views-stays-revision = bleibt { $revision }
# ea179a42
ui-pdm-release-views-name-submitted-now = { $name } hat { $now } eingereicht
# a12335d6
ui-pdm-release-views-open-review = Prüfung öffnen
# 5a879471
ui-pdm-release-views-compare-all-with-previous = Alle mit vorherigen vergleichen
# b6a0b94a
ui-pdm-release-views-you-approve-these-exact-versions = Sie genehmigen genau diese Versionen.
# c570c5ba
ui-pdm-release-views-prototype = Prototyp
# 13a7c655
ui-pdm-release-views-production = Produktion
# e020e3c6
ui-pdm-release-views-release = Freigeben
# 1709305c
ui-pdm-release-views-level = Stufe
# b20ee2a8
ui-pdm-release-views-planning = Wird geplant…
# c4faf3a2
ui-pdm-release-views-what-this-release-is-for = Der Zweck dieser Freigabe
# 8652cb47
ui-pdm-release-views-a-level-word-release-in-project = Eine Freigabe „{ $level_word }“ in { $project } braucht { $approvers ->
    [1] einen Genehmiger
    [2] zwei Genehmiger
    [3] drei Genehmiger
    *[other] { $approvers } Genehmiger
}. Sie können sie unter „Wartet auf meine Prüfung › Von mir eingereicht“ verfolgen.
# e22b88f8
ui-pdm-release-views-releases-in-project-need-no-approval = { $releases } in { $project } brauchen keine Genehmigung. Eine Freigabe kann nicht rückgängig gemacht werden.
# 87c4108b
ui-pdm-release-views-prototypes = Prototypfreigaben
# 817471fb
ui-pdm-release-views-production-releases = Produktionsfreigaben
# 53d1173e
ui-pdm-release-views-release-count-items-to-level = { $count ->
    [1] Für { $level } freigeben
   *[other] { $count } Objekte für { $level } freigeben
}
# 49195f55
ui-pdm-release-views-submitting = Wird eingereicht…
# 52f878ed
ui-pdm-release-views-esc = Esc
# 652bcc3a
ui-pdm-release-views-item = Objekt
# dd167905
ui-pdm-release-views-version = Version
# fe18013d
ui-pdm-release-views-now = Jetzt
# d4843a81
ui-pdm-release-views-becomes = Wird zu
# e7ce9976
ui-pdm-release-views-outputs = Ausgaben
# 6fccbb63
ui-pdm-release-views-needs-production = braucht Produktion
# df546ce6
ui-pdm-release-views-type-it = Revision eingeben
# deba0788
ui-pdm-release-views-pdf-pictures = PDF · Bilder
# 5956d461
ui-pdm-release-views-step-pictures = STEP · Bilder
# e182dac2
ui-pdm-release-views-since-label-change-words = Seit { $label }: { $change_words }
# 747f5980
ui-pdm-release-views-since-label-lines-words = Seit { $label }: { $lines_words }
# d51df3d1
ui-pdm-release-views-since-label-reading = Seit { $label }: wird gelesen…
# 397b6927
ui-pdm-release-views-since-label-not-read = Die Änderungen seit { $label } konnten nicht gelesen werden
# daf25e8c
ui-pdm-release-views-each-goes-on-main-as-its = Jedes wird auf main zur neuesten Produktionsrevision seines Objekts.
# 98a84893
ui-pdm-release-views-an-earlier-version = eine frühere Version
# 66a92b66
ui-pdm-release-views-prototype-releases-stay-on-their-branches = Prototypfreigaben bleiben in ihren Zweigen.
# ede2bed4
ui-pdm-release-views-fixed-ready-to-submit = Behoben. Bereit zum Einreichen.
# a946c82b
ui-pdm-release-views-before-you-release = Vor der Freigabe
# 45466e0d
ui-pdm-release-views-n-problems-to-fix-before-submitting = { $n ->
    [one] { $n } Problem vor dem Einreichen zu beheben
   *[other] { $n } Probleme vor dem Einreichen zu beheben
}
# a8283ade
ui-pdm-release-views-undo = Rückgängig
# 4b313109
ui-pdm-release-views-title-is-only-released-as-a = { $title } ist nur als Prototyp freigegeben ({ $label })
# c9b17aaf
ui-pdm-release-views-a-production-release-can-only-use = Eine Produktionsfreigabe kann nur Produktionsteile verwenden, deshalb braucht { $title } ebenfalls eine Produktionsrevision.
# 065f73ae
ui-pdm-release-views-release-revision-clone = Revision „{ $clone }“ freigeben
# c94ce2bc
ui-pdm-release-views-use-another-part = Anderes Teil verwenden…
# b4e9ba00
ui-pdm-release-views-name-is-editing-title = { $name } bearbeitet { $title }
# 3a534cbf
ui-pdm-release-views-recent-edits-wont-be-used-in = Die letzten Änderungen sind in dieser Freigabe nicht enthalten.
# fabb65fc
ui-pdm-release-views-ask-who-to-commit = { $who } um Commit bitten
# 46c42ad5
ui-pdm-release-views-title-is-in-another-release-waiting = { $title } ist in einer anderen Freigabe, die auf Prüfung wartet
# d7e8f53e
ui-pdm-release-views-it-can-be-in-no-other = Dieses Objekt kann erst in eine andere Freigabe aufgenommen werden, wenn jene genehmigt oder abgelehnt ist.
# 98ddffcb
ui-pdm-release-views-two-versions-of-title-are-used = Zwei Versionen von { $title } werden verwendet
# 64b8a5f5
ui-pdm-release-views-pin-one-in-what-uses-it = Legen Sie überall, wo es verwendet wird, eine Version fest, committen Sie und geben Sie dann frei.
# d1aca939
ui-pdm-release-views-title-needs-its-revision-typed = Revision für { $title } eingeben
# 695d276d
ui-pdm-release-views-its-scheme-is-free-text = Revisionen dieses Objekts werden von Hand eingegeben.
# d5a95f4c
ui-pdm-release-views-show-in-table = In Tabelle zeigen
# 05b628cd
ui-pdm-release-views-title-cannot-be-released = { $title } kann nicht freigegeben werden
# d80a9171
ui-pdm-release-views-n-of-approvers-needed-approved-else = { $n } von { $approvers_needed } genehmigt{ $else }
# d531db8d
ui-pdm-release-views-admins-only = {" "}· nur Admins
# 348e9a13
ui-pdm-release-views-an-admin-must-approve-it = Ein Admin muss sie genehmigen.
# 9207ec80
ui-pdm-release-views-an-approver-must-approve-it = Ein Genehmiger muss sie genehmigen.
# bbc97e7e
ui-pdm-release-views-reject = Ablehnen…
# 3e170035
ui-pdm-release-views-approve-all-count = Alle { $count } genehmigen
# f4cb9099
ui-pdm-release-views-releasing = Wird freigegeben
# aea4a04a
ui-pdm-release-views-rejected = Abgelehnt
# 7a10f750
ui-pdm-release-views-review-rel = Prüfung · { $rel }
# 07b72010
ui-pdm-release-views-v-number-revision = v{ $number } → { $revision }
# ac2f67bc
ui-pdm-release-views-compared-with-label-v-n = verglichen mit { $label } (v{ $n })
# a6fb8dfd
ui-pdm-release-views-index-of-count = { $index } von { $count }
# 6726a7a7
ui-pdm-release-views-nothing-changed = nichts geändert
# 6f883c40
ui-pdm-release-views-variables-changed = Variablen geändert
# fb092f2b
ui-pdm-release-views-bodies-changed = Körper geändert
# 828a541e
ui-pdm-release-views-label-is-this-version-nothing-changed = { $label } ist diese Version, daher hat sich nichts geändert
# 7db86acb
ui-pdm-release-views-reading-what-changed = Änderungen werden gelesen…
# 8d59b050
ui-pdm-release-views-not-read-e = Konnte nicht gelesen werden: { $e }
# b301ea16
ui-pdm-release-views-its-script-lines-words = Skript: { $lines_words }
# 0ba2a573
ui-pdm-release-views-nothing-changed-2 = Nichts geändert
# 5989adcc
ui-pdm-release-views-no-feature-added-changed-removed-or = Es wurden keine Features hinzugefügt, geändert, entfernt oder verschoben
# 0faef4cc
ui-pdm-release-views-no-component-or-mate-changed = Es wurden keine Komponenten oder Verknüpfungen hinzugefügt, geändert oder entfernt
# 5697d03d
ui-pdm-release-views-features = Features
# f3c27a1c
ui-pdm-release-views-components-and-mates = Komponenten und Verknüpfungen
# 4ded3a5b
ui-pdm-release-views-compare-in-detail = Im Detail vergleichen
# 7e8cd205
ui-pdm-release-views-title = Titel
# d7d23214
ui-pdm-release-views-part-number = Teilenummer
# 10a0c5f8
ui-pdm-release-views-mass = Masse
# a86d3856
ui-pdm-release-views-n-items = { $n ->
    [one] { $n } Objekt
   *[other] { $n } Objekte
}
# 9e6151ac
ui-pdm-release-views-uses = Verwendet
# a6ec5cb1
ui-pdm-release-views-bl-v-bn = { $bl } · v{ $bn }
# 250ea80a
ui-pdm-release-views-before-none = Erste Revision
# 8d4dd0bd
ui-pdm-release-views-revision-v-number = { $revision } · v{ $number }
# e008b052
ui-pdm-release-views-compared-with-bl = Verglichen mit { $bl }
# cb7c41c7
ui-pdm-release-views-their = Der Autor
# 725937f8
ui-pdm-release-views-who-s-message = Nachricht von { $who }
# cff9d12f
ui-pdm-release-views-reject-rel = { $rel } ablehnen
# 16437132
ui-pdm-release-views-count-back-to-draft-name-is = { $count } zurück auf „Entwurf“. { $name } wird mit Ihrem Kommentar benachrichtigt.
# 6f0d2feb
ui-pdm-release-views-why-it-is-rejected = Grund der Ablehnung
# ab604a36
ui-pdm-release-views-reject-2 = Ablehnen
# a0c06756
ui-pdm-release-views-the-item = Das Objekt
# aac1d4eb
ui-pdm-release-views-make-title-revision-obsolete = { $title } { $revision } als veraltet markieren?
# cf5f6178
ui-pdm-release-views-this-cannot-be-undone-revision-stays = Dies kann nicht rückgängig gemacht werden. { $revision } bleibt durchgestrichen im Verlauf, und alle, die sie verwenden, können den Grund sehen.
# e43e0e55
ui-pdm-release-views-why-it-is-obsolete = Grund für „Veraltet“
# 9e924c21
ui-pdm-release-views-make-obsolete = Als veraltet markieren
# 01664350
ui-pdm-release-views-rejected-to-string = Abgelehnt{ $to_string }
# ab90b118
ui-pdm-release-views-stays = bleibt
# b5f63d59
ui-pdm-release-views-title-b-is-v-number-label = {" "}{ $title } { $b } ist v{ $number }; { $label } wurde aus { $from } freigegeben.
# 9c2ffa61
ui-pdm-release-views-n-items-go = { $n ->
    [1] Das Objekt geht zurück
    [2] Beide Objekte gehen zurück
    [3] Alle drei Objekte gehen zurück
    [4] Alle vier Objekte gehen zurück
    [5] Alle fünf Objekte gehen zurück
    [6] Alle sechs Objekte gehen zurück
    [7] Alle sieben Objekte gehen zurück
    [8] Alle acht Objekte gehen zurück
    [9] Alle neun Objekte gehen zurück
    [10] Alle zehn Objekte gehen zurück
   *[other] Alle { $n } Objekte gehen zurück
}
# b2095495
ui-pdm-release-views-n-features-change = { $n } { $change ->
    [added] hinzugefügt
    [changed] geändert
    [removed] entfernt
   *[moved] verschoben
}
# e430cdb0
ui-pdm-release-views-release-top-title = { $top_title } freigeben
# b2fa6083
ui-pdm-release-views-release-top-title-and-its-models = { $top_title } und die zugehörigen Modelle freigeben
# 689d2de9
ui-pdm-release-views-release-top-title-and-its-components = { $top_title } und die zugehörigen Komponenten freigeben
# fc7bc3e8
ui-pdm-release-views-release-message = Freigabenachricht
# d801e166
ui-pdm-release-views-hide-unchanged = Unveränderte ausblenden
# 5a42720b
ui-pdm-release-views-send-count-for-review = { $count } zur Prüfung senden
# 1d19171d
ui-pdm-release-views-release-to-level = Für { $level } freigeben
# 6f36056a
ui-pdm-release-views-as-above = Wie oben
# 79f076ab
ui-pdm-release-views-kept = bleibt
# 46856ab6
ui-pdm-release-views-a-problem-to-fix-see-below = Es gibt ein Problem zu beheben. Siehe unten.
# 88a83df6
ui-pdm-release-views-has-a-note-of-its-own = Hat eine eigene Notiz
# 4f63b37f
ui-pdm-release-views-select-an-item-to-add-a = Objekt auswählen, um ihm eine Notiz hinzuzufügen.
# a8e53fec
ui-pdm-release-views-what-goes-into-rev-b = In Rev. { $b } enthalten
# 4ae7065f
ui-pdm-release-views-what-goes-into-its-revision = In der Revision enthalten
# 56a51f02
ui-pdm-release-views-vn-message = v{ $n } · { $message }
# 74c17112
ui-pdm-release-views-and-the-versions-before-them = und die Versionen davor
# aa231770
ui-pdm-release-views-release-message-optional = Freigabenachricht (optional)
# 9f55927b
ui-pdm-release-views-anything-that-applies-to-title = Notizen, die nur für { $title } gelten
# 25f91f60
ui-pdm-release-views-who-s-message-for-title = Nachricht von { $who } zu { $title }
