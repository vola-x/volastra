### ui/pdm-release-views.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8e6417c4
ui-pdm-release-views-name-approved = { $name } a approuvé
# 958a495c
ui-pdm-release-views-approvals-of-approvers-needed-waiting = { $approvals } sur { $approvers_needed }{ $waiting }
# 48a42727
ui-pdm-release-views-waiting-for-you = {" "}· votre approbation est attendue
# e2d9e35f
ui-pdm-release-views-waiting = {" "}· en attente
# f33deea9
ui-pdm-release-views-released = Publié
# d4614f44
ui-pdm-release-views-by-name = {" "}par { $name }
# 309dafe8
ui-pdm-release-views-releasing-baking-every-configuration = Publication en cours · Construction de toutes les configurations
# a246f51f
ui-pdm-release-views-not-released-why = Non publié : { $why }
# 79f4c529
ui-pdm-release-views-not-released = Non publié
# 70c5f213
ui-pdm-release-views-stays-revision = reste { $revision }
# ea179a42
ui-pdm-release-views-name-submitted-now = Soumis par { $name } { $now }
# a12335d6
ui-pdm-release-views-open-review = Ouvrir la revue
# 5a879471
ui-pdm-release-views-compare-all-with-previous = Tout comparer avec la précédente
# b6a0b94a
ui-pdm-release-views-you-approve-these-exact-versions = Vous approuvez ces versions exactes.
# c570c5ba
ui-pdm-release-views-prototype = Prototype
# 13a7c655
ui-pdm-release-views-production = Production
# e020e3c6
ui-pdm-release-views-release = Publier
# 1709305c
ui-pdm-release-views-level = Niveau
# b20ee2a8
ui-pdm-release-views-planning = Préparation…
# c4faf3a2
ui-pdm-release-views-what-this-release-is-for = Le but de cette publication
# 8652cb47
ui-pdm-release-views-a-level-word-release-in-project = Une publication { $level_word } dans { $project } a besoin { $approvers ->
    [1] d'un approbateur
    [2] de deux approbateurs
    [3] de trois approbateurs
    *[other] de { $approvers } approbateurs
}. Vous pouvez la suivre dans En attente de ma revue › Soumises par moi.
# e22b88f8
ui-pdm-release-views-releases-in-project-need-no-approval = { $releases } dans { $project } n'ont pas besoin d'approbation. Une publication ne peut pas être annulée.
# 87c4108b
ui-pdm-release-views-prototypes = Les prototypes
# 817471fb
ui-pdm-release-views-production-releases = Les publications de production
# 53d1173e
ui-pdm-release-views-release-count-items-to-level = { $count ->
    [1] Publier en { $level }
   *[other] Publier { $count } éléments en { $level }
}
# 49195f55
ui-pdm-release-views-submitting = Soumission…
# 52f878ed
ui-pdm-release-views-esc = Échap
# 652bcc3a
ui-pdm-release-views-item = Élément
# dd167905
ui-pdm-release-views-version = Version
# fe18013d
ui-pdm-release-views-now = Actuel
# d4843a81
ui-pdm-release-views-becomes = Devient
# e7ce9976
ui-pdm-release-views-outputs = Livrables
# 6fccbb63
ui-pdm-release-views-needs-production = Production requise
# df546ce6
ui-pdm-release-views-type-it = tapez une révision
# deba0788
ui-pdm-release-views-pdf-pictures = PDF · images
# 5956d461
ui-pdm-release-views-step-pictures = STEP · images
# e182dac2
ui-pdm-release-views-since-label-change-words = Depuis { $label } : { $change_words }
# 747f5980
ui-pdm-release-views-since-label-lines-words = Depuis { $label } : { $lines_words }
# d51df3d1
ui-pdm-release-views-since-label-reading = Depuis { $label } : lecture…
# 397b6927
ui-pdm-release-views-since-label-not-read = Les modifications depuis { $label } n'ont pas pu être lues
# daf25e8c
ui-pdm-release-views-each-goes-on-main-as-its = Chacune devient la dernière révision Production de son élément sur main.
# 98a84893
ui-pdm-release-views-an-earlier-version = une version antérieure
# 66a92b66
ui-pdm-release-views-prototype-releases-stay-on-their-branches = Les publications de prototype restent sur leurs branches.
# ede2bed4
ui-pdm-release-views-fixed-ready-to-submit = Corrigé. Prêt à soumettre.
# a946c82b
ui-pdm-release-views-before-you-release = Avant de publier
# 45466e0d
ui-pdm-release-views-n-problems-to-fix-before-submitting = { $n ->
    [one] { $n } problème à corriger avant de soumettre
   *[other] { $n } problèmes à corriger avant de soumettre
}
# a8283ade
ui-pdm-release-views-undo = Annuler
# 4b313109
ui-pdm-release-views-title-is-only-released-as-a = { $title } n'est publié qu'en Prototype ({ $label })
# c9b17aaf
ui-pdm-release-views-a-production-release-can-only-use = Une publication Production ne peut utiliser que des pièces Production, { $title } a donc aussi besoin d'une révision Production.
# 065f73ae
ui-pdm-release-views-release-revision-clone = Publier la révision « { $clone } »
# c94ce2bc
ui-pdm-release-views-use-another-part = Utiliser une autre pièce…
# b4e9ba00
ui-pdm-release-views-name-is-editing-title = { $name } modifie { $title }
# 3a534cbf
ui-pdm-release-views-recent-edits-wont-be-used-in = Les modifications récentes ne seront pas incluses dans cette publication.
# fabb65fc
ui-pdm-release-views-ask-who-to-commit = Demander à { $who } de valider
# 46c42ad5
ui-pdm-release-views-title-is-in-another-release-waiting = { $title } est dans une autre publication en attente de revue
# d7e8f53e
ui-pdm-release-views-it-can-be-in-no-other = Cet élément ne peut pas être dans une autre publication tant que celle-là n'est pas approuvée ou rejetée.
# 98ddffcb
ui-pdm-release-views-two-versions-of-title-are-used = Deux versions de { $title } sont utilisées
# 64b8a5f5
ui-pdm-release-views-pin-one-in-what-uses-it = Épinglez une seule version partout où il est utilisé, validez, puis publiez.
# d1aca939
ui-pdm-release-views-title-needs-its-revision-typed = Tapez une révision pour { $title }
# 695d276d
ui-pdm-release-views-its-scheme-is-free-text = Les révisions de cet élément sont tapées à la main.
# d5a95f4c
ui-pdm-release-views-show-in-table = Afficher dans le tableau
# 05b628cd
ui-pdm-release-views-title-cannot-be-released = Impossible de publier { $title }
# d80a9171
ui-pdm-release-views-n-of-approvers-needed-approved-else = Approbations : { $n } sur { $approvers_needed }{ $else }
# d531db8d
ui-pdm-release-views-admins-only = {" "}· Administrateurs seuls
# 348e9a13
ui-pdm-release-views-an-admin-must-approve-it = Un admin doit l'approuver.
# 9207ec80
ui-pdm-release-views-an-approver-must-approve-it = Un approbateur doit l'approuver.
# bbc97e7e
ui-pdm-release-views-reject = Rejeter…
# 3e170035
ui-pdm-release-views-approve-all-count = Tout approuver ({ $count })
# f4cb9099
ui-pdm-release-views-releasing = Publication en cours
# aea4a04a
ui-pdm-release-views-rejected = Rejeté
# 7a10f750
ui-pdm-release-views-review-rel = Revue · { $rel }
# 07b72010
ui-pdm-release-views-v-number-revision = v{ $number } → { $revision }
# ac2f67bc
ui-pdm-release-views-compared-with-label-v-n = comparé à { $label } (v{ $n })
# a6fb8dfd
ui-pdm-release-views-index-of-count = { $index } sur { $count }
# 6726a7a7
ui-pdm-release-views-nothing-changed = rien n'a changé
# 6f883c40
ui-pdm-release-views-variables-changed = variables modifiées
# fb092f2b
ui-pdm-release-views-bodies-changed = corps modifiés
# 828a541e
ui-pdm-release-views-label-is-this-version-nothing-changed = { $label } est cette version, rien n'a donc changé
# 7db86acb
ui-pdm-release-views-reading-what-changed = Lecture de ce qui a changé…
# 8d59b050
ui-pdm-release-views-not-read-e = N'a pas pu être lu : { $e }
# b301ea16
ui-pdm-release-views-its-script-lines-words = Script : { $lines_words }
# 0ba2a573
ui-pdm-release-views-nothing-changed-2 = Rien n'a changé
# 5989adcc
ui-pdm-release-views-no-feature-added-changed-removed-or = Aucune fonction n'a été ajoutée, modifiée, retirée ou déplacée
# 0faef4cc
ui-pdm-release-views-no-component-or-mate-changed = Aucun composant ni aucune contrainte n'a été ajouté, modifié ou retiré
# 5697d03d
ui-pdm-release-views-features = Fonctions
# f3c27a1c
ui-pdm-release-views-components-and-mates = Composants et contraintes
# 4ded3a5b
ui-pdm-release-views-compare-in-detail = Comparer en détail
# 7e8cd205
ui-pdm-release-views-title = Titre
# d7d23214
ui-pdm-release-views-part-number = Numéro de pièce
# 10a0c5f8
ui-pdm-release-views-mass = Masse
# a86d3856
ui-pdm-release-views-n-items = { $n ->
    [one] { $n } élément
   *[other] { $n } éléments
}
# 9e6151ac
ui-pdm-release-views-uses = Utilise
# a6ec5cb1
ui-pdm-release-views-bl-v-bn = { $bl } · v{ $bn }
# 250ea80a
ui-pdm-release-views-before-none = Première révision
# 8d4dd0bd
ui-pdm-release-views-revision-v-number = { $revision } · v{ $number }
# e008b052
ui-pdm-release-views-compared-with-bl = Comparé à { $bl }
# cb7c41c7
ui-pdm-release-views-their = L'auteur
# 725937f8
ui-pdm-release-views-who-s-message = Message de { $who }
# cff9d12f
ui-pdm-release-views-reject-rel = Rejeter { $rel }
# 16437132
ui-pdm-release-views-count-back-to-draft-name-is = { $count } de retour à Brouillon. { $name } sera prévenu, avec votre commentaire.
# 6f0d2feb
ui-pdm-release-views-why-it-is-rejected = Motif du rejet
# ab604a36
ui-pdm-release-views-reject-2 = Rejeter
# a0c06756
ui-pdm-release-views-the-item = L'élément
# aac1d4eb
ui-pdm-release-views-make-title-revision-obsolete = Rendre { $title } { $revision } obsolète ?
# cf5f6178
ui-pdm-release-views-this-cannot-be-undone-revision-stays = Cette action ne peut pas être annulée. { $revision } reste dans l'historique, barrée, et toute personne qui l'utilise peut voir pourquoi.
# e43e0e55
ui-pdm-release-views-why-it-is-obsolete = Motif de l'obsolescence
# 9e924c21
ui-pdm-release-views-make-obsolete = Rendre obsolète
# 01664350
ui-pdm-release-views-rejected-to-string = Rejeté{ $to_string }
# ab90b118
ui-pdm-release-views-stays = inchangé
# b5f63d59
ui-pdm-release-views-title-b-is-v-number-label = {" "}{ $title } { $b } correspond à la v{ $number } ; { $label } a été publié à partir de { $from }.
# 9c2ffa61
ui-pdm-release-views-n-items-go = { $n ->
    [1] L'élément revient
    [2] Les deux éléments reviennent
    [3] Les trois éléments reviennent
    [4] Les quatre éléments reviennent
    [5] Les cinq éléments reviennent
    [6] Les six éléments reviennent
    [7] Les sept éléments reviennent
    [8] Les huit éléments reviennent
    [9] Les neuf éléments reviennent
    [10] Les dix éléments reviennent
   *[other] Les { $n } éléments reviennent
}
# b2095495
ui-pdm-release-views-n-features-change = { $n } { $change ->
    [added] { $n ->
        [one] ajoutée
       *[other] ajoutées
    }
    [changed] { $n ->
        [one] modifiée
       *[other] modifiées
    }
    [removed] { $n ->
        [one] supprimée
       *[other] supprimées
    }
   *[moved] { $n ->
        [one] déplacée
       *[other] déplacées
    }
}
# e430cdb0
ui-pdm-release-views-release-top-title = Publier { $top_title }
# b2fa6083
ui-pdm-release-views-release-top-title-and-its-models = Publier { $top_title } et ses modèles
# 689d2de9
ui-pdm-release-views-release-top-title-and-its-components = Publier { $top_title } et ses composants
# fc7bc3e8
ui-pdm-release-views-release-message = Message de publication
# d801e166
ui-pdm-release-views-hide-unchanged = Masquer les inchangés
# 5a42720b
ui-pdm-release-views-send-count-for-review = Envoyer { $count } en revue
# 1d19171d
ui-pdm-release-views-release-to-level = Publier en { $level }
# 6f36056a
ui-pdm-release-views-as-above = Comme ci-dessus
# 79f076ab
ui-pdm-release-views-kept = conservés
# 46856ab6
ui-pdm-release-views-a-problem-to-fix-see-below = Il y a un problème à corriger. Voir ci-dessous.
# 88a83df6
ui-pdm-release-views-has-a-note-of-its-own = A sa propre note
# 4f63b37f
ui-pdm-release-views-select-an-item-to-add-a = Sélectionnez un élément pour lui ajouter une note.
# a8e53fec
ui-pdm-release-views-what-goes-into-rev-b = Inclus dans la Rév. { $b }
# 4ae7065f
ui-pdm-release-views-what-goes-into-its-revision = Inclus dans la révision
# 56a51f02
ui-pdm-release-views-vn-message = v{ $n } · { $message }
# 74c17112
ui-pdm-release-views-and-the-versions-before-them = et les versions antérieures
# aa231770
ui-pdm-release-views-release-message-optional = Message de publication (facultatif)
# 9f55927b
ui-pdm-release-views-anything-that-applies-to-title = Notes qui ne concernent que { $title }
# 25f91f60
ui-pdm-release-views-who-s-message-for-title = Message de { $who } pour { $title }
