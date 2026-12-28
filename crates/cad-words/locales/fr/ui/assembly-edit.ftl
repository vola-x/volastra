### ui/assembly-edit.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# a0d85c86
ui-assembly-edit-count-components = { $count ->
    [one] { $count } composant
   *[other] { $count } composants
}
# f511e2ce
ui-assembly-edit-distance-along-axis = Distance le long de { $axis }
# 7962813e
ui-assembly-edit-angle-about-axis = Angle autour de { $axis }
# 150772d4
ui-assembly-edit-circular-component-pattern = Répétition circulaire de composants
# e40d75c4
ui-assembly-edit-linear-component-pattern = Répétition linéaire de composants
# 9ea73c90
ui-assembly-edit-pick-an-axis-to-turn-about = Sélectionnez un axe de rotation
# 915b6f54
ui-assembly-edit-pick-a-direction = Sélectionnez une direction
# 8dffaf8c
ui-assembly-edit-pick-the-components-to-copy = Sélectionnez les composants à copier
# b211c114
ui-assembly-edit-pick-direction-2-or-turn-it = Sélectionnez la direction 2, ou désactivez-la
# 2f8b91e4
ui-assembly-edit-change-what-it-cannot-make = Modifiez le réglage qui a causé l'erreur
# cd38b8b4
ui-assembly-edit-the-angle-must-be-more-than = L'angle doit être supérieur à 0°
# 72ef2aa2
ui-assembly-edit-the-spacing-must-be-more-than = L'espacement doit être supérieur à 0
# 6106b3a0
ui-assembly-edit-the-angle-is-360-at-the = L'angle doit être d'au plus 360°
# 8f688fac
ui-assembly-edit-the-count-is-a-whole-number = Le nombre d'occurrences doit être un nombre entier de 2 à 1000
# 5476da09
ui-assembly-edit-mate-two-different-components-pick-on = Contrainte a besoin de deux composants différents. Sélectionnez-en un autre.
# 3ef44cb2
ui-assembly-edit-these-cannot-be-mated = Impossible de contraindre ces éléments
# f22d134e
ui-assembly-edit-pick-another-entity-in-place-of = Sélectionnez une autre entité pour remplacer celle qui manque
# 07c1d8fa
ui-assembly-edit-pick-the-two-entities-it-mates = Sélectionnez les deux entités à contraindre
# dfc173f5
ui-assembly-edit-pick-a-second-entity-on-another = Sélectionnez une deuxième entité sur un autre composant
# 9b92973c
ui-assembly-edit-working-out-what-these-take = Recherche des contraintes applicables…
# 0f6925fc
ui-assembly-edit-a-distance-cannot-be-negative = Une distance ne peut pas être négative
# fb054c1e
ui-assembly-edit-an-angle-is-between-0-and = Un angle doit être compris entre 0° et 180°
# c7a93976
ui-assembly-edit-the-value-must-be-between = { $what ->
    [angle] L'angle doit être compris entre { $least } et { $most }
   *[distance] La distance doit être comprise entre { $least } et { $most }
}
# 7ed5b297
ui-assembly-edit-the-value-must-be-at-least = { $what ->
    [angle] L'angle doit être d'au moins { $least }
   *[distance] La distance doit être d'au moins { $least }
}
# dd212a4e
ui-assembly-edit-the-value-must-be-at-most = { $what ->
    [angle] L'angle doit être d'au plus { $most }
   *[distance] La distance doit être d'au plus { $most }
}
# 34f9f231
ui-assembly-edit-least-to-most = { $least } à { $most }
# 76627497
ui-assembly-edit-from-least = À partir de { $least }
# 043d94f4
ui-assembly-edit-up-to-most = Jusqu'à { $most }
# 9bbaf27a
ui-assembly-edit-edit-mate-an-entity-it-took = Modifier la contrainte : une entité sélectionnée n'existe plus sur sa pièce · Sélectionnez-en une autre pour la remplacer
# 365fa611
ui-assembly-edit-mate-pick-a-face-edge-vertex = Contrainte : sélectionnez une face, une arête, un sommet ou un plan d'un composant, ou un composant dans l'arbre pour le verrouiller
# cc2fca16
ui-assembly-edit-mate-pick-a-face-edge-vertex-2 = Contrainte : sélectionnez une face, une arête, un sommet ou un plan d'un autre composant, ou l'un des plans de l'assemblage
# fca93c22
ui-assembly-edit-mate-working-out-what-these-take = Contrainte : recherche des contraintes applicables…
# 337f1802
ui-assembly-edit-pick-another-entity-to-replace-one = sélectionnez une autre entité pour remplacer une entité sélectionnée
# 2f56a4cb
ui-assembly-edit-a-flips-the-alignment = { $a } inverse l'alignement
# 987180b3
ui-assembly-edit-c-cancels = { $c } annule
# f4d0805e
ui-assembly-edit-redundant-the-other-mates-already-hold = Redondante. Les autres contraintes définissent déjà cela.
# 35859112
ui-assembly-edit-both-components-are-fixed = Impossible de déplacer l'un ou l'autre composant, car les deux sont fixes. Libérez-en d'abord un.
# 8c65088d
ui-assembly-edit-over-defines-the-assembly-the-other = Surcontraint l'assemblage. Elle est en conflit avec les autres contraintes.
# 40e1bf69
ui-assembly-edit-over-defines-the-assembly-it-fights = Surcontraint l'assemblage. Elle est en conflit avec { $join }.
# 1aecf7e5
ui-assembly-edit-cannot-be-solved-message = Résolution impossible : { $message }
# 6ec21d68
ui-assembly-edit-one-missing = { $one } introuvable
# 92f4158c
ui-assembly-edit-count-parts-missing = { $count } pièces introuvables
# 7d93188d
ui-assembly-edit-one-broken = { $one } rompue
# 771ce6d7
ui-assembly-edit-count-mates-broken = { $count } contraintes rompues
# 0fa8cf9d
ui-assembly-edit-display-name-fails-at-line-l = { $display_name } a échoué à la ligne { $l }
# 3fc53b3c
ui-assembly-edit-display-name-fails = { $display_name } échoue
# c4e02f51
ui-assembly-edit-count-components-fail = { $count } composants en échec
# d5b3d4cd
ui-assembly-edit-under-defined-dof-free = Sous-contraint · { $dof } libres
# 9f404833
ui-assembly-edit-over-defined-join = Surcontraint · { $join }
# 386b844f
ui-assembly-edit-not-solved-message = Non résolu · { $message }
# 6be36ca4
ui-assembly-edit-missing = Introuvable
# 1246fc93
ui-assembly-edit-fixed = Fixe
# ace2fbe8
ui-assembly-edit-floating-over-defined = Libre · surcontraint
# df4003fc
ui-assembly-edit-floating-dof-free = Libre · DDL libres : { $dof }
# 0ffa9928
ui-assembly-edit-floating-held-by-its-mates = Libre · positionné par ses contraintes
# 0dc60937
ui-assembly-edit-mate = Contrainte
# f1c8c486
ui-assembly-edit-display-name-preview = { $display_name } · Aperçu
# 5648a599
ui-assembly-edit-picking-entities = Sélection des entités
# c66523fc
ui-assembly-edit-plane = Plan
# 32b73cae
ui-assembly-edit-axis = Axe
# 2fc0c524
ui-assembly-edit-point = Point
# 72f9393f
ui-assembly-edit-of = De
# 57fd7a0c
ui-assembly-edit-picked = Sélection
# 42bec375
ui-assembly-edit-mate-takes-it-as-it-takes = Vous pouvez y ajouter une contrainte comme sur une face, une arête ou un sommet
# 71bf9093
ui-assembly-edit-reference = Référence
# baaddf70
ui-assembly-edit-type = Type
# c1ea3f5e
ui-assembly-edit-between = Entre
# 0102fe58
ui-assembly-edit-component-and-component2 = { $component } et { $component2 }
# 1968034b
ui-assembly-edit-angle = Angle
# b7bdf7a2
ui-assembly-edit-distance = Distance
# 9d597870
ui-assembly-edit-alignment = Alignement
# a3b50c47
ui-assembly-edit-state = État
# 435c7831
ui-assembly-edit-suppressed = Désactivée
# be3bac2c
ui-assembly-edit-holds = Satisfaite
# 6ebee118
ui-assembly-edit-redundant = Redondante
# e7cec2a2
ui-assembly-edit-broken-message = Rompue. { UPPER_FIRST($message) }.
# 1c97494a
ui-assembly-edit-mate-display-name-suppressed = Contrainte · { $display_name } · désactivée
# ffc739fb
ui-assembly-edit-mate-display-name = Contrainte · { $display_name }
# 40634b94
ui-assembly-edit-double-click-in-the-tree-also = Vous pouvez aussi double-cliquer dessus dans l'arbre pour le modifier
# 9f718fdb
ui-assembly-edit-edit-mate = Modifier la contrainte
# 7f5aef35
ui-assembly-edit-unsuppress = Réactiver
# 60b19987
ui-assembly-edit-suppress = Désactiver
# 8570a2e1
ui-assembly-edit-part = Pièce
# 50009ce1
ui-assembly-edit-file = Fichier
# 9eaf5c84
ui-assembly-edit-this-assemblys = Celui de cet assemblage
# 2720a003
ui-assembly-edit-f-not-found = { $f } (introuvable)
# dc937b59
ui-assembly-edit-none = Aucun
# 6ba2a0e0
ui-assembly-edit-shown = Affiché
# 7e6fefff
ui-assembly-edit-hidden = Masqué
# a2a08c91
ui-assembly-edit-with-other = avec { $other }
# 1942b319
ui-assembly-edit-with-suppressed = { $with } · désactivée
# adb85cf2
ui-assembly-edit-none-yet = Aucune pour l'instant
# 7b9a9a0f
ui-assembly-edit-locate = Localiser…
# 0fe3c549
ui-assembly-edit-open-part = Ouvrir la pièce
# 2b8b8cc8
ui-assembly-edit-open-assembly = Ouvrir l'assemblage
# 1a693c00
ui-assembly-edit-float = Libérer
# 21f1595b
ui-assembly-edit-fix = Fixer
# 15693cbf
ui-assembly-edit-component-else-hidden = Composant · { $else }{ $hidden }
# 56dd6d83
ui-assembly-edit-floating = Libre
# b9c18182
ui-assembly-edit-hidden-2 = {" "}· masqué
# 381d286d
ui-assembly-edit-locate-finds-its-parts-file = Utilisez Localiser… pour trouver le fichier de la pièce
# 85aadec4
ui-assembly-edit-double-click-its-row-to-open = Double-cliquez sur la ligne pour ouvrir la pièce
# 9dc9a55d
ui-assembly-edit-double-click-to-open-the-assembly = Double-cliquez sur la ligne pour ouvrir l'assemblage
# ce54f0e2
ui-assembly-edit-component = Composant
# db5606c9
ui-assembly-edit-mates = Contraintes
# 8d444ce0
ui-assembly-edit-isolate = Isoler
# 57fd7a0c
ui-assembly-edit-selected = Sélection
# 0b3ce4ee
ui-assembly-edit-shift-click-adds-esc-clears = Maj+clic pour ajouter · Échap efface
# a150ce22
ui-assembly-edit-components = Composants
# e8da2403
ui-assembly-edit-assembly-empty = Assemblage · vide
# f692a9d3
ui-assembly-edit-parts-saved-to-a-file-go = Insérez des pièces enregistrées dans un fichier
# 1dd14ef8
ui-assembly-edit-insert-components = Insérer des composants
# 9813fafb
ui-assembly-edit-definition = Définition
# d1e90a55
ui-assembly-edit-n-fixed-fixed = { $n } · { $fixed } fixes
# 86aa4056
ui-assembly-edit-n-fixed-and-suppressed = { $n } · { $fixed } fixes · { $suppressed } désactivés
# f4256187
ui-assembly-edit-count-suppressed-suppressed = { $count } · { $suppressed } désactivés
# 8885d998
ui-assembly-edit-assembly-components-mates = Assemblage · { $components ->
    [one] { $components } composant
   *[other] { $components } composants
} · { $mates ->
    [one] { $mates } contrainte
   *[other] { $mates } contraintes
}
# 5139f1d9
ui-assembly-edit-select-a-component-or-a-mate = Sélectionnez un composant ou une contrainte pour l'afficher ici
# 920e413c
ui-assembly-edit-status = Statut
# fd550560
ui-assembly-edit-whole = Entier
# d3382f4b
ui-assembly-edit-flat-face-a = Face plane { $a }
# 3fc0eb5a
ui-assembly-edit-flat-face = Face plane
# d041c597
ui-assembly-edit-round-face-radius = Face cylindrique Ø{ $radius }
# d45544d6
ui-assembly-edit-tapered-face = Face conique
# 664c570b
ui-assembly-edit-round-edge-radius = Arête circulaire Ø{ $radius }
# 2f86956b
ui-assembly-edit-edge-along-trim-start-matches = Arête selon { $trim_start_matches }
# 88422335
ui-assembly-edit-straight-edge = Arête rectiligne
# aaabb660
ui-assembly-edit-vertex = Sommet
# 0a14752a
ui-assembly-edit-ball-radius = Sphère Ø{ $radius }
# fc853d2d
ui-assembly-edit-label-a-of-first-b-of = { $label } : { $a } de { $first } ↔ { $b } de { $second }
# ab6b0899
ui-assembly-edit-over-defines = Surcontraint
# 1de301d3
ui-assembly-edit-re-attach = Rattacher
