### features/step.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8322e87d
features-step-stopped = interrotto
# b6fdf2b0
features-step-count-curves = { $count ->
    [one] { $count } curva
   *[other] { $count } curve
}
# 8dbac0a7
features-step-count-points = { $count ->
    [one] { $count } punto
   *[other] { $count } punti
}
# 93fc8228
features-step-file-name-could-not-be-read = Impossibile leggere { $file_name } come STEP
# 9403afa4
features-step-the-file-is-empty = il file è vuoto
# 57bded50
features-step-file-name-has-no-solids-or = Impossibile importare { $file_name }. Il file non contiene solidi o superfici.
# 3b1d97f2
features-step-file-name-contains-only = Impossibile importare { $file_name }. Contiene solo { $and }.
