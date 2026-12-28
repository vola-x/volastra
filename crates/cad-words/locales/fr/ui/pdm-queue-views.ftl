### ui/pdm-queue-views.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 331551b0
ui-pdm-queue-views-pending = En attente
# a88c972f
ui-pdm-queue-views-making = Génération
# 8b898ca3
ui-pdm-queue-views-uploading = Envoi
# 11a6767d
ui-pdm-queue-views-done = Terminé
# 031a8f0f
ui-pdm-queue-views-failed = Échec
# 6b7df4ff
ui-pdm-queue-views-an-item = Un élément
# e03291fb
ui-pdm-queue-views-a-release = Une publication
# 09c55c65
ui-pdm-queue-views-title-level-released-when = { $title } · { $level } · publié { LOWER($when) }
# db2b34ee
ui-pdm-queue-views-outputs-done-of-all = Livrables { $done } sur { $all }
# 9e3d446c
ui-pdm-queue-views-release-queue = File d'attente des publications
# 1132000f
ui-pdm-queue-views-done-of-all-outputs = { $done } livrables sur { $all }
# 52bcd21d
ui-pdm-queue-views-all-outputs-are-made = Tous les fichiers ont été créés.
# 942087cc
ui-pdm-queue-views-retry = Réessayer
# 9791f22c
ui-pdm-queue-views-more-more-pending = { $more } de plus en attente
# 0043cd93
ui-pdm-queue-views-go-on-with-volastra-closed = Continuer après la fermeture de { -app }
# 13d2848a
ui-pdm-queue-views-show-queue = Afficher la file d'attente
# 4707dc0c
ui-pdm-queue-views-the-release-is-final-only-its = La publication est définitive. Seuls ses fichiers sont encore en cours de création.
# 6d12b9e3
ui-pdm-queue-views-step-pdf-dxf-and-pictures-of = Fichiers STEP, PDF, DXF et images des publications faites sur cet ordinateur.
# 84cf26dc
ui-pdm-queue-views-when-you-quit-a-helper-keeps = Quand vous quittez, un programme auxiliaire continue à créer et à envoyer les fichiers jusqu'à ce qu'ils soient terminés. Si cet ordinateur n'est plus utilisé, { -app } peut créer les fichiers manquants sur n'importe quel autre ordinateur.
# ba3bbbe1
ui-pdm-queue-views-loading = Chargement…
# e2e65d42
ui-pdm-queue-views-nothing-in-the-queue = La file d'attente est vide.
# c13bb5d8
ui-pdm-queue-views-made-on-name-s-computer = {" "}· généré sur l'ordinateur de { $name }
# d8114b6b
ui-pdm-queue-views-count-of-count-done = { $count } sur { $count } terminés
# 4012b0d7
ui-pdm-queue-views-at-w = à { $w }
# 35482cdd
ui-pdm-queue-views-on-w = le { $w }
# 34b7bad4
ui-pdm-queue-views-approved-by-join = {" "}· approuvé par { $join }
# 71c70832
ui-pdm-queue-views-released-by-who-when-approved = publié par { $who } { $when }{ $approved }
# 0bc00890
ui-pdm-queue-views-done-of-count = { $done } sur { $count }
# 3bcb2a81
ui-pdm-queue-views-retry-failed = Réessayer les échecs
# 1509f561
ui-pdm-queue-views-save = Enregistrer
# 42510215
ui-pdm-queue-views-the-release = la publication
# acca8e94
ui-pdm-queue-views-n-output-else-of-rel-are = { $n ->
    [one] { $n } fichier pour { $rel } n'est pas encore terminé
    *[other] { $n } fichiers pour { $rel } ne sont pas encore terminés
}
# f4716f3b
ui-pdm-queue-views-the-release-is-final-when-you = La publication est définitive. Quand vous quittez, un programme auxiliaire continue à créer et à envoyer ses fichiers jusqu'à ce qu'ils soient terminés.
# d3d4ff93
ui-pdm-queue-views-the-release-is-final-when-you-2 = La publication est définitive. Quand vous quittez, les fichiers attendent la prochaine ouverture de { -app }.
# 05e705d4
ui-pdm-queue-views-title-s-kind-failed-retry-it = La création de { $kind } pour { $title } a échoué. Réessayez ici ou sur n'importe quel ordinateur.
# 04420fff
ui-pdm-queue-views-quit-and-go-on-in-background = Quitter et continuer en arrière-plan
# b3eb37ac
ui-pdm-queue-views-quit = Quitter
# 5102ac13
ui-pdm-queue-views-quit-volastra = Quitter { -app }
# d3c54e39
ui-pdm-queue-views-save-all = Tout enregistrer
# abc7e989
ui-pdm-queue-views-files = Fichiers
# 9523d9fb
ui-pdm-queue-views-yesterday = hier
# 652bcc3a
ui-pdm-queue-views-item = Élément
# b2439bcb
ui-pdm-queue-views-output = Livrable
# a3b50c47
ui-pdm-queue-views-state = État
# 0a54124f
ui-pdm-queue-views-n-outputs-state = { $n } { $state ->
    [done] { $n ->
        [one] terminé
       *[other] terminés
    }
    [making] en cours de génération
    [uploading] en cours d'envoi
    [pending] en attente
   *[failed] en échec
}
