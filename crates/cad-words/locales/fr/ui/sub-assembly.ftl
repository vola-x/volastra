### ui/sub-assembly.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f88c3ff8
ui-sub-assembly-make-sub-assembly = Créer un sous-assemblage
# 45da7ec0
ui-sub-assembly-dissolve-sub-assembly = Dissoudre le sous-assemblage
# a150ce22
ui-sub-assembly-components = Composants
# 0c363f1a
ui-sub-assembly-sub-assembly = Sous-assemblage
# db5606c9
ui-sub-assembly-mates = Contraintes
# 50009ce1
ui-sub-assembly-file = Fichier
# ce568fef
ui-sub-assembly-select-components = Sélectionnez des composants
# 7f736ef9
ui-sub-assembly-select-a-sub-assembly = Sélectionnez un sous-assemblage
# adb85cf2
ui-sub-assembly-none-yet = Aucun pour l'instant
# 568deea3
ui-sub-assembly-with-its-pattern = { $component }, { $pattern }
# dcd1d522
ui-sub-assembly-name = Nom
# 5f5f6ecd
ui-sub-assembly-fixed-inside = Fixe à l'intérieur
# 177d042f
ui-sub-assembly-fixed-inside-tip = Ce composant reste fixe. Les autres peuvent bouger par rapport à lui quand vous ouvrez le sous-assemblage ou le rendez flexible.
# 1870a137
ui-sub-assembly-move-inside = { $n ->
    [one] 1 passe à l'intérieur
   *[other] { $n } passent à l'intérieur
}
# 8c6fcfa0
ui-sub-assembly-stay = { $n ->
    [one] 1 contrainte reste et s'applique maintenant à { $name }
    *[other] { $n } contraintes restent et s'appliquent maintenant à { $name }
}
# dc937b59
ui-sub-assembly-no-mates = Aucune
# 80469a6b
ui-sub-assembly-between = { $a } ↔ { $b }
# a57bc3d4
ui-sub-assembly-attach-again = Rattacher cet élément
# 6a0e5325
ui-sub-assembly-can-move = { $n ->
    [one] { $names } ne bougera plus indépendamment. Pour le permettre, faites un clic droit sur le nouveau sous-assemblage et choisissez Rendre flexible.
   *[other] { $names } ne bougeront plus indépendamment. Pour le permettre, faites un clic droit sur le nouveau sous-assemblage et choisissez Rendre flexible.
}
# 52dae46e
ui-sub-assembly-many-can-move = { $n } composants ne bougeront plus indépendamment. Pour le permettre, faites un clic droit sur le nouveau sous-assemblage et choisissez Rendre flexible.
# 91618230
ui-sub-assembly-still-reading = Détermination de ce qui sera déplacé. Patientez un instant.
# c68b9daf
ui-sub-assembly-give-it-a-name = Donnez un nom au sous-assemblage
# e241dcda
ui-sub-assembly-select-at-least-two = Sélectionnez au moins deux composants
# 9eebcee7
ui-sub-assembly-click-to-add-or-remove = Cliquez sur un composant pour l'ajouter ou le retirer
# 7fe5e926
ui-sub-assembly-click-to-choose-another = Cliquez sur un autre sous-assemblage pour dissoudre celui-là à la place
# d71c06a6
ui-sub-assembly-open-an-assembly-first = Ouvrez d'abord un assemblage
# 05c9aa7f
ui-sub-assembly-not-open = Créer un sous-assemblage n'est pas ouvert
# 1bb24e1a
ui-sub-assembly-not-a-component = Cliquez sur un composant de cet assemblage
# 7f736ef9
ui-sub-assembly-not-a-sub-assembly = Sélectionnez un sous-assemblage
# 8cd66233
ui-sub-assembly-save-it-first = Enregistrez d'abord { $name }. Son onglet contient des modifications non enregistrées.
# 95ea6cd4
ui-sub-assembly-making = Création du sous-assemblage
# 8d4836d6
ui-sub-assembly-dissolving = Dissolution du sous-assemblage
# e0592460
ui-sub-assembly-made = { $name } créé à partir de { $n } composants
# d1533548
ui-sub-assembly-it-is-saved-in-the-assembly = Enregistré dans le fichier de cet assemblage jusqu'à ce que vous utilisiez Enregistrer dans son propre fichier…
# 6ba70318
ui-sub-assembly-dissolved = { $name } est dissous. { $n ->
    [one] 1 composant est revenu dans l'assemblage.
   *[other] { $n } composants sont revenus dans l'assemblage.
}
# b18c5714
ui-sub-assembly-come-back = { $n ->
    [one] 1 revient
   *[other] { $n } reviennent
}
# b85d5ce0
ui-sub-assembly-renamed = { $was } devient { $is }
# 929b3cd6
ui-sub-assembly-hold-again = { $n ->
    [one] 1 contrainte revient aux composants
    *[other] { $n } contraintes reviennent aux composants
}
# e1afdd58
ui-sub-assembly-go-with-it = { $n ->
    [one] { $names } sera supprimé, car il utilise un plan, un axe ou l'origine du sous-assemblage.
    *[other] { $names } seront supprimés, car ils utilisent des plans, des axes ou l'origine du sous-assemblage.
}
# 8eeb67a7
ui-sub-assembly-to-attach-again = { $n ->
    [one] { $names } doit être rattachée.
   *[other] { $names } doivent être rattachées.
}
# 12ed9705
ui-sub-assembly-file-stays = { $file } reste sur le disque.
# a05ef794
ui-sub-assembly-file-stays-in-use = { $file } n'est pas supprimé du disque. { $n ->
    [one] { $names } l'utilise encore.
    *[other] { $names } l'utilisent encore.
}
