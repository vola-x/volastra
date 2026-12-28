### ui/pdm-tree.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 5832b077
ui-pdm-tree-label-is-what-is-being-committed = { $label } est l'élément que vous validez, il ne peut donc pas être laissé de côté
# 3f02cdba
ui-pdm-tree-label-uses-new-which-is-not = { $label } utilise { $new }, qui n'est pas encore dans { -pdm } et doit donc aussi être validé
# 576b3a4f
ui-pdm-tree-no-add-to-imbrex-is-open = La fenêtre Ajouter à { -pdm } n'est pas ouverte
# 32efb6bf
ui-pdm-tree-wait-for-going-to-finish = Attendez la fin de l'envoi de { $going }
# 50ce1cc4
ui-pdm-tree-going-and-what-it-uses-are = { $going } et les éléments qu'il utilise sont en cours { $what ->
    [committed] de validation
    *[added] d'ajout à { -pdm }
}. { $then ->
    [commit] Validez
    *[add] Ajoutez
} { $name } quand ce sera terminé.
# fba9b270
ui-pdm-tree-show-progress = Afficher la progression
# 33d853b7
ui-pdm-tree-imbrex-is-offline = { -pdm } est hors ligne
# 5f7668ed
ui-pdm-tree-vn-no-changes = v{ $n }, aucune modification
# c3ff845c
ui-pdm-tree-rev-label-as-it-is = Rév. { $label }, non modifié
# 3dca99fd
ui-pdm-tree-vn-as-it-is = v{ $n }, non modifié
# 99f905fd
ui-pdm-tree-as-it-is = Non modifié
# eaa8d0ee
ui-pdm-tree-count-changes = { $count ->
    [one] { $count } modification
   *[other] { $count } modifications
}
# 28925565
ui-pdm-tree-saved-changes = modifications enregistrées
# fcd62139
ui-pdm-tree-vn-changes = v{ $v } · { $changes }
# 3a81f2b9
ui-pdm-tree-new-version-changes = Nouvelle version · { $changes }
# 5e589942
ui-pdm-tree-reading-what-changed-in-name = Vérification de ce qui a changé dans { $name }. Patientez un instant.
# 8f487955
ui-pdm-tree-could-not-read-whether-name-changed = Impossible de vérifier si { $name } a changé : { NO_STOP($why) }. Fermez cette fenêtre et validez à nouveau.
# 41fb4f6c
ui-pdm-tree-could-not-read-whether-name-offline = Impossible de vérifier si { $name } a changé : { NO_STOP($why) }. Validez quand { -pdm } sera à nouveau disponible.
# 80ec8c65
ui-pdm-tree-nothing-to-commit-no-changes-since = Rien à valider. Il n'y a pas de modifications depuis la dernière version.
# be9fac6e
ui-pdm-tree-label-cannot-be-found-on-this = { $label } est introuvable sur cet ordinateur. Localisez-le ou supprimez-le de { $user }, puis lancez l'ajout.
# ff5ab2eb
ui-pdm-tree-give-each-new-item-a-title = Tapez un titre pour chaque nouvel élément
# 7b03821d
ui-pdm-tree-make-body-of-part-its-own = { $title } utilise { $body } de { $part } séparément, il doit donc être une pièce à part entière. Ouvrez { $part } et choisissez Rôle › Pièce à part entière pour { $body }.
# 99d3050f
ui-pdm-tree-give-each-configuration-its-own = Donnez à chaque configuration son propre numéro de pièce dans { $titles }
# 9c4a3d4d
ui-pdm-tree-checking-the-part-numbers-with = Vérification des numéros de pièce auprès de { -pdm }…
# e08ab371
ui-pdm-tree-a-and-b-are-both-given = { $a } et { $b } ont le même numéro de pièce, '{ $n }'. Chaque numéro de pièce doit être unique.
# 0479bdb6
ui-pdm-tree-write-a-commit-message-each = Écrivez un message de validation
# 13ac2afd
ui-pdm-tree-no-parts-configurations-need-a = Aucune configuration n'a besoin d'un numéro de pièce
# 10ce9d4b
ui-pdm-tree-that-part-has-no-file = Cette pièce n'a pas de fichier à ouvrir
# 7822257d
ui-pdm-tree-reading-the-drawings-models-done = Lecture des modèles de la mise en plan : { $done } sur { $all }
# de3d7268
ui-pdm-tree-checking-part-numbers-done-of = Vérification des numéros de pièce : { $done } sur { $all }
# c261ae1f
ui-pdm-tree-select-an-item = Sélectionnez un élément
# dd18e6f0
ui-pdm-tree-select-a-project = Sélectionnez un projet
# b3f2b7bf
ui-pdm-tree-select-the-part-to-locate = Sélectionnez la pièce à localiser
# 5ecc2937
ui-pdm-tree-label-is-found-already = { $label } a déjà été trouvé
# 5c3723a3
ui-pdm-tree-label-is-inside-a-sub-assembly = { $label } est dans un sous-assemblage. Ouvrez ce sous-assemblage et localisez-le là.
# b447ef12
ui-pdm-tree-it-was-never-saved-to = Cet élément n'a jamais été enregistré dans un fichier
# f5aae739
ui-pdm-tree-it-could-not-be-opened = Cet élément n'a pas pu être ouvert
# 5cfcb6a8
ui-pdm-tree-count-items-were-committed = { $count ->
    [one] { $count } élément a été validé.
   *[other] { $count } éléments ont été validés.
}
# 8111c809
ui-pdm-tree-count-items-were-added = { $count ->
    [one] { $count } élément a été ajouté.
   *[other] { $count } éléments ont été ajoutés.
}
# 333f8704
ui-pdm-tree-count-items-were-committed-and = { $count ->
    [one] { $count } élément validé, ajouts : { $added }.
   *[other] { $count } éléments validés, ajouts : { $added }.
}
# e508c690
ui-pdm-tree-top-and-what-changed-in-it = { $top } et les éléments modifiés qu'il utilise ont été validés
# f6436229
ui-pdm-tree-top-and-its-models-were-added = { $top } et ses modèles ont été ajoutés à { -pdm }
# 0d78811d
ui-pdm-tree-top-and-its-components-were-added = { $top } et ses composants ont été ajoutés à { -pdm }
