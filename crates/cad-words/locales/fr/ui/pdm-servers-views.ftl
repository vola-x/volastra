### ui/pdm-servers-views.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 67b180f6
ui-pdm-servers-views-volastra-uses-this-one-kept = { -app } utilise celui-ci, il reste donc en marche
# afaaa52c
ui-pdm-servers-views-stop-the-others-stopping-does = Arrêter les autres : { $stopping_does }
# ba0eb249
ui-pdm-servers-views-in-use = Utilisé
# 982c0fef
ui-pdm-servers-views-use-this-one = Utiliser celui-ci
# bbe85741
ui-pdm-servers-views-stopping = Arrêt…
# 57c9c563
ui-pdm-servers-views-quit-that-volastra = Quitter ce { -app }
# cae7d57b
ui-pdm-servers-views-stop = Arrêter
# 71a59b43
ui-pdm-servers-views-servers-on-this-computer = Serveurs sur cet ordinateur
# 2eaf1f9c
ui-pdm-servers-views-looking = Recherche…
# 79629d1b
ui-pdm-servers-views-look-again = Chercher à nouveau
# 215e8455
ui-pdm-servers-views-n-imbrex-servers-are-running-on = { $n } serveurs { -pdm } sont en marche sur cet ordinateur, et { -app } utilise celui à l'adresse { $listen }. Arrêtez les autres pour que { -app } ne puisse pas se connecter au mauvais.
# d6752f8d
ui-pdm-servers-views-n-imbrex-servers-are-running-on-2 = { $n } serveurs { -pdm } sont en marche sur cet ordinateur, mais { -app } en utilise un autre ({ $server }). Choisissez celui à garder avec Utiliser celui-ci, puis arrêtez les autres.
# 99477bf8
ui-pdm-servers-views-stop-the-others = Arrêter les autres…
# dc5f35c4
ui-pdm-servers-views-imbrex-servers-on-this-computer = Serveurs { -pdm } sur cet ordinateur
# a1493d07
ui-pdm-servers-views-looking-for-the-imbrex-servers-running = Recherche de serveurs { -pdm } sur cet ordinateur…
# d9aaea84
ui-pdm-servers-views-one-imbrex-server-runs-here-at = Un serveur { -pdm } est en marche sur cet ordinateur, à l'adresse { $listen }. C'est celui que { -app } utilise.
# dd8bff90
ui-pdm-servers-views-one-imbrex-server-runs-here-and = Un serveur { -pdm } est en marche sur cet ordinateur, mais { -app } en utilise un autre. Pour changer, choisissez Utiliser celui-ci dans Paramètres › { -pdm }.
# 95b53670
ui-pdm-servers-views-no-imbrex-server-runs-on-this = Aucun serveur { -pdm } n'est en marche sur cet ordinateur.
# eb67c7a9
ui-pdm-servers-views-stop-the-other-is-some-imbrex = { $is_some ->
    [one] Arrêter l'autre serveur { -pdm } ?
   *[other] Arrêter les { $is_some } autres serveurs { -pdm } ?
}
# e81dc4c5
ui-pdm-servers-views-volastra-uses-the-one-at-listen = { -app } utilise celui à l'adresse { $listen }. Chacun des autres a sa propre base de données, et { -app } pourrait se connecter à l'un d'eux par erreur. Les arrêter ne supprime pas leurs bases de données, et vous pouvez les redémarrer.
# 9020be17
ui-pdm-servers-views-n-imbrex-servers-are-running-on-3 = { $n } serveurs { -pdm } sont en marche sur cet ordinateur, mais { -app } en utilise un autre ({ $server }). Dans Paramètres › { -pdm }, choisissez celui à garder avec Utiliser celui-ci, puis arrêtez les autres.
# 71f9948f
ui-pdm-servers-views-stopping-the-other-servers = Arrêt des autres serveurs…
# 0ef97184
ui-pdm-servers-views-count-to-stop-a-few-seconds = { $count } seront arrêtés. Chacun prend quelques secondes.
# cc2623b6
ui-pdm-servers-views-count-servers-are-still-running = { $count ->
    [1] Un serveur est encore en marche
   *[other] { $count } serveurs sont encore en marche
}
# f6b2097b
ui-pdm-servers-views-process-pid-why = Processus { $pid } : { $why }.
# 410f50d1
ui-pdm-servers-views-keep-them-running = Les laisser en marche
# 7d9eb7ac
ui-pdm-servers-views-close = Fermer
# a373d1a6
ui-pdm-servers-views-stop-the-others-2 = Arrêter les autres
# df0fe9e0
ui-pdm-servers-views-try-again = Réessayer
