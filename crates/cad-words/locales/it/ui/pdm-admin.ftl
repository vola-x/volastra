### ui/pdm-admin.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 66b488fe
ui-pdm-admin-a-level-release-here-needs-approvers = { $level ->
    [production] qui un rilascio di produzione
   *[prototype] qui un rilascio di prototipo
} richiede { $approvers ->
    [1] un approvatore
    [2] due approvatori
    [3] tre approvatori
   *[other] { $approvers } approvatori
}
# f02cdaba
ui-pdm-admin-a-level-release-here-needs-no = Un rilascio di { $level ->
    [production] produzione
    *[prototype] prototipo
} qui non richiede approvazione
# e392a7a5
ui-pdm-admin-level-kind-s-are-named-level2 = { $kind ->
    [assembly] gli assiemi
    [drawing] i disegni
   *[part] le parti
} di { $level ->
    [production] produzione
   *[prototype] prototipo
} hanno revisioni { $level2 }
# f35d9e6c
ui-pdm-admin-name-takes-the-organisations-settings = { $name } usa le impostazioni dell'organizzazione.
# cab99f1b
ui-pdm-admin-name-takes-the-organisations-settings-except = { $name } usa le impostazioni dell'organizzazione tranne una: { $out }.
# 7135a099
ui-pdm-admin-name-takes-the-organisations-settings-except-2 = { $name } usa le impostazioni dell'organizzazione tranne { $n }: { $join }.
# f1d4c9db
ui-pdm-admin-typed-at-each-release = digitate a ogni rilascio
# 9e016afb
ui-pdm-admin-join-then-then = { $join }, … poi { $then }
# 537cee8d
ui-pdm-admin-on-or-off = Attivo o disattivo?
# 6330c7d3
ui-pdm-admin-how-many-approvers = Quanti approvatori?
# 2b897544
ui-pdm-admin-approvers-or-admins-only = Approvatori o solo amministratori?
# b92f1276
ui-pdm-admin-no-revision-style-other = Non c'è uno stile di revisione { $other }
# fc550408
ui-pdm-admin-a-release-raises-major-minor-or = Un rilascio deve essere major, minor o patch, non { $other }
# 439c42f6
ui-pdm-admin-which-project = Non è stato indicato un progetto
# be0a3c7b
ui-pdm-admin-only-an-admin-changes-the-organisations = Solo un admin può modificare le impostazioni dell'organizzazione
# a85e2839
ui-pdm-admin-whose-devices = Non è stata indicata una persona
# 28fd36f4
ui-pdm-admin-as-what = Non è stato indicato un ruolo
# 9e5438c2
ui-pdm-admin-a-name-and-an-email-address = Digita un nome e un indirizzo email
# c1c224b0
ui-pdm-admin-admin = Admin
# 7b321c8d
ui-pdm-admin-type-their-name = Digita il nome
# dc9213f3
ui-pdm-admin-type-their-email-address = Digita l'indirizzo email
# f46f9c67
ui-pdm-admin-name-the-project = Assegna un nome al progetto
# 62a714e6
ui-pdm-admin-pick-who-to-add = Seleziona chi aggiungere
# 0e1f5d01
ui-pdm-admin-a-project-needs-a-name = Digita un nome per il progetto
# d0e3b0ff
ui-pdm-admin-that-document-is-not-open = Quel documento non è aperto
# 4d83e366
ui-pdm-admin-prototype-or-production = Prototipo o produzione?
# 9bcbecaf
ui-pdm-admin-the-settings-are-not-loaded-yet = Le impostazioni sono ancora in caricamento
# d7995257
ui-pdm-admin-only-a-project-overrides-the-organisations = Solo un progetto può avere impostazioni diverse da quelle dell'organizzazione
# 015f1243
ui-pdm-admin-the-projects-settings-are-not-loaded = Le impostazioni del progetto sono ancora in caricamento
# d5649d24
ui-pdm-admin-no-project = nessun progetto
# 0f12e057
ui-pdm-admin-pick-who = Seleziona una persona
# 374ba478
ui-pdm-admin-word-in-join = { $word } in { $join }
# d991a24e
ui-pdm-admin-who = Chi?
# 75f5448e
ui-pdm-admin-add-who-to-projects-too = Aggiungi anche { $who } a { $projects }
# e7447dab
ui-pdm-admin-the-items-in-given-use-items = Gli elementi in { $given } usano elementi in { $projects }. Se { $who } non può aprire { $count ->
    [one] quel progetto
    *[other] quei progetti
}, quelle parti mancheranno.
# 0b91d151
ui-pdm-admin-add-to-project = Aggiungi a { $project }
