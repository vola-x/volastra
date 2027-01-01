### pdm-cloud/run.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c85133e7
pdm-cloud-run-setup-stopped = La configuration s'est arrêtée sur le serveur pendant { $part ->
    [download] le téléchargement de { -pdm }
    [database] le démarrage de la base de données
    [program] le démarrage de { -pdm }
    [name] l'attente du domaine
   *[other] le démarrage
 }
# be72f218
pdm-cloud-run-the-temporary-key-could-not-be-deleted = Impossible de supprimer de votre compte DigitalOcean la clé temporaire qui a créé le bucket Spaces. Choisissez « Réessayer » pour la supprimer.
# 452b9e4c
pdm-cloud-run-the-database-took-too-long = Le démarrage de la base de données a pris trop de temps
# 61259cca
pdm-cloud-run-no-address-was-reserved = DigitalOcean n'a pas réservé d'adresse pour le serveur
# c3183ca6
pdm-cloud-run-the-server-took-too-long = Le démarrage du serveur a pris trop de temps
# 7a17343b
pdm-cloud-run-the-server-did-not-respond = Le serveur n'a pas répondu après sa configuration. Le journal de configuration sur le serveur est { $log }.
# 1354ee55
pdm-cloud-run-a-certificate-could-not-be-created = Impossible de créer un certificat. Vérifiez que l'enregistrement DNS pointe vers le serveur.
