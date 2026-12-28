### features/step.ftl in French. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8322e87d
features-step-stopped = arrêté
# b6fdf2b0
features-step-count-curves = { $count ->
    [one] { $count } courbe
   *[other] { $count } courbes
}
# 8dbac0a7
features-step-count-points = { $count ->
    [one] { $count } point
   *[other] { $count } points
}
# 93fc8228
features-step-file-name-could-not-be-read = Impossible de lire { $file_name } comme fichier STEP
# 9403afa4
features-step-the-file-is-empty = le fichier est vide
# 57bded50
features-step-file-name-has-no-solids-or = { $file_name } n'a pas pu être importé. Le fichier ne contient ni solides ni surfaces.
# 3b1d97f2
features-step-file-name-contains-only = Impossible d'importer { $file_name }. Le fichier ne contient que { $and }.
