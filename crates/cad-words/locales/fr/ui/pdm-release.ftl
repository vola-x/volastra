### ui/pdm-release.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b16263
ui-pdm-release-not-in-imbrex-yet-add-to = Cet élément n'est pas encore dans { -pdm }. Utilisez d'abord Ajouter à { -pdm }, puis publiez-le.
# 1a0978f9
ui-pdm-release-commit-your-changes-first-a-release = Validez d'abord vos modifications. Seules les versions validées peuvent être publiées.
# eed0b1a2
ui-pdm-release-that-item-is-not-known-yet = Cet élément est encore en cours de chargement
# 097989a2
ui-pdm-release-nothing-to-release = Il n'y a rien à publier
# 083393a6
ui-pdm-release-the-plan-is-not-ready-yet = La liste des éléments est encore en cours de chargement
# 2241483c
ui-pdm-release-away-releases-wait = { $away }. Les publications ne sont pas disponibles jusqu'à son retour.
# ec7fed0d
ui-pdm-release-their-branches-are-unlocked-lock-one = { $n ->
    [1] {" "}Sa branche est déverrouillée. Verrouillez-la pour continuer à travailler.
    *[other] {" "}Leurs branches sont déverrouillées. Verrouillez-en une pour continuer à travailler.
}
# 082f48e4
ui-pdm-release-released-name = Publié : { $name }
# a36f9835
ui-pdm-release-its-outputs-are-made-on-this = Les fichiers de cette publication sont en cours de création sur cet ordinateur.{ $unlocked }
# 213f51c6
ui-pdm-release-name-waits-for-review = { $name } attend une revue
# 4ab77f05
ui-pdm-release-its-approvers-needed-approvers-are-told = Les { $approvers_needed } approbateurs ont été prévenus. Vous pouvez suivre la revue dans En attente de ma revue › Soumises par moi.{ $unlocked }
# 82b71c95
ui-pdm-release-releasing-name = Publication de { $name }
# 56d631a2
ui-pdm-release-the-geometry-of-each-configuration-and = La géométrie de chaque configuration et de chaque jeu d'arguments est d'abord construite sur cet ordinateur. Rien n'est publié tant que tout n'est pas construit. Vous pouvez suivre la progression dans la file d'attente des publications.{ $unlocked }
# 99a34b81
ui-pdm-release-nothing-waits-for-your-review = Aucune publication n'attend votre revue
# be7695a3
ui-pdm-release-review-title-revision = Revue · { $title } { $revision }
# 72c4fb47
ui-pdm-release-no-review-is-open = Aucune revue n'est ouverte
# 2c177e78
ui-pdm-release-which-release = Aucune publication n'a été indiquée
# 10092fab
ui-pdm-release-approved-name-is-released = Approuvé. { $name } a été publié.
# 1d535215
ui-pdm-release-approved-name-is-released-once-its = Approuvé. { $name } sera publié quand toutes ses configurations auront été construites.
# 2f5a7d3c
ui-pdm-release-approved-name-waits-for-u32-more = Approuvé. { $name } a encore besoin de l'approbation de { $u32 } autres.
# c90d02c8
ui-pdm-release-say-why-whoever-submitted-it-reads = Donnez une raison. La personne qui a soumis cette publication la verra.
# bc87aa1c
ui-pdm-release-rejected-rel = Rejeté : { $rel }
# 3fc720c9
ui-pdm-release-name-is-told-with-your-comment = { $name } sera prévenu, avec votre commentaire. Les éléments reviennent à Brouillon.
# bd0c89f0
ui-pdm-release-which-item = Aucun élément n'a été indiqué
# f11357f9
ui-pdm-release-which-revision = Aucune révision n'a été indiquée
# f802993c
ui-pdm-release-label-is-obsolete = { $label } est obsolète
# 7d53eb0d
ui-pdm-release-the-next-revision-supersedes-it = La révision suivante la remplace.
# dfcb1e72
ui-pdm-release-nothing-to-release-it-with = Il n'y a pas d'autre publication à laquelle ajouter cet élément
# 4436829c
ui-pdm-release-replace-it-in-the-assembly-commit = Remplacez-le dans l'assemblage et validez celui-ci, puis publiez. Une publication inclut tout ce que l'assemblage utilise.
# cbbd7574
ui-pdm-release-name-is-editing-it = { $name } le modifie
# 10c88132
ui-pdm-release-only-released-as-a-prototype-label = publié seulement en Prototype ({ $label })
# d6991ec3
ui-pdm-release-in-another-release-waiting-for-review = dans une autre publication en attente de revue
# 0bb44c3d
ui-pdm-release-two-versions-of-it-are-used = deux versions en sont utilisées
# cd131175
ui-pdm-release-its-revision-is-typed = sa révision doit être tapée
# ac89e7fe
ui-pdm-release-n-required-are-not-set = { $n ->
    [one] { $n } valeur obligatoire n'est pas renseignée
   *[other] { $n } valeurs obligatoires ne sont pas renseignées
}
# ffd6b152
ui-pdm-release-n-part-are-given-to-bodies = { $n ->
    [one] { $n } numéro de pièce est utilisé par des corps de formes différentes
    *[other] { $n } numéros de pièce sont utilisés par des corps de formes différentes
}
# 7eacbec2
ui-pdm-release-its-script-must-be-fixed = son script doit être corrigé
# 005231cc
ui-pdm-release-trim-end-matches-fix-the-script = { $trim_end_matches }. Corrigez le script, validez, puis publiez cette version.
# 746d2393
ui-pdm-release-join-and-more-more = { $join } et { $more } de plus
# d8c06a58
ui-pdm-release-join-and-last = { $join } et { $last }
# b6a2e63d
ui-pdm-release-given-to-one-within-whose-shape = Utilisé par { $one }{ $within }, dont la forme est différente dans chacune. Donnez à chaque configuration son propre numéro de pièce.
# 08abc801
ui-pdm-release-given-to-bodies-within-which-are = Utilisé par { $bodies }{ $within }, qui ont des formes différentes. Donnez à chacun son propre numéro de pièce.
# 4895f731
ui-pdm-release-not-set = Non renseigné
# d7fa70a5
ui-pdm-release-not-set-in-count-of-u32 = Non renseigné dans { $count } configurations sur { $u32 } : { $names }
# 4094ceb1
ui-pdm-release-release-to-production = Publier en Production…
# e845e648
ui-pdm-release-release = Publier…
# dffb5500
ui-pdm-release-in-configurations = {" "}dans { $configurations }
# 3158db91
ui-pdm-release-part-cannot-be-released = Impossible de publier { $part }. { $count ->
    [one] Raison
   *[other] Raisons
} : { $reasons }
# fc0c1df2
ui-pdm-release-why-fix-commit-then-release = { $why }. { $fix ->
    [bodies] Donnez à chacun son propre numéro de pièce
    *[configurations] Donnez à chaque configuration son propre numéro de pièce
}, validez, puis publiez.
# 3d7f2ad3
ui-pdm-release-part-number-already-exists-within = { $more ->
    [0] Le numéro de pièce « { $first } » existe déjà dans { -pdm }. Il doit être unique.
   *[other] Les numéros de pièce « { $first } » et { $more } de plus existent déjà dans { -pdm }. Ils doivent être uniques.
}
# ecf63598
ui-pdm-release-names-share-the-part-number = { $names } ont le même numéro de pièce, { $number }
# 121090a1
ui-pdm-release-count-part-numbers-are-shared-by = { $count } numéros de pièce sont utilisés par plusieurs configurations
# 375bff0c
ui-pdm-release-names-share-it-give-each = { $names } ont le même numéro. Donnez à chaque configuration son propre numéro de pièce, validez, puis publiez cette version.
# acc289d8
ui-pdm-release-item-configuration = { $item } › { $configuration }
# 8130024c
ui-pdm-release-first-needs-a-part-number = { $more ->
    [0] { $first } a besoin d'un numéro de pièce. Chaque numéro doit être unique dans { -pdm }.
    [1] { $first } et { $second } ont besoin d'un numéro de pièce. Chaque numéro doit être unique dans { -pdm }.
   *[other] { $first } et { $more } autres ont besoin d'un numéro de pièce. Chaque numéro doit être unique dans { -pdm }.
}
# eaac5545
ui-pdm-release-first-needs-a-base-number = { $more ->
    [0] { $first } a besoin d'un numéro de base. Ajoutez une ligne base_number à son script.
   *[other] { $first } et { $more } de plus ont besoin d'un numéro de base. Ajoutez une ligne base_number à chaque script.
}
# 78adfa61
ui-pdm-release-give-each-configuration-of-item = Donnez à chaque configuration de { $item } son propre numéro de pièce. { $names } ont toutes '{ $number }'.
# 75c6c0d7
ui-pdm-release-give-each-body-of-item = Donnez à chaque corps de { $item } son propre numéro de pièce. { $why }
# 1a4ea026
ui-pdm-release-it-stays-as-it-is = Cet élément n'est pas en cours de publication et ne peut donc pas avoir de message
