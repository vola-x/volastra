### ui/file-views.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ed077f3d
ui-file-views-open = Ouvrir
# 7060e824
ui-file-views-add-model = Ajouter un modèle
# 8aa318eb
ui-file-views-insert = Insérer
# ee867dc4
ui-file-views-locate = Localiser
# c1c1009d
ui-file-views-update = Mettre à jour
# 342ea0c2
ui-file-views-it-has-a-sketch-open-exit = Une esquisse est encore ouverte. Quittez l'esquisse, puis enregistrez, sinon vos modifications non enregistrées seront perdues.
# b3afd920
ui-file-views-your-changes-are-lost-if-you = Vos modifications seront perdues si vous ne les enregistrez pas.
# 41064124
ui-file-views-names-which-it-uses-have-changes = { $n ->
    [one] { $names }, utilisé ici, a aussi des modifications non enregistrées. Enregistrer l'enregistrera aussi.
    *[other] { $names }, utilisés ici, ont aussi des modifications non enregistrées. Enregistrer les enregistrera aussi.
}
# 3894e21d
ui-file-views-running-stop-running2-and-close = { $running }. { $several ->
    [yes] Les arrêter
    *[no] L'arrêter
} et fermer ?
# dae07492
ui-file-views-closing-name-closes-its-terminal = Fermer { $name } ferme son terminal.
# c3c358ff
ui-file-views-closing-name-stops-running-what-is = Fermer { $name } { $several ->
    [yes] les arrête
    *[no] l'arrête
}. Les résultats obtenus jusqu'ici seront perdus.
# 52f878ed
ui-file-views-esc = Échap
# 19a3a344
ui-file-views-stop-and-close = Arrêter et fermer
# bb3c4e3b
ui-file-views-save-changes-to-name-before-closing = Enregistrer les changements apportés à { $name } avant de fermer ?
# 1bb6a504
ui-file-views-r-closing-stops-it = { $r }. La fermeture { $several ->
    [yes] les arrête
    *[no] l'arrête
}.
# 20961bde
ui-file-views-dont-save = Ne pas enregistrer
# 1509f561
ui-file-views-save = Enregistrer
# e1814615
ui-file-views-in-its-terminal = {" "}dans son terminal
# 001c9847
ui-file-views-save-the-changed-part-too = Enregistrer aussi la pièce modifiée ?
# 289c2eb4
ui-file-views-save-the-changed-assembly-too = Enregistrer aussi l'assemblage modifié ?
# 8901356c
ui-file-views-save-the-n-changed-parts-too = Enregistrer aussi les { $n } pièces modifiées ?
# 425f1ac8
ui-file-views-save-the-n-changed-files-too = Enregistrer aussi les { $n } fichiers modifiés ?
# c452bce2
ui-file-views-name-uses-assemblies-with-changes-not = { $name } utilise { $sub ->
    [yes] { $n ->
    [one] un assemblage
    *[other] des pièces et des assemblages
}
    *[no] { $n ->
    [one] une pièce
    *[other] des pièces
}
} avec des modifications non enregistrées. Enregistrez tout pour garder l'assemblage tel qu'il est maintenant. Si vous n'enregistrez que l'assemblage, ses contraintes utiliseront { $sub ->
    [yes] { $n ->
    [one] ce sous-assemblage tel qu'il a été enregistré
    *[other] les pièces telles qu'elles ont été enregistrées
}
    *[no] les pièces telles qu'elles ont été enregistrées
} la dernière fois.
# c8c921d7
ui-file-views-assembly-only = L'assemblage seul
# d3c54e39
ui-file-views-save-all = Tout enregistrer
# b5d122f5
ui-file-views-closing-the-tab-stops-running-what = Fermer l'onglet { $several ->
    [yes] les arrête
    *[no] l'arrête
}, et les résultats obtenus jusqu'ici seront perdus. Les résultats terminés restent avec la pièce. Utilisez Évaluer › { $mode } pour les revoir.
# 1320b017
ui-file-views-delete-label = Supprimer { $label } ?
# b545dd16
ui-file-views-it-cant-be-undone = Cette action ne peut pas être annulée.
# e2d0a549
ui-file-views-delete = Supprimer
# 95e15439
ui-file-views-replace = Remplacer
# a4b76af5
ui-file-views-save-as = Enregistrer sous…
# 0366a26f
ui-file-views-delete-children = Supprimer les enfants
# c5d50770
ui-file-views-fails = Échoue
# 27be4511
ui-file-views-turn-on-delete-children-to-choose = Activez Supprimer les enfants pour choisir
# efabe68d
ui-file-views-sketches-stay-as-separate-rows-when = { $count ->
    [one] Si cette option est désactivée, { $sketches } reste sur une ligne séparée
    *[other] Si cette option est désactivée, { $sketches } restent sur des lignes séparées
}
# b6c7bd27
ui-file-views-delete-absorbed-sketches = Supprimer les esquisses absorbées
# 360c3ed9
ui-file-views-label-is-new-it-goes-with = { $label } n'a jamais été enregistré. Il sera abandonné avec tout son contenu.
# c0d7cdda
ui-file-views-label-goes-back-to-how-it = { $label } reviendra à son état au moment où vous l'avez ouvert.
# 0fbdccbd
ui-file-views-discard-the-changes-to-label = Abandonner les changements apportés à { $label } ?
# eb1a70e3
ui-file-views-discard = Abandonner
# 9c7ddafe
ui-file-views-r-stop-it-or-them-and = { $r }. { $several ->
    [yes] Les arrêter
    *[no] L'arrêter
} et quitter ?
# 8fc8be9a
ui-file-views-save-changes-to-unsaved-before-quitting = Enregistrer les changements apportés à { $unsaved } avant de quitter ?
# 95f5d059
ui-file-views-save-changes-to-n-documents-before = Enregistrer les changements de { $n } documents avant de quitter ?
# cd113b6d
ui-file-views-save-your-changes-before-quitting = Enregistrer les { $n } éléments non enregistrés avant de quitter ?
# dc20b3d5
ui-file-views-library = Bibliothèque
# 23e39291
ui-file-views-saving = Enregistrement…
# 6c05a8d8
ui-file-views-the-engine-is-not-running-so = Le noyau ne fonctionne pas, rien ne peut donc être enregistré maintenant. Vous pourrez récupérer le dernier enregistrement automatique quand vous rouvrirez { -app }.
# c5ba2322
ui-file-views-quitting-stops-what-runs-what-is = Quitter arrête tout ce qui est en cours. Les résultats obtenus jusqu'ici seront perdus.
# 8f6ea93f
ui-file-views-r-quitting-stops-it-or-them = { $r }. Quitter { $several ->
    [yes] les arrête
    *[no] l'arrête
}.
# 9acd68dc
ui-file-views-stop-and-quit = Arrêter et quitter
# 35c5fe43
ui-file-views-not-saved-yet = Pas encore enregistré
# cba79b91
ui-file-views-autosaved-now = enregistré automatiquement { $now }
# 124bfabd
ui-file-views-recover-label = Récupérer { $label } ?
# 2a90c9b2
ui-file-views-recover-n-documents = Récupérer { $n } documents ?
# 7cde889a
ui-file-views-volastra-stopped-before-this-work-was = { -app } s'est arrêté avant l'enregistrement de ce travail. Voici le dernier enregistrement automatique. Enregistrez-le pour le garder.
# ccb4c324
ui-file-views-not-now = Plus tard
# 0c5327fd
ui-file-views-recover = Récupérer
# b3eb37ac
ui-file-views-quit = Quitter
# df0fe9e0
ui-file-views-try-again = Réessayer
# ca5cd6e0
ui-file-views-no-body-here-is-sheet-metal = Il n'y a pas de corps de tôlerie ici
# fab38200
ui-file-views-export-label = Exporter { $label }
# 2f343666
ui-file-views-format = Format
# a150ce22
ui-file-views-components = Composants
# 28ab6e76
ui-file-views-all-count-where-they-are = Tous ({ $count }), dans leur position actuelle
# f80ef175
ui-file-views-bodies = Corps
# 7df3b434
ui-file-views-all-all = Tous ({ $all })
# f358567e
ui-file-views-selected-picked = Sélectionnés ({ $picked })
# 7d46824c
ui-file-views-the-bodies-a-face-of-which = Seulement les corps ayant une face sélectionnée
# f2b783e5
ui-file-views-mesh = Maillage
# 7c4fd9a5
ui-file-views-a-file-per-body = Un fichier par corps
# dcc846b0
ui-file-views-one-stl-per-body-named-after = Un fichier STL par corps, portant le nom du corps
# 955cba28
ui-file-views-bodies-exact-geometry = { $bodies ->
    [one] Un corps
   *[other] { $bodies } corps
}, géométrie exacte
# d72768e8
ui-file-views-bodies-laid-flat-1-1-in = { $bodies ->
    [one] Le développé d'un corps de tôlerie
    *[other] Les développés de { $bodies } corps de tôlerie
}, 1:1 en mm. Les lignes, les arcs et les cercles sont sur CUT, et les plis sur BEND_UP et BEND_DOWN.
# 6954ae47
ui-file-views-bodies-as-mesh-facets-within-units = { $bodies ->
    [one] Un corps volumique
    *[other] { $bodies } corps volumiques
} en { $mesh }, à { $units } au plus de la surface
# 58916101
ui-file-views-objects-in-their-materials-colours = objets aux couleurs de leurs matériaux
# 58f6c170
ui-file-views-a-file-each = un fichier chacun
# 65440557
ui-file-views-one-mesh = un seul maillage
# 75998fd5
ui-file-views-what-writes-target-in-home-relative = { $what }. Enregistre { $target } dans { $home_relative }. Utilisez Enregistrer sous… pour choisir un autre dossier.
# d2b245ff
ui-file-views-written-w = Écrit : { $w }
# 7d9eb7ac
ui-file-views-close = Fermer
# a2dd9cbb
ui-file-views-exporting = Export…
# 36648955
ui-file-views-export = Exporter
# abbc4dff
ui-file-views-components-where-they-are-exact-geometry = { $components ->
    [one] Un composant
    *[other] { $components } composants
} { $components ->
    [one] dans sa position actuelle
    *[other] dans leur position actuelle
}, géométrie exacte
# 99e80c70
ui-file-views-surface-bodies-are-left-out = . Les corps surfaciques ne sont pas inclus.
# 47e3f6a1
ui-file-views-in-users = dans { $users }
# af07edee
ui-file-views-quality-tolerance = { $quality } { $tolerance }
