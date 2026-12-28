### ui/files.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 9c178317
ui-files-part-assembly-drawing-and-algo = {"."}{ $part }, .{ $assembly }, .{ $drawing } et .{ $algo }
# 172378bb
ui-files-path-was-saved-by-an-earlier = { $path } a été enregistré par une version antérieure de { -app } et ne peut pas être ouvert. Cette version ouvre les fichiers { $extensions_said }.
# d19d149a
ui-files-open-path-first = Impossible d'utiliser { $path } ici. Ouvrez d'abord le fichier et enregistrez-le, puis utilisez le fichier enregistré.
# fa3f3da1
ui-files-this-engine-saves-extensions-said-files = Les fichiers sont enregistrés en { $extensions_said }. Nommez le fichier { $kind }.
# dcebdb40
ui-files-one-is-already-there = { $one } existe déjà
# 01066413
ui-files-first-and-count-more-are-already = { $count ->
    [one] { $first } et { $count } autre fichier existent déjà
    *[other] { $first } et { $count } autres fichiers existent déjà
}
# 7ee873bc
ui-files-the-file-is-already-there = Un fichier portant ce nom existe déjà
# e8185df5
ui-files-path-changed-on-disk-since-you = { $path } a été modifié par un autre programme après { $opened ->
    [saved] votre enregistrement
    *[opened] son ouverture
}
# 7bd01619
ui-files-in-place-replace-writes-over-them = Dans { $place }. Remplacer { $n ->
    [one] l'écrase
    *[other] les écrase
}. Utilisez Enregistrer sous… pour choisir un autre emplacement.
# dcc563d4
ui-files-another-program-or-another-volastra-wrote = Un autre programme ou une autre fenêtre de { -app } a modifié ce fichier. Remplacer écrase ces modifications, et Enregistrer sous… garde les deux.
# ecc206d9
ui-files-nothing-can-be-saved-while-the = Rien ne peut être enregistré tant que le noyau n'est pas en cours d'exécution
# 344ad75d
ui-files-failed-to-process-features = { $total ->
    [one] 1 fonction sur 1 n'a pas pu être traitée
   *[other] { $failed } fonctions sur { $total } n'ont pas pu être traitées
}
# 631019f3
ui-files-feature-geometry-was-imported-but = La géométrie des fonctions a été importée, mais elle n'est pas modifiable.
# 9bfd4b5c
ui-files-some-feature-geometry-was-imported = Une partie de la géométrie des fonctions a été importée, mais elle n'est pas modifiable. Le reste n'a pas été importé.
# 439326b2
ui-files-geometry-was-not-imported = { $n ->
    [one] La géométrie de la fonction n'a pas été importée.
   *[other] La géométrie des fonctions n'a pas été importée.
}
# 5b6245fd
ui-files-some-bodies-may-be-wrong = Certains corps de { $file } sont peut-être incorrects
# a29e2981
ui-files-check-the-bodies-listed = Certaines formes ne correspondent pas au fichier d'origine. Vérifiez les corps indiqués dans « Détails ».
# ffdd7319
ui-files-body-does-not-match = { $body } : la forme ne correspond pas au fichier d'origine
# eaa1aabf
ui-files-row-step-why = { $row } (« { $step } » dans le fichier d'origine) : { $why }
# 06604be5
ui-files-step-not-imported-because = { $step } : non importé, car { $why }
# d4913b0a
ui-files-failed-to-import-relations = { $n ->
    [one] 1 relation ou cote d'esquisse n'a pas pu être importée
   *[other] { $n } relations ou cotes d'esquisse n'ont pas pu être importées
}
# bf50030a
ui-files-sketch-geometry-is-correct-but = La géométrie de l'esquisse est correcte, mais certaines parties peuvent être libres de bouger.
# 50635c51
ui-files-failed-to-import-linked-copies = { $n ->
    [one] 1 copie liée n'a pas pu être importée
   *[other] { $n } copies liées n'ont pas pu être importées
}
# 7e776766
ui-files-some-linked-copies-are-not = Certains types de copies liées ne sont pas pris en charge.
# ef205183
ui-files-name-why = { $name } : { $why }
# c4089613
ui-files-failed-to-import-parts = { $n ->
    [one] 1 pièce n'a pas pu être importée
   *[other] { $n } pièces n'ont pas pu être importées
}
# 32f03a43
ui-files-the-other-parts-are-in-place = Les autres pièces sont à leur position d'origine.
# 27b3c634
ui-files-failed-to-import-joints = { $total ->
    [one] 1 liaison sur 1 n'a pas pu être importée
   *[other] { $failed } liaisons sur { $total } n'ont pas pu être importées
}
# d5791416
ui-files-parts-are-in-place-but-some = Les pièces sont à leur position d'origine, mais certaines peuvent bouger plus librement.
# 85088314
ui-files-constraints-were-not-imported = Les contraintes de { $file } n'ont pas été importées
# c8146992
ui-files-parts-are-in-place-but-free = Les pièces sont à leur position d'origine, mais elles peuvent bouger librement.
# bc6813a0
ui-files-parts-are-geometry-only = { $n ->
    [one] Seule la géométrie de 1 pièce a été importée
   *[other] Seule la géométrie de { $n } pièces a été importée
}
# 77156867
ui-files-they-have-no-features = { $n ->
    [one] Cette pièce n'a aucune fonction modifiable.
   *[other] Ces pièces n'ont aucune fonction modifiable.
}
# 55c83892
ui-files-not-all-of-file-could-be = Une partie de { $file } n'a pas pu être lue
# 96c9a8be
ui-files-something-in-it-did-not-come = Une partie du fichier n'a pas pu être chargée. Vérifiez le modèle avant d'enregistrer par-dessus le fichier.
# 1e7c97b5
ui-files-locate-needs-a-path-here = Localiser a besoin d'un chemin : {"{"}"path": "…"{"}"}
# 1509f561
ui-files-save = Enregistrer
# ed077f3d
ui-files-open = Ouvrir
# b229562e
ui-files-the-panel-panel-did-not-open = macOS n'a pas pu ouvrir la fenêtre { $panel }. Réessayez.
# 7de44524
ui-files-recent-shows-all-computer-or-pdm = Récents doit être all, computer ou pdm, pas { $which }
# aaa405b4
ui-files-there-are-no-recent-files = Il n'y a aucun fichier récent
# 6d99e051
ui-files-open-a-part-or-a-drawing = Ouvrez une pièce ou une mise en plan pour l'enregistrer
# 9ba2c501
ui-files-what-was-not-saved-e = Impossible d'enregistrer { $what } : { $e }
# 2459f433
ui-files-a-toast = Une notification
# cb3c9914
ui-files-nothing-to-save = Il n'y a rien à enregistrer
# 476eb883
ui-files-name-edited = { $name } — Modifié
# 1d9d3f1b
ui-files-open-needs-a-path-here = Ouvrir a besoin d'un chemin : {"{"}"path": "…"{"}"}
# 60549738
ui-files-path-could-not-be-opened-it = { $path } n'a pas pu être ouvert. Il n'est pas à l'emplacement { $to_string }, et a peut-être été déplacé ou supprimé.
# e3ebaa16
ui-files-not-found = Introuvable
# e18118e6
ui-files-opening-path = Ouverture de { $path }…
# b5ad741a
ui-files-reading-path = Lecture de { $path }
# e3e367c7
ui-files-not-sent-to-an-engine-yet = il n'a pas encore été envoyé à un noyau
# f2059cd3
ui-files-read-in-the-first-engine-which = il est lu par le noyau principal, qui doit continuer à fonctionner
# d0e63058
ui-files-its-engine-holds-other-documents = son noyau a d'autres documents ouverts
# f8081323
ui-files-its-engine-has-stopped-already = son noyau s'est déjà arrêté
# 0c4b94de
ui-files-name-could-not-be-opened = Impossible d'ouvrir { $name }
# 9de9cbb3
ui-files-name-could-not-be-opened-message = Impossible d'ouvrir { $name } : { $message }
# b8c62486
ui-files-importing-path = Importation de { $path }…
# 321f179c
ui-files-imported = Importé
# 4b3ec98b
ui-files-importing-path-2 = Importation de { $path }
# d643ff17
ui-files-path-could-not-be-read-as = Impossible de lire { $path } comme fichier STEP
# 5b523ced
ui-files-recovered-label = Récupération de { $label } terminée
# 2b880e38
ui-files-opened-label = Ouverture de { $label } terminée
# a092bcc3
ui-files-opened-path = Ouverture de { $path } terminée
# cb82c880
ui-files-close-label = Fermer { $label }
# 660d24e0
ui-files-the-copy-was-not-saved-why = La copie n'a pas été enregistrée : { $why }
# 53c60675
ui-files-saved-a-copy-as-path-this = Copie enregistrée sous { $path }. Cet onglet garde l'élément d'origine ouvert.
# 91402e35
ui-files-path-could-not-be-opened = Impossible d'ouvrir { $path }
# 67567c9a
ui-files-path-could-not-be-opened-message = Impossible d'ouvrir { $path } : { $message }
# da160f8f
ui-files-what-was-not-saved = Impossible d'enregistrer { $what }
# 5e2935cb
ui-files-what-was-not-saved-message = Impossible d'enregistrer { $what } : { $message }
# 35c5fe43
ui-files-not-saved-yet = Pas encore enregistré
# 367b04eb
ui-files-only-imbrex-writes-in-that-folder = Impossible d'enregistrer dans ce dossier. Utilisez Valider pour garder vos modifications dans { -pdm }.
# 521f6daf
ui-files-path-is-open-in-another-tab = { $path } est ouvert dans un autre onglet. Utilisez un autre nom, ou fermez d'abord cet onglet.
# 10e560e1
ui-files-target-was-not-saved = Impossible d'enregistrer { $target }
# 09b99fdc
ui-files-debug-touch-file-needs-a-path = debug.touch_file demande un chemin
# 9fedd082
ui-files-path-is-not-a-scratch-file = { $path } n'est pas un fichier temporaire
# 7f46cd09
ui-files-target-changed-on-disk = { $target } a changé sur le disque
# b15af524
ui-files-save-as-needs-a-path-here = Enregistrer sous a besoin d'un chemin : {"{"}"path": "…"{"}"}
# 79591182
ui-files-that-part-is-not-open = Cette pièce n'est pas ouverte
# 59b332d9
ui-files-saving-a-copy-as-to = Enregistrement d'une copie sous { $to }…
# f1f1f303
ui-files-saving-shown = Enregistrement de { $shown }…
# ad38473e
ui-files-saved-target = Enregistrement de { $target } terminé
# 2f053f57
ui-files-saved-p = Enregistrement de { $p } terminé
# e46134ad
ui-files-no-close = il n'y a pas de Fermer
# 87a41db9
ui-files-not-sent-to-imbrex-its-part = Non envoyé à { -pdm }, car sa pièce n'a pas été enregistrée
# 6453303f
ui-files-saved-a-copy-as-path = Copie enregistrée sous { $path }
# 759bf276
ui-files-name-is-not-a-part-or = { $name } n'est ni une pièce ni un assemblage
# cc4fc790
ui-files-a-copy-is-of-a-part = Enregistrer une copie a besoin d'une pièce ou d'un assemblage, et d'un chemin
