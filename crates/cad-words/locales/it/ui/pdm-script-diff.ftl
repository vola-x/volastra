### ui/pdm-script-diff.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f419a032
ui-pdm-script-diff-no-line-changed = Nessuna riga modificata
# 81f0dc8d
ui-pdm-script-diff-a-a2-added = { $a ->
    [one] { $a } riga aggiunta
   *[other] { $a } righe aggiunte
}
# aead8d70
ui-pdm-script-diff-r-lines-removed = { $r ->
    [one] { $r } riga rimossa
   *[other] { $r } righe rimosse
}
# f4d37483
ui-pdm-script-diff-a-a2-added-r-removed = { $a ->
    [one] { $a } riga aggiunta, rimosse: { $r }
   *[other] { $a } righe aggiunte, rimosse: { $r }
}
# 650ca330
ui-pdm-script-diff-at-the-start = All'inizio
# 312cbb5b
ui-pdm-script-diff-line-a = Riga { $a }
# 43af6631
ui-pdm-script-diff-lines-a-to-b = Righe da { $a } a { $b }
