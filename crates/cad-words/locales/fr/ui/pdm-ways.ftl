### ui/pdm-ways.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# ff450208
ui-pdm-ways-this-local-imbrex-server-was-set = Ce serveur { -pdm } local a été configuré par un { -app } plus ancien, sans moteur de conteneurs. { -app } ne peut pas le démarrer, l'arrêter ni le supprimer.
# 8c826697
ui-pdm-ways-the-imbrex-server-is-not-out = Le serveur { -pdm } est à jour
# 1c9389ea
ui-pdm-ways-the-imbrex-server-at-address-must = Le serveur { -pdm } à l'adresse { $address } doit être mis à jour. La synchronisation est désactivée jusque-là.{ $versions }
# 2accd913
ui-pdm-ways-no-local-imbrex-server-is-set = Aucun serveur { -pdm } local n'est installé sur cet ordinateur
# 110b01cb
ui-pdm-ways-this-computer-is-not-using-the = Cet ordinateur n'utilise pas le serveur { -pdm } local.
# b1d1fa91
ui-pdm-ways-stop-server-has-no-other = pdm.stop_local n'a pas d'étape appelée { $other }
# db2bfc56
ui-pdm-ways-delete-server-has-no-other = pdm.delete_local n'a pas d'étape appelée { $other }
# 2520fd6e
ui-pdm-ways-type-org-to-confirm = Saisissez { $org } pour confirmer.
# cdd314ef
ui-pdm-ways-the-local-imbrex-server-is-deleted = Le serveur { -pdm } local a été supprimé. Des copies de sa base de données, prises avant chaque mise à jour, sont dans { $kept }.
# e194b22a
ui-pdm-ways-the-local-imbrex-server-is-deleted-2 = Le serveur { -pdm } local a été supprimé.
# 1bd60425
ui-pdm-ways-not-connected-to-imbrex = Non connecté à { -pdm }
# b68cb39c
ui-pdm-ways-disconnect-has-no-other = pdm.disconnect n'a pas d'étape appelée { $other }
# 798b0199
ui-pdm-ways-your-locked-files-stay-locked-sign = Vos fichiers verrouillés le sont toujours. Reconnectez-vous pour les déverrouiller.
# 13fc6c71
ui-pdm-ways-the-downloaded-files-were-not-deleted = Les fichiers téléchargés n'ont pas été supprimés. Ils se trouvent dans { $cache }.
# 6a98553c
ui-pdm-ways-refused-files-could-not-be-unlocked = { $refused ->
    [one] { $refused } fichier n'a pas pu être déverrouillé. Reconnectez-vous pour le déverrouiller.
   *[other] { $refused } fichiers n'ont pas pu être déverrouillés. Reconnectez-vous pour les déverrouiller.
}
# 736fb266
ui-pdm-ways-your-locked-files-stay-locked-trim = Vos fichiers verrouillés le sont toujours ({ $trim_end_matches }). Reconnectez-vous pour les déverrouiller.
# 50edc1d8
ui-pdm-ways-the-downloaded-files-were-not-deleted-2 = Les fichiers téléchargés n'ont pas été supprimés : { $trim_end_matches }.
# 759ee3bc
ui-pdm-ways-the-local-imbrex-server-was-not = Le serveur { -pdm } local n'a pas été arrêté : { $trim_end_matches }
# 11872d32
ui-pdm-ways-disconnected-from-imbrex-your-account-was = Dissocié de { -pdm }. Votre compte n'a pas été supprimé.
# 9a94781a
ui-pdm-ways-disconnected-from-imbrex = Dissocié de { -pdm }.
