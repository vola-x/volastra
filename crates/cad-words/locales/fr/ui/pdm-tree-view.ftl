### ui/pdm-tree-view.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c926c2c5
ui-pdm-tree-view-opening = Ouverture…
# 23e39291
ui-pdm-tree-view-saving = Enregistrement…
# a1f421df
ui-pdm-tree-view-measuring = Mesure…
# 960f23be
ui-pdm-tree-view-uploading-p = Envoi : { $p } %
# c3f93413
ui-pdm-tree-view-committing = Validation…
# c6de6f45
ui-pdm-tree-view-adding = Ajout…
# f4ce994c
ui-pdm-tree-view-speed-about-left-left = { $speed } · encore environ { $left }
# d1aa4585
ui-pdm-tree-view-speed-working-out-the-time = { $speed } · calcul du temps restant
# 49a30fcc
ui-pdm-tree-view-about-left-left = Encore environ { $left }
# edc63b5c
ui-pdm-tree-view-working-out-the-time-left = Calcul du temps restant…
# e3ebaa16
ui-pdm-tree-view-not-found = Introuvable
# 8b7874d8
ui-pdm-tree-view-added-as-v1 = Ajouté comme v1
# 66b87354
ui-pdm-tree-view-refused = Refusé
# 008dbeea
ui-pdm-tree-view-waits = Bloqué
# 331551b0
ui-pdm-tree-view-pending = En attente
# 18fdd549
ui-pdm-tree-view-new = Nouveau
# 85c3dd2d
ui-pdm-tree-view-committed-as-vn = Validé comme v{ $n }
# c699aa00
ui-pdm-tree-view-no-changes = Aucune modification
# a5aea365
ui-pdm-tree-view-uses-latest-changes-kept = Utilise la dernière version · Vos modifications sont conservées
# 7e8cd205
ui-pdm-tree-view-title = Titre
# d7d23214
ui-pdm-tree-view-part-number = Numéro de pièce
# b3a62761
ui-pdm-tree-view-everything-under-it-goes-here = Tout ce qui est dessous est ajouté à ce projet, sauf si vous modifiez sa ligne
# 31925720
ui-pdm-tree-view-as-user = Comme { $user }
# 4410e028
ui-pdm-tree-view-chosen-for-it-select-project = Vous avez choisi ce projet. Sélectionnez { $project } pour utiliser à nouveau le même projet que { $user }.
# 1a1e3246
ui-pdm-tree-view-it-waits-for-what-it-uses = En attente d'un élément utilisé, qui n'a pas pu être envoyé
# bffc6db8
ui-pdm-tree-view-what-will-be-accepted = Un OK sera appliqué à { $what }
# 7b9a9a0f
ui-pdm-tree-view-locate = Localiser…
# 7f50d3f2
ui-pdm-tree-view-label-is-not-in-imbrex-yet = { $label } n'est pas encore dans { -pdm } : son ajout est obligatoire
# 85fdd09a
ui-pdm-tree-view-user-uses-the-latest-version-of = { $user } utilise la dernière version de { $label } : il utilisera cette modification une fois que vous l'aurez validée
# 88a83df6
ui-pdm-tree-view-has-a-note-of-its-own = A sa propre note
# 10cfa07b
ui-pdm-tree-view-syncing-to-imbrex-added-of = Synchronisation avec { -pdm } : { $added } sur { $new }
# 7a8d5c8f
ui-pdm-tree-view-top-and-what-changed-in-it = { $top } et les éléments modifiés qu'il utilise
# 95077d0b
ui-pdm-tree-view-all-modified-parts-utilised-by = Toutes les pièces modifiées utilisées par { $kind ->
    [drawing] la mise en plan
    *[assembly] l'assemblage
} seront incluses dans la validation. Décochez une case pour en laisser une de côté.
# 8b889bb1
ui-pdm-tree-view-top-and-its-models = { $top } et ses modèles
# bea768d4
ui-pdm-tree-view-top-and-its-components = { $top } et ses composants
# 99bad26f
ui-pdm-tree-view-count-parts = { $count ->
    [one] { $count } pièce.
   *[other] { $count } pièces.
}
# d23bfa1d
ui-pdm-tree-view-assemblies-totalling-parts = { $assemblies ->
    [one] { $assemblies } assemblage
   *[other] { $assemblies } assemblages
} totalisant { $parts ->
    [one] { $parts } pièce
   *[other] { $parts } pièces
}.
# 82a9c46f
ui-pdm-tree-view-commit = Validation
# 917e92bb
ui-pdm-tree-view-add-to-imbrex = Ajouter à { -pdm }
# e171b081
ui-pdm-tree-view-a-new-item-goes-into-the-drawing = Chaque nouvel élément est ajouté au projet de la mise en plan ou de l'assemblage qui l'utilise. Vous pouvez changer le projet sur sa ligne.
# cdf2e288
ui-pdm-tree-view-a-new-item-goes-into-the-assembly = Chaque nouvel élément est ajouté au projet de l'assemblage qui l'utilise. Vous pouvez changer le projet sur sa ligne.
# d801e166
ui-pdm-tree-view-hide-unchanged = Masquer les inchangés
# 652bcc3a
ui-pdm-tree-view-item = Élément
# 98595978
ui-pdm-tree-view-project = Projet
# dd167905
ui-pdm-tree-view-version = Version
# dcc90593
ui-pdm-tree-view-goes-as = Ajouté comme
# 33af8ac9
ui-pdm-tree-view-name-was-not-went-why = Échec de { $went ->
    [committed] la validation
   *[added] l'ajout
} de { $name } : { $why }
# aaaa97cb
ui-pdm-tree-view-your-work-is-saved-closing-this = Votre travail est enregistré. Si vous fermez cette fenêtre, le reste continue, et vous serez prévenu à la fin.
# 7d9eb7ac
ui-pdm-tree-view-close = Fermer
# 6703f121
ui-pdm-tree-view-committing-at-of-new = Validation { $at } sur { $new }…
# d621f0b1
ui-pdm-tree-view-adding-at-of-new = Ajout { $at } sur { $new }…
# a81dcc9d
ui-pdm-tree-view-adding-wait-for-it = Ajout en cours. Attendez la fin.
# ce85437c
ui-pdm-tree-view-what-went-stays = Les éléments validés sont conservés
# 23860008
ui-pdm-tree-view-what-was-added-stays = Les éléments ajoutés sont conservés
# 6b4eef0e
ui-pdm-tree-view-what-went-stays-what-uses = Les éléments validés sont conservés. Ceux qui utilisent un élément en échec l'attendent.
# 3b8877df
ui-pdm-tree-view-what-was-added-stays-what = Les éléments ajoutés sont conservés. Ceux qui utilisent un élément en échec l'attendent.
# df0fe9e0
ui-pdm-tree-view-try-again = Réessayer
# 9ee96ed6
ui-pdm-tree-view-commit-c = Valider { $c }
# 70545d16
ui-pdm-tree-view-add-a = Ajouter { $a }
# 23a65080
ui-pdm-tree-view-commit-c-add-a = Valider { $c }, ajouter { $a }
# adfb5eba
ui-pdm-tree-view-add-count-items = { $count ->
    [one] Ajouter { $count } élément
   *[other] Ajouter { $count } éléments
}
# 3f1cf8ce
ui-pdm-tree-view-nothing-goes-until-all-of-it = Localisez d'abord les pièces manquantes
# 38de37be
ui-pdm-tree-view-go-to-configurations = Aller aux configurations
# 26306d20
ui-pdm-tree-view-commit-message = Message de validation
# 1bcbf1dc
ui-pdm-tree-view-what-changed = Ce qui a changé
# 4f63b37f
ui-pdm-tree-view-select-an-item-to-add-a = Sélectionnez un élément pour lui ajouter une note.
# 2876b5d2
ui-pdm-tree-view-new-to-imbrex = Nouveau dans { -pdm }
# c9ea7b30
ui-pdm-tree-view-what-changed-since-vn = Ce qui a changé depuis la v{ $n }
# e093a7a9
ui-pdm-tree-view-added-from-its-file = Ajouté à partir de son fichier
# 3fa7af9d
ui-pdm-tree-view-commit-message-optional = Message de validation (facultatif)
# af0d27a4
ui-pdm-tree-view-anything-that-applies-to-name = Notes qui ne concernent que { $name }
# 128793ee
ui-pdm-tree-view-keep-the-locks = Garder les verrous
