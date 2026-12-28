### ui/pdm-script-diff.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f419a032
ui-pdm-script-diff-no-line-changed = Keine Zeilen geändert
# 81f0dc8d
ui-pdm-script-diff-a-a2-added = { $a ->
    [one] { $a } Zeile hinzugefügt
   *[other] { $a } Zeilen hinzugefügt
}
# aead8d70
ui-pdm-script-diff-r-lines-removed = { $r ->
    [one] { $r } Zeile entfernt
   *[other] { $r } Zeilen entfernt
}
# f4d37483
ui-pdm-script-diff-a-a2-added-r-removed = { $a ->
    [one] { $a } Zeile hinzugefügt, { $r } entfernt
   *[other] { $a } Zeilen hinzugefügt, { $r } entfernt
}
# 650ca330
ui-pdm-script-diff-at-the-start = Am Anfang
# 312cbb5b
ui-pdm-script-diff-line-a = Zeile { $a }
# 43af6631
ui-pdm-script-diff-lines-a-to-b = Zeilen { $a } bis { $b }
