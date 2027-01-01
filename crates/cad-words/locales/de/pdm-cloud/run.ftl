### pdm-cloud/run.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c85133e7
pdm-cloud-run-setup-stopped = Die Einrichtung wurde auf dem Server unterbrochen: { $part ->
    [download] { -pdm } wurde gerade heruntergeladen
    [database] Die Datenbank wurde gerade gestartet
    [program] { -pdm } wurde gerade gestartet
    [name] Auf die Domain wurde gerade gewartet
   *[other] Der Server wurde gerade gestartet
 }
# be72f218
pdm-cloud-run-the-temporary-key-could-not-be-deleted = Der temporäre Schlüssel, mit dem der Spaces-Bucket erstellt wurde, konnte nicht aus Ihrem DigitalOcean-Konto gelöscht werden. Wählen Sie „Erneut versuchen“, um ihn zu löschen.
# 452b9e4c
pdm-cloud-run-the-database-took-too-long = Der Start der Datenbank hat zu lange gedauert
# 61259cca
pdm-cloud-run-no-address-was-reserved = DigitalOcean hat keine Adresse für den Server reserviert
# c3183ca6
pdm-cloud-run-the-server-took-too-long = Der Start des Servers hat zu lange gedauert
# 7a17343b
pdm-cloud-run-the-server-did-not-respond = Der Server hat nach der Einrichtung nicht geantwortet. Das Einrichtungsprotokoll auf dem Server ist { $log }.
# 1354ee55
pdm-cloud-run-a-certificate-could-not-be-created = Es konnte kein Zertifikat erstellt werden. Prüfen Sie, ob der DNS-Eintrag auf den Server verweist.
