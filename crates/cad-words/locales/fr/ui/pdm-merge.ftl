### ui/pdm-merge.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 192be7ad
ui-pdm-merge-only-parts-can-be-merged = Seuls les assemblages, les pièces et les mises en plan de { -pdm } peuvent être fusionnés
# c0d751c6
ui-pdm-merge-finish-or-cancel-the-merge = Terminez ou annulez d'abord la fusion
# 100a9602
ui-pdm-merge-commit-your-changes-first = Validez d'abord vos modifications
# a5bb808f
ui-pdm-merge-there-is-no-such-branch = Cette branche n'existe pas
# 61cfa674
ui-pdm-merge-the-other-branches-have-nothing-new = Les autres branches ne contiennent aucune modification que celle-ci n'a pas déjà
# f8ad6aa1
ui-pdm-merge-it-has-nothing-new = Cette branche ne contient aucune modification que l'autre n'a pas déjà
# af490b78
ui-pdm-merge-locked-by-name = { $name } l'a verrouillée
# e23dc449
ui-pdm-merge-you-have-it-locked-on-device = Vous l'avez verrouillée sur { $device }
# 53116d7b
ui-pdm-merge-they-have-no-version-in-common = Les deux branches n'ont pas de version en commun
# e062949e
ui-pdm-merge-the-branch-did-not-open = La branche n'a pas pu être ouverte
# a31edf58
ui-pdm-merge-nothing-is-being-merged = Aucune fusion en cours
# 740c132f
ui-pdm-merge-that-is-no-conflict = Ce n'est pas un conflit
# c9313303
ui-pdm-merge-it-cannot-be-both = Sélectionnez l'une des deux branches
# 4572e202
ui-pdm-merge-still-building = Construction en cours
# f11b95e2
ui-pdm-merge-undo-what-you-changed-since = Annulez d'abord vos modifications faites depuis la fusion
# 72e166d9
ui-pdm-merge-the-branches-were-not-merged = Les branches n'ont pas été fusionnées
# 642e8c92
ui-pdm-merge-name-has-uncommitted-changes = { $name } a des modifications non validées. Elles ne seront pas fusionnées.
# 11038ccd
ui-pdm-merge-your-uncommitted-changes = Vos modifications non validées ne sont pas incluses
# 1079201c
ui-pdm-merge-display-states = États d'affichage
# 39bbb719
ui-pdm-merge-groups = Groupes
# c4d6bb20
ui-pdm-merge-folders = Dossiers
# a238410a
ui-pdm-merge-saved-sections = Coupes enregistrées
# 86e63929
ui-pdm-merge-reference-images = Images de référence
# 726cafc0
ui-pdm-merge-not-merged = Non fusionné
# f1eb52b0
ui-pdm-merge-name-keeps-its-own = Cet élément n'a pas été modifié dans { $name }. Pour le modifier, modifiez la pièce une fois la fusion terminée.
# ad854f05
ui-pdm-merge-name-keeps-its-own-assembly = Cet élément n'a pas été modifié dans { $name }. Pour le modifier, modifiez l'assemblage une fois la fusion terminée.
# 55347c97
ui-pdm-merge-merge-from-into = Fusionner { $from } dans { $into }
# 35f35126
ui-pdm-merge-merge-the-other-way-round = Fusionner dans l'autre sens
# 83bad49f
ui-pdm-merge-merge-the-other-way-round-clears = Fusionne dans l'autre sens. Vos choix sont effacés.
# 78361cd4
ui-pdm-merge-count-conflicts-left = 
    { $count ->
        [one] 1 conflit restant
       *[other] { $count } conflits restants
    }
# fb235646
ui-pdm-merge-previous-conflict = Conflit précédent
# 2cffe623
ui-pdm-merge-next-conflict = Conflit suivant
# 75e5d298
ui-pdm-merge-every-conflict-is-resolved = Tous les conflits sont résolus
# 74074607
ui-pdm-merge-there-are-no-conflicts = Il n'y a aucun conflit
# 530ae171
ui-pdm-merge-label-does-not-build = { $label } n'a pas pu être construit
# 8211b88a
ui-pdm-merge-label-cannot-be-met = { $label } n'a pas pu être résolu
# 19766ed6
ui-pdm-merge-cancel = Annuler
# c5e4ef87
ui-pdm-merge-finish-merge = Terminer la fusion
# 377e7d7a
ui-pdm-merge-shows-the-merged-part = Affiche la pièce fusionnée, pour la vérifier et la valider
# 86846de5
ui-pdm-merge-shows-the-merged-assembly = Affiche l'assemblage fusionné, pour le vérifier et le valider
# 9540ef65
ui-pdm-merge-shows-the-merged-drawing = Affiche la mise en plan fusionnée, pour la vérifier et la valider
# 8dd9455f
ui-pdm-merge-count-conflicts-stay-as-in = { $count ->
    [one] Le conflit non résolu restera tel quel dans { $into }
    *[other] Les { $count } conflits non résolus resteront tels quels dans { $into }
}
# 66f8ad68
ui-pdm-merge-comparing-the-branches = Comparaison des branches…
# e0dc9d19
ui-pdm-merge-this-model-could-not-be-shown = Impossible d'afficher ce modèle
# d1d40fd2
ui-pdm-merge-for-each-conflict-select = Pour chaque conflit, sélectionnez le côté à garder
# 990e2e97
ui-pdm-merge-select-finish-merge-to-check = Utilisez Terminer la fusion pour vérifier la pièce et la valider
# 2d993989
ui-pdm-merge-select-finish-to-check-the-assembly = Utilisez Terminer la fusion pour vérifier l'assemblage et le valider
# 302e5890
ui-pdm-merge-select-finish-to-check-the-drawing = Utilisez Terminer la fusion pour vérifier la mise en plan et la valider
# 9e471124
ui-pdm-merge-select-finish-to-fix-the-mates = Utilisez Terminer la fusion pour corriger les contraintes
# 45dd35c2
ui-pdm-merge-select-finish-to-fix-the-script = Utilisez Terminer la fusion pour corriger le script
# a8bf655f
ui-pdm-merge-select-finish-merge-to-fix = Utilisez Terminer la fusion pour corriger les fonctions qui n'ont pas pu être construites
# 68503f62
ui-pdm-merge-only-show-changes = Afficher seulement les modifications
# 759c5cab
ui-pdm-merge-count-changes = 
    { $count ->
        [0] Aucune modification
        [one] 1 modification
       *[other] { $count } modifications
    }
# 7f3e2980
ui-pdm-merge-n-of-count-changes = 
    { $count ->
        [one] { $n } sur 1 modification
       *[other] { $n } sur { $count } modifications
    }
# 55b2c320
ui-pdm-merge-previous-change = Modification précédente
# 7888235a
ui-pdm-merge-next-change = Modification suivante
# 1f49633a
ui-pdm-merge-there-is-no-such-configuration = Cette configuration n'existe pas
# 43a96f99
ui-pdm-merge-something-does-not-build = Une fonction de cette version n'a pas pu être construite
# 41750e9b
ui-pdm-merge-added-in-branch = Ajoutée dans { $branch }
# ff5190b0
ui-pdm-merge-branch-has-no-name = { $branch } n'a pas { $name }
# 78bdb87f
ui-pdm-merge-something-does-not-build-in = Une fonction de { $name } n'a pas pu être construite
# 3d2269b3
ui-pdm-merge-a-mate-cannot-be-met = Cet élément a une contrainte qui ne peut pas être résolue
# ff73725d
ui-pdm-merge-a-mate-cannot-be-met-in = { $name } a une contrainte qui ne peut pas être résolue
# c7ed2c7c
ui-pdm-merge-suppressed-in-name = Désactivée dans { $name }
# ac39628c
ui-pdm-merge-in-name = Dans { $name }
# 2792fb2a
ui-pdm-merge-in-count-configurations = 
    { $count ->
        [one] Dans 1 configuration
       *[other] Dans { $count } configurations
    }
# 77d96fde
ui-pdm-merge-also-in-names = Aussi dans { $names }
# bd0a0620
ui-pdm-merge-merged = Fusionné
# da8a86a9
ui-pdm-merge-before-both = Avant les deux
# 1d15d190
ui-pdm-merge-show-before = Afficher l'état antérieur
# 587e6bec
ui-pdm-merge-show-merged = Afficher la fusion
# 10dee879
ui-pdm-merge-building = Construction…
# 6aec566e
ui-pdm-merge-v-number = v{ $number }
# fcfc274e
ui-pdm-merge-v-number-who = v{ $number } · { $who }
# 08b04193
ui-pdm-merge-you = Vous
# db46ff50
ui-pdm-merge-count-unchanged-lines = { $count ->
    [one] { $count } ligne inchangée
   *[other] { $count } lignes inchangées
}
# 49286a79
ui-pdm-merge-other-changes = Autres modifications
# 5e331e54
ui-pdm-merge-deleted-with-its-component = Supprimé, car un composant utilisé a été supprimé
# 2dcf0cfd
ui-pdm-merge-deleted-with-what-it-is-made-from = Supprimé, car la feuille ou la vue à laquelle il appartient a été supprimée
# db5606c9
ui-pdm-merge-mates = Contraintes
# 7d92bf75
ui-pdm-merge-taken-from-branch = Repris de { $branch }
# e3ad4e15
ui-pdm-merge-take-label-from-branch = Utiliser { $label } de { $branch }
# 30bb6ae6
ui-pdm-merge-delete-label-as-branch-does = Supprimer { $label }, comme dans { $branch }
# d36070f5
ui-pdm-merge-take-these-lines-from-branch = Reprendre ces lignes de { $branch }
# 5cd09cc8
ui-pdm-merge-delete-these-lines-as-branch-does = Supprimer ces lignes, comme dans { $branch }
# 0a8b36da
ui-pdm-merge-use-both = Utiliser les deux
# e64ba340
ui-pdm-merge-keeps-what-each-branch-changed = Garde les modifications des deux branches
# db4e3ff5
ui-pdm-merge-keeps-the-lines-of-both-branches = Garde les lignes des deux branches
# 7cc525e3
ui-pdm-merge-after-line-n = Après la ligne { $n }
# 450b6701
ui-pdm-merge-not-resolved = Non résolu
# 522c1e55
ui-pdm-merge-the-lines-as-they-were = Les lignes avant que l'une ou l'autre branche les modifie
# 95701771
ui-pdm-merge-the-script-fails-at-line = Le script a échoué à la ligne { $line }
# 2eee3504
ui-pdm-merge-the-script-fails-why = Le script échoue : { $why }
# 18fdd549
ui-pdm-merge-new = Nouveau
# 2a6141e4
ui-pdm-merge-changed = Modifié
# 99f905fd
ui-pdm-merge-not-changed = Non modifié
# b48ff39c
ui-pdm-merge-deleted = Supprimé
# b11c9047
ui-pdm-merge-moved = Déplacé
# 42c71f89
ui-pdm-merge-used-by-what-it-added = Utilisé par une fonction ajoutée par cette branche
# 60dccb94
ui-pdm-merge-used-by-a-view-it-added = Utilisé par une vue ajoutée par cette branche
# d05316e0
ui-pdm-merge-does-not-build = N'a pas pu être construit
# b05b67de
ui-pdm-merge-cannot-be-met = N'a pas pu être résolu
# 3d7142cc
ui-pdm-merge-used-by-a-mate = Utilisé par une contrainte ou une répétition
# 3ee87d98
ui-pdm-merge-count-settings-changed = 
    { $count ->
        [one] 1 réglage modifié
       *[other] { $count } réglages modifiés
    }
# ddf86128
ui-pdm-merge-keep-or-delete = Garder ou supprimer
# c159e746
ui-pdm-merge-kept = Conservé
# 15b82f40
ui-pdm-merge-was-to-now = { $was } → { $now }
# a33c609f
ui-pdm-merge-one-or-other = { $one } ou { $other }
# db51abd3
ui-pdm-merge-one-or-deleted = { $one } ou supprimé
# 34fec069
ui-pdm-merge-one-or-changed = { $one } ou modifié
# 7136b624
ui-pdm-merge-label-value = { $label } : { $value }
# dc937b59
ui-pdm-merge-none = Aucun
# 13001175
ui-pdm-merge-on = Oui
# ca7981b4
ui-pdm-merge-off = Non
# dcd1d522
ui-pdm-merge-name = Nom
# 74a883a0
ui-pdm-merge-settings = Réglages
# 435c7831
ui-pdm-merge-suppressed = Désactivé
# f42bf7be
ui-pdm-merge-curves-and-relations = Courbes et relations
# 99f24fe0
ui-pdm-merge-curve-positions = Positions des courbes
# 6bb690e9
ui-pdm-merge-sketch-plane = Plan d'esquisse
# 6fe0661c
ui-pdm-merge-radius = Rayon
# 54a71934
ui-pdm-merge-diameter = Diamètre
# 1968034b
ui-pdm-merge-angle = Angle
# b7bdf7a2
ui-pdm-merge-distance = Distance
# 616cb218
ui-pdm-merge-material = Matériau
# a6c7a84b
ui-pdm-merge-finish = Finition
# 10a0c5f8
ui-pdm-merge-mass = Masse
# d7d23214
ui-pdm-merge-part-number = Numéro de pièce
# 526e0087
ui-pdm-merge-description = Description
# 14736a2e
ui-pdm-merge-role = Rôle
# 576e767f
ui-pdm-merge-the-part = La pièce
# 6b4b2cd2
ui-pdm-merge-timeline-order = Ordre de l'historique
# a0b08360
ui-pdm-merge-default-configuration = Configuration par défaut
# 6449dc7a
ui-pdm-merge-property-template = Gabarit de propriétés
# 7b98cad5
ui-pdm-merge-bend-rule = Règle de pliage
# f20d3c1c
ui-pdm-merge-sheet-limits = Limites de tôlerie
# de9daed9
ui-pdm-merge-part-setting = Réglage de la pièce
# b7a2989d
ui-pdm-merge-the-assembly = L'assemblage
# 6b0ba4ba
ui-pdm-merge-assembly-setting = Réglage de l'assemblage
# 8570a2e1
ui-pdm-merge-part = Pièce
# dd167905
ui-pdm-merge-version = Version
# 4abf09ee
ui-pdm-merge-latest-release = Dernière publication
# b39504d6
ui-pdm-merge-name-and-version = { $name } · { $version }
# 6ccaa641
ui-pdm-merge-body = Corps
# a52ace42
ui-pdm-merge-all-bodies = Tous
# b332c349
ui-pdm-merge-configuration = Configuration
# 21b111cb
ui-pdm-merge-the-parts-default = Par défaut
# 1246fc93
ui-pdm-merge-fixed = Fixe
# 9622d285
ui-pdm-merge-flexible = Flexible
# 6d031af1
ui-pdm-merge-position = Position
# 963db69b
ui-pdm-merge-mesh-quality = Qualité du maillage
# a7248eeb
ui-pdm-merge-normal = Normale
# 6c582b62
ui-pdm-merge-fast = Rapide
# baaddf70
ui-pdm-merge-mate-type = Type
# 27cd9eed
ui-pdm-merge-first-selection = Première sélection
# b7e7e7a2
ui-pdm-merge-second-selection = Seconde sélection
# 9d597870
ui-pdm-merge-alignment = Alignement
# 370c4c1e
ui-pdm-merge-aligned = Alignée
# cfc82f7d
ui-pdm-merge-anti-aligned = Opposée
# 2449d137
ui-pdm-merge-flip = Inverser
# 6bc1f5be
ui-pdm-merge-align-axes = Aligner les axes
# dffb64dc
ui-pdm-merge-limits = Limites
# a150ce22
ui-pdm-merge-components = Composants
# 9c8a9579
ui-pdm-merge-direction = Direction
# 62a822a5
ui-pdm-merge-spacing = Espacement
# aa8c181a
ui-pdm-merge-instances = Occurrences
# 6de3e48d
ui-pdm-merge-equal-spacing = Espacement égal
# 672f26f7
ui-pdm-merge-instances-to-skip = Occurrences à ignorer
# d9240c5c
ui-pdm-merge-direction-2 = Direction 2
# 8a753b7c
ui-pdm-merge-direction-2-instances-and-spacing = Occurrences direction 2
# 8e55e4d5
ui-pdm-merge-flip-direction-2 = Inverser la direction 2
# fe4a51ae
ui-pdm-merge-the-assemblys-own = Cet assemblage
# a0fa4c87
ui-pdm-merge-merge-dots = Fusionner…
# f2e6b261
ui-pdm-merge-merge-into-name = Fusionner dans { $into }
# 0a2d79e5
ui-pdm-merge-merged-in-v-number = Fusionnée dans la v{ $number }
# 0183e973
ui-pdm-merge-name-will-be-locked-to-you = { $name } sera verrouillée à votre nom
# cbd08abb
ui-pdm-merge-merge-name-into = Fusionner { $name } dans
# 4be7788f
ui-pdm-merge-merged-name = Branche { $name } fusionnée
# a7bde9fb
ui-pdm-merge-check-the-part-then-commit = Vérifiez la pièce, puis validez vos modifications
# e170e12b
ui-pdm-merge-check-the-drawing-then-commit = Vérifiez la mise en plan, puis validez vos modifications
# 6438e8fd
ui-pdm-merge-check-the-assembly-then-commit = Vérifiez l'assemblage, puis validez vos modifications
# a5ee2cad
ui-pdm-merge-count-mates-cannot-be-met = { $count ->
    [one] 1 contrainte ne peut pas être résolue
    *[other] { $count } contraintes ne peuvent pas être résolues
}
# 7efd6534
ui-pdm-merge-count-features-do-not-build = { $count ->
    [one] 1 fonction n'a pas pu être construite
    *[other] { $count } fonctions n'ont pas pu être construites
}
# 92742396
ui-pdm-merge-count-conflicts-not-resolved = 
    { $count ->
        [one] 1 conflit n'est pas résolu
       *[other] { $count } conflits ne sont pas résolus
    }
# 6c84d80b
ui-pdm-merge-back-to-merge = Revenir à la fusion
# 2411f0eb
ui-pdm-merge-merging-name = Fusion de { $name }
# 8851aaa7
ui-pdm-merge-merge = Fusionner
# 66abc485
ui-pdm-merge-drawing-properties = Propriétés de la mise en plan
# da80b1d5
ui-pdm-merge-revisions = Révisions
# 35045eff
ui-pdm-merge-paper = Papier
# f102986b
ui-pdm-merge-scale = Échelle
# 4207b141
ui-pdm-merge-sheet-template = Gabarit de feuille
# d70eed35
ui-pdm-merge-title-block = Cartouche
# 54bf0ebb
ui-pdm-merge-sheet = Feuille
# 5e2c614c
ui-pdm-merge-model = Modèle
# 6df24367
ui-pdm-merge-cut-line = Ligne de coupe
# 569fad39
ui-pdm-merge-detail-circle = Cercle de détail
# 57b5e2fc
ui-pdm-merge-rotation = Rotation
# 1c19af83
ui-pdm-merge-hidden-lines = Lignes cachées
# 6b876992
ui-pdm-merge-tangent-edges = Arêtes tangentes
# 0e66373f
ui-pdm-merge-label = Libellé
# fbecf643
ui-pdm-merge-components-shown = Composants affichés
# 3626e7fd
ui-pdm-merge-styles = Styles
# 0f9b002d
ui-pdm-merge-sketch = Esquisse
# f41104e5
ui-pdm-merge-display-state = État d'affichage
# c3d5dfb1
ui-pdm-merge-exploded-view = Vue éclatée
# 7e6fefff
ui-pdm-merge-hidden = Masqué
# a424e33d
ui-pdm-merge-locked = Verrouillé
# 99a02711
ui-pdm-merge-dimensions-and-notes-added = Cotes et notes ajoutées
# 31b511bd
ui-pdm-merge-kind-and-text = { $kind } { $text }
# ef669154
ui-pdm-merge-standard = Norme
# 54be5f95
ui-pdm-merge-projection = Projection
# 9fb6669a
ui-pdm-merge-units = Unités
# 1319c2e7
ui-pdm-merge-mass-units = Unités de masse
# 74672912
ui-pdm-merge-decimals = Décimales
# 0412b88a
ui-pdm-merge-decimals-of-angles = Décimales des angles
# bc2ca703
ui-pdm-merge-dimension-text = Texte des cotes
# ae43692b
ui-pdm-merge-properties = Propriétés
