### ui/pdm-script-diff.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f419a032
ui-pdm-script-diff-no-line-changed = Aucune ligne modifiée
# 81f0dc8d
ui-pdm-script-diff-a-a2-added = { $a ->
    [one] { $a } ligne ajoutée
   *[other] { $a } lignes ajoutées
}
# aead8d70
ui-pdm-script-diff-r-lines-removed = { $r ->
    [one] { $r } ligne supprimée
   *[other] { $r } lignes supprimées
}
# f4d37483
ui-pdm-script-diff-a-a2-added-r-removed = { $a ->
    [one] { $a } ligne ajoutée, suppressions : { $r }
   *[other] { $a } lignes ajoutées, suppressions : { $r }
}
# 650ca330
ui-pdm-script-diff-at-the-start = Au début
# 312cbb5b
ui-pdm-script-diff-line-a = Ligne { $a }
# 43af6631
ui-pdm-script-diff-lines-a-to-b = Lignes { $a } à { $b }
