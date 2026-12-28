### engine/import.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# e1002daf
engine-import-choose-a-file-first = Zuerst eine Datei wählen
# 09b34965
engine-import-path-is-not-there-any-more = { $path } existiert nicht mehr
# ee95bf39
engine-import-path-is-over-2-gb = { $path } ist größer als 2 GB, mehr kann nicht importiert werden. Exportieren Sie die Datei erneut mit weniger Körpern oder als mehrere Dateien.
# f2484d06
engine-import-a-reference-is-gone = eine Referenz existiert nicht mehr
# e0b1cbf6
engine-import-references-are-gone = Referenzen existieren nicht mehr
# 4d032c57
engine-import-a-body-it-deletes-is-gone = ein zu löschender Körper existiert nicht mehr
# 878f3950
engine-import-listed-are-gone = { $count ->
    [one] { $listed } existiert nicht mehr. Kein früheres Feature erzeugt diese Geometrie.
    *[other] { $listed } existieren nicht mehr. Kein früheres Feature erzeugt sie.
}
# 34a15bcd
engine-import-its-body-was-deleted = sein Körper wurde gelöscht
# 9ad4d7da
engine-import-it-builds-on-b-which-by = Dieses Feature verwendet { $body }, der weiter oben im Baum von { $feature } gelöscht wird.
# 1518685f
engine-import-its-body-is-gone = der Körper existiert nicht mehr
# ff35d030
engine-import-its-edges-were-on-key-gone = Die verwendeten Kanten lagen auf { $key }, das in der aktualisierten Datei nicht mehr enthalten ist. Bearbeiten Sie das Feature und wählen Sie sie neu aus.
# 24c77e89
engine-import-it-was-built-on-key-gone = Dieses Feature verwendet { $key }, das in der aktualisierten Datei nicht mehr enthalten ist. Bearbeiten Sie das Feature und wählen Sie etwas anderes aus.
# a436f4db
engine-import-its-body-was-unticked = sein Körper wurde abgewählt
# c9de1980
engine-import-its-edges-were-on-key-unticked = Die verwendeten Kanten lagen auf { $key }, das in { $maker } jetzt abgewählt ist.
# d05cdce6
engine-import-it-was-built-on-key-unticked = Dieses Feature verwendet { $key }, das in { $maker } jetzt abgewählt ist.
# 18b15615
engine-import-its-what-on-body-was-not = Auf { $body } verwendete Geometrie ({ $what }) wurde in der aktualisierten Datei nicht gefunden ({ $reason }). Bearbeiten Sie das Feature und wählen Sie sie neu aus.
# a338366b
engine-import-its-what-on-body-was-not-sketch = Auf { $body } verwendete Geometrie ({ $what }) wurde in der aktualisierten Datei nicht gefunden ({ $reason }). Bearbeiten Sie die Skizze und wählen Sie sie neu aus.
# ed1f7c5d
engine-import-faces-on = { $n ->
    [one] { $n } Fläche
   *[other] { $n } Flächen
} an { $bodies }
# c67559a8
engine-import-edges-on = { $n ->
    [one] { $n } Kante
   *[other] { $n } Kanten
} an { $bodies }
# 12bd07aa
engine-import-vertices-on = { $n ->
    [one] { $n } Eckpunkt
   *[other] { $n } Eckpunkte
} an { $bodies }
# eb46875d
engine-import-count-of-its-references-were-not = { $count } Referenzen wurden in der aktualisierten Datei nicht gefunden ({ $listed }). Bearbeiten Sie das Feature und wählen Sie sie neu aus.
# 1bdf4fd6
engine-import-count-of-its-references-were-not-sketch = { $count } Referenzen wurden in der aktualisierten Datei nicht gefunden ({ $listed }). Bearbeiten Sie die Skizze und wählen Sie sie neu aus.
# 2008e76d
engine-import-pick-the-file-to-import = Zu importierende Datei wählen
# 71d1f65a
engine-import-that-is-not-an-import = Das ist kein Import
# 67bdf46e
engine-import-label-cannot-become-another-feature-make = { $label } kann nicht in ein anderes Feature umgewandelt werden. Erstellen Sie stattdessen ein neues.
# e174bc7c
engine-import-path-is-not-in-dir-any = { $path } ist nicht mehr in { $dir }
# 29a01d3d
engine-import-key-is-not-in-the-file = { $key } ist nicht mehr in der Datei
# 8b83e705
engine-import-the-kind-could-not-be-measured = { $kind ->
    [edge] die Kante
    [vertex] der Eckpunkt
   *[face] die Fläche
} konnte nicht gemessen werden
# 418c11e8
engine-import-key-could-not-be-read = { $key } konnte nicht gelesen werden
