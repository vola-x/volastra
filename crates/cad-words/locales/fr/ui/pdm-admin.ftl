### ui/pdm-admin.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 66b488fe
ui-pdm-admin-a-level-release-here-needs-approvers = { $level ->
    [production] une publication de production
   *[prototype] une publication de prototype
} exige ici { $approvers ->
    [1] un approbateur
    [2] deux approbateurs
    [3] trois approbateurs
   *[other] { $approvers } approbateurs
}
# f02cdaba
ui-pdm-admin-a-level-release-here-needs-no = Une publication { $level ->
    [production] Production
    *[prototype] Prototype
} n'a pas besoin d'approbation ici
# e392a7a5
ui-pdm-admin-level-kind-s-are-named-level2 = la révision des { $kind ->
    [assembly] assemblages
    [drawing] mises en plan
   *[part] pièces
} { $level ->
    [production] de production
   *[prototype] prototypes
} ({ $level2 })
# f35d9e6c
ui-pdm-admin-name-takes-the-organisations-settings = { $name } utilise les paramètres de l'organisation.
# cab99f1b
ui-pdm-admin-name-takes-the-organisations-settings-except = { $name } utilise les paramètres de l'organisation sauf un : { $out }.
# 7135a099
ui-pdm-admin-name-takes-the-organisations-settings-except-2 = { $name } utilise les paramètres de l'organisation sauf { $n } : { $join }.
# f1d4c9db
ui-pdm-admin-typed-at-each-release = saisie à chaque publication
# 9e016afb
ui-pdm-admin-join-then-then = { $join }, … puis { $then }
# 537cee8d
ui-pdm-admin-on-or-off = Activé ou désactivé ?
# 6330c7d3
ui-pdm-admin-how-many-approvers = Combien d'approbateurs ?
# 2b897544
ui-pdm-admin-approvers-or-admins-only = Approbateurs ou administrateurs seuls ?
# b92f1276
ui-pdm-admin-no-revision-style-other = Il n'y a pas de style de révision { $other }
# fc550408
ui-pdm-admin-a-release-raises-major-minor-or = Une publication doit être major, minor ou patch, pas { $other }
# 439c42f6
ui-pdm-admin-which-project = Aucun projet n'a été indiqué
# be0a3c7b
ui-pdm-admin-only-an-admin-changes-the-organisations = Seul un admin peut modifier les paramètres de l'organisation
# a85e2839
ui-pdm-admin-whose-devices = Aucune personne n'a été indiquée
# 28fd36f4
ui-pdm-admin-as-what = Aucun rôle n'a été indiqué
# 9e5438c2
ui-pdm-admin-a-name-and-an-email-address = Tapez un nom et une adresse e-mail
# c1c224b0
ui-pdm-admin-admin = Admin
# 7b321c8d
ui-pdm-admin-type-their-name = Saisissez son nom
# dc9213f3
ui-pdm-admin-type-their-email-address = Saisissez son adresse e-mail
# f46f9c67
ui-pdm-admin-name-the-project = Nommez le projet
# 62a714e6
ui-pdm-admin-pick-who-to-add = Sélectionnez la personne à ajouter
# 0e1f5d01
ui-pdm-admin-a-project-needs-a-name = Tapez un nom pour le projet
# d0e3b0ff
ui-pdm-admin-that-document-is-not-open = Ce document n'est pas ouvert
# 4d83e366
ui-pdm-admin-prototype-or-production = Prototype ou production ?
# 9bcbecaf
ui-pdm-admin-the-settings-are-not-loaded-yet = Les paramètres sont encore en cours de chargement
# d7995257
ui-pdm-admin-only-a-project-overrides-the-organisations = Seul un projet peut avoir des paramètres différents de ceux de l'organisation
# 015f1243
ui-pdm-admin-the-projects-settings-are-not-loaded = Les paramètres du projet sont encore en cours de chargement
# d5649d24
ui-pdm-admin-no-project = aucun projet
# 0f12e057
ui-pdm-admin-pick-who = Sélectionnez une personne
# 374ba478
ui-pdm-admin-word-in-join = { $word } dans { $join }
# d991a24e
ui-pdm-admin-who = Qui ?
# 75f5448e
ui-pdm-admin-add-who-to-projects-too = Ajouter aussi { $who } à { $projects }
# e7447dab
ui-pdm-admin-the-items-in-given-use-items = Les éléments de { $given } utilisent des éléments de { $projects }. Si { $who } ne peut pas ouvrir { $count ->
    [one] ce projet
    *[other] ces projets
}, ces pièces seront manquantes.
# 0b91d151
ui-pdm-admin-add-to-project = Ajouter à { $project }
