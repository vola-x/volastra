### ui/recovery.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d092b51f
ui-recovery-what-was-not-saved-the-engine = { $what } n'a pas été enregistré, car le noyau s'est arrêté pendant l'enregistrement
# 84ac2472
ui-recovery-task-stopped-the-engine = Le noyau s'est arrêté : { $task }
# 8e5b036e
ui-recovery-stop-restarts-the-engine = Arrêter redémarre le noyau
# a1a36018
ui-recovery-the-part-opens-again-as-it = La pièce sera rouverte telle qu'elle est maintenant.
# 7197a2e5
ui-recovery-changes-to-label-since-its-autosave = Les modifications de { $label } depuis son enregistrement automatique { $at } sont perdues.
# 2da7606d
ui-recovery-changes-to-label-since-it-was = Les modifications de { $label } depuis son enregistrement { $at } sont perdues.
# 29089563
ui-recovery-changes-to-label-since-it-was-2 = Les modifications de { $label } depuis son dernier enregistrement sont perdues.
# 9b5b4dba
ui-recovery-changes-to-label-since-it-was-3 = Les modifications de { $label } depuis son importation sont perdues.
# 387f0600
ui-recovery-label-has-never-been-saved-or = { $label } n'a jamais été enregistré, même automatiquement, tout est donc perdu.
# 92016883
ui-recovery-changes-since-the-last-save-or = Les modifications depuis le dernier enregistrement, manuel ou automatique, sont perdues dans { $names }.
# 4012b0d7
ui-recovery-at-w = à { $w }
# 35482cdd
ui-recovery-on-w = le { $w }
# 7ddb44d8
ui-recovery-just-now = à l'instant
# 06c5cd85
ui-recovery-s-min-ago = il y a { $s } min
# 23444275
ui-recovery-s-h-ago = il y a { $s } h
# 9d8d71c9
ui-recovery-value-days-ago = il y a { $value } jours
# f59ab8d1
ui-recovery-untitled = Sans titre
# f8a3bed9
ui-recovery-autosave-has-no-folder = Il n'y a pas de dossier pour les enregistrements automatiques
# 711354ab
ui-recovery-it-was-writing-to-d = {" "}L'enregistrement se faisait dans { $d }.
# bb92e751
ui-recovery-autosave-failed = Échec de l'enregistrement automatique
# 94cebce1
ui-recovery-message-place-volastra-tries-again-in = { $message }{ $place } { -app } réessaiera dans { $as_secs } minutes. Enregistrez pour conserver vos modifications.
# c88a1c05
ui-recovery-the-folder-for-autosaves-could-not = Le dossier des enregistrements automatiques n'a pas pu être créé
# 8a2160e4
ui-recovery-engine-name-stopped-and-could-not = { $engine_name } s'est arrêté et n'a pas pu être redémarré
# 211d85a7
ui-recovery-engine-stopped-and-was-started-again = { $engine } s'est arrêté et a été redémarré
# 2c8d9124
ui-recovery-engine-was-started-again = { $engine } a été redémarré
# 723b2cb1
ui-recovery-kernel-process-is-gone-why = le noyau s'est arrêté : { $why }
# f2aeb179
ui-recovery-it-stopped-restarts-times-in-as = Le noyau s'est arrêté { $restarts } fois en { $as_secs } minutes, il n'a donc pas été redémarré.
# 64c699bf
ui-recovery-restart-starts-it-and-opens-your = Redémarrer démarre le noyau et ouvre vos pièces telles qu'elles étaient au dernier enregistrement, manuel ou automatique.
# 08130ad3
ui-recovery-engine-keeps-stopping = { $engine } s'est arrêté à plusieurs reprises
# 6b983a81
ui-recovery-restart = Redémarrer
# 31bd4c81
ui-recovery-the-engine-is-starting = Le noyau démarre
# 61ed9fcc
ui-recovery-the-engine-is-running = Le noyau est en cours d'exécution
# 69bb4508
ui-recovery-engine-name-was-started-again = { $engine_name } a été redémarré
# d38c5715
ui-recovery-the-copy = La copie
# 1489ce22
ui-recovery-opening-path = Ouverture de { $path }
# 9e3856ee
ui-recovery-not-running = Arrêté
# daf07753
ui-recovery-the-engine = Le noyau
# c968e300
ui-recovery-opening-label-again = Réouverture de { $label }
# 56408d11
ui-recovery-join-opened-again-from-the-last = { $join } a été rouvert à partir du dernier enregistrement automatique
# c57878f7
ui-recovery-join-opened-again-from-its-file = { $join } a été rouvert à partir de son fichier. Les modifications depuis le dernier enregistrement sont perdues.
# 45d8f9e7
ui-recovery-join-had-never-been-saved-or = { $join } n'avait jamais été enregistré, même automatiquement, et est maintenant vide
# ceb9b1b2
ui-recovery-the-autosaves-were-thrown-away = Les enregistrements automatiques ont été supprimés
# 5ec7ca48
ui-recovery-nothing-to-recover = Il n'y a rien à récupérer
# 2de6700b
ui-recovery-recovering-label = Récupération de { $label }
# 67f17cdd
ui-recovery-label-could-not-be-recovered = Impossible de récupérer { $label }
# 2a50cfbf
ui-recovery-message-its-autosave-is-kept-in = { $message } Son enregistrement automatique est dans { $dir }. Vous pourrez le récupérer à la prochaine ouverture de { -app }.
# 4b1597cc
ui-recovery-recovered-from-the-last-autosave-save = Récupéré à partir du dernier enregistrement automatique. Enregistrez pour le conserver.
# 80be7fb8
ui-recovery-the-autosaves-not-recovered-are-kept = Les enregistrements automatiques que vous n'avez pas récupérés sont dans { $join }. Vous pourrez les récupérer à la prochaine ouverture de { -app }.
# 5cb4a701
ui-recovery-dir-is-not-a-scratch-folder = { $dir } n'est pas un dossier temporaire
# 0da8ec96
ui-recovery-debug-recovery-root-needs = debug.recovery_root demande {"{"}"dir"{"}"}
# 06e6d93a
ui-recovery-no-recovery-folder-debug-recovery-root = Il n'y a pas de dossier de récupération. Utilisez d'abord debug.recovery_root.
# c23fde3c
ui-recovery-debug-engine-takes-or = debug.engine accepte {"{"}"fail": kind{"}"} ou {"{"}"start": "held"|"release"{"}"}
# 9523d9fb
ui-recovery-yesterday = hier
