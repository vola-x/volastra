### pdm-cloud/run.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# c85133e7
pdm-cloud-run-setup-stopped = La configurazione si è interrotta sul server durante { $part ->
    [download] il download di { -pdm }
    [database] l'avvio del database
    [program] l'avvio di { -pdm }
    [name] l'attesa del dominio
   *[other] l'avvio
 }
# be72f218
pdm-cloud-run-the-temporary-key-could-not-be-deleted = Impossibile eliminare dal tuo account DigitalOcean la chiave temporanea che ha creato il bucket Spaces. Scegli "Riprova" per eliminarla.
# 452b9e4c
pdm-cloud-run-the-database-took-too-long = L'avvio del database ha richiesto troppo tempo
# 61259cca
pdm-cloud-run-no-address-was-reserved = DigitalOcean non ha riservato un indirizzo per il server
# c3183ca6
pdm-cloud-run-the-server-took-too-long = L'avvio del server ha richiesto troppo tempo
# 7a17343b
pdm-cloud-run-the-server-did-not-respond = Il server non ha risposto dopo la configurazione. Il registro della configurazione sul server è { $log }.
# 1354ee55
pdm-cloud-run-a-certificate-could-not-be-created = Impossibile creare un certificato. Verifica che il record DNS punti al server.
