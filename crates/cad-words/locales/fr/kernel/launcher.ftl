### kernel/launcher.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 5385de69
kernel-launcher-its-last-output-trim-end = ; dernière sortie :{"\u000A"}{ $trim_end }
# b588d83d
kernel-launcher-volastras-engine-was-not-found-looked = Le noyau de { -app } est introuvable. Il devrait se trouver ici : { $join }. Compilez-le avec make engine, ou définissez { $env } avec son chemin.
# 763d6147
kernel-launcher-could-not-run-path-error = impossible d'exécuter { $path } : { $error }
# 94429f3a
kernel-launcher-the-engine-exited-before-it-was = le noyau s'est arrêté avant d'être prêt ({ $status }){ $output }
# 1a2bf605
kernel-launcher-the-engine-was-not-ready-after = le noyau n'était pas prêt après { $secs } s et a été arrêté{ $output }
# b9a0f61d
kernel-launcher-protocol-version-mismatch-app-speaks-expected = l'app et le noyau sont de versions différentes (l'app utilise le protocole { $expected }, le noyau { $actual })
# 521e5548
kernel-launcher-the-engine-did-not-answer-kernel = le noyau a démarré mais n'a pas répondu : { $error }{ $output }
# 31960fe0
kernel-launcher-the-engines-start-was-stopped = le démarrage du noyau a été arrêté
# 7923a646
kernel-launcher-its-pipes-were-not-opened = ses canaux n'ont pas été ouverts
# a90ce01b
kernel-launcher-bad-sentinel-line-line = ligne sentinelle incorrecte : { $line }
# 69a14f0f
kernel-launcher-closed-its-output = connexion fermée
