### ui/pdm-admin.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 66b488fe
ui-pdm-admin-a-level-release-here-needs-approvers = { $level ->
    [production] eine Produktionsfreigabe
   *[prototype] eine Prototypfreigabe
} braucht hier { $approvers ->
    [1] einen Genehmiger
    [2] zwei Genehmiger
    [3] drei Genehmiger
   *[other] { $approvers } Genehmiger
}
# f02cdaba
ui-pdm-admin-a-level-release-here-needs-no = Eine { $level ->
    [production] Produktionsfreigabe
    *[prototype] Prototypfreigabe
} braucht hier keine Genehmigung
# e392a7a5
ui-pdm-admin-level-kind-s-are-named-level2 = Benennung für { $kind ->
    [assembly] Baugruppen
    [drawing] Zeichnungen
   *[part] Teile
} ({ $level ->
    [production] Produktion
   *[prototype] Prototyp
}): { $level2 }
# f35d9e6c
ui-pdm-admin-name-takes-the-organisations-settings = { $name } verwendet die Einstellungen der Organisation.
# cab99f1b
ui-pdm-admin-name-takes-the-organisations-settings-except = { $name } verwendet die Einstellungen der Organisation mit einer Ausnahme: { $out }.
# 7135a099
ui-pdm-admin-name-takes-the-organisations-settings-except-2 = { $name } verwendet die Einstellungen der Organisation mit { $n } Ausnahmen: { $join }.
# f1d4c9db
ui-pdm-admin-typed-at-each-release = bei jeder Freigabe eingegeben
# 9e016afb
ui-pdm-admin-join-then-then = { $join }, … dann { $then }
# 537cee8d
ui-pdm-admin-on-or-off = Ein oder aus?
# 6330c7d3
ui-pdm-admin-how-many-approvers = Wie viele Genehmiger?
# 2b897544
ui-pdm-admin-approvers-or-admins-only = Genehmiger oder nur Admins?
# b92f1276
ui-pdm-admin-no-revision-style-other = Es gibt keine Revisionsart { $other }
# fc550408
ui-pdm-admin-a-release-raises-major-minor-or = Eine Freigabe muss major, minor oder patch sein, nicht { $other }
# 439c42f6
ui-pdm-admin-which-project = Es wurde kein Projekt angegeben
# be0a3c7b
ui-pdm-admin-only-an-admin-changes-the-organisations = Nur ein Admin kann die Einstellungen der Organisation ändern
# a85e2839
ui-pdm-admin-whose-devices = Es wurde keine Person angegeben
# 28fd36f4
ui-pdm-admin-as-what = Es wurde keine Rolle angegeben
# 9e5438c2
ui-pdm-admin-a-name-and-an-email-address = Name und E-Mail-Adresse eingeben
# c1c224b0
ui-pdm-admin-admin = Admin
# 7b321c8d
ui-pdm-admin-type-their-name = Namen der Person eingeben
# dc9213f3
ui-pdm-admin-type-their-email-address = E-Mail-Adresse der Person eingeben
# f46f9c67
ui-pdm-admin-name-the-project = Projekt benennen
# 62a714e6
ui-pdm-admin-pick-who-to-add = Person zum Hinzufügen auswählen
# 0e1f5d01
ui-pdm-admin-a-project-needs-a-name = Namen für das Projekt eingeben
# d0e3b0ff
ui-pdm-admin-that-document-is-not-open = Dieses Dokument ist nicht geöffnet
# 4d83e366
ui-pdm-admin-prototype-or-production = Prototyp oder Produktion?
# 9bcbecaf
ui-pdm-admin-the-settings-are-not-loaded-yet = Die Einstellungen werden noch geladen
# d7995257
ui-pdm-admin-only-a-project-overrides-the-organisations = Nur ein Projekt kann andere Einstellungen als die Organisation haben
# 015f1243
ui-pdm-admin-the-projects-settings-are-not-loaded = Die Einstellungen des Projekts werden noch geladen
# d5649d24
ui-pdm-admin-no-project = kein Projekt
# 0f12e057
ui-pdm-admin-pick-who = Person auswählen
# 374ba478
ui-pdm-admin-word-in-join = { $word } in { $join }
# d991a24e
ui-pdm-admin-who = Wer?
# 75f5448e
ui-pdm-admin-add-who-to-projects-too = { $who } auch zu { $projects } hinzufügen
# e7447dab
ui-pdm-admin-the-items-in-given-use-items = Die Objekte in { $given } verwenden Objekte in { $projects }. Wenn { $who } { $count ->
    [one] dieses Projekt
    *[other] diese Projekte
} nicht öffnen kann, fehlen diese Teile.
# 0b91d151
ui-pdm-admin-add-to-project = Zu { $project } hinzufügen
