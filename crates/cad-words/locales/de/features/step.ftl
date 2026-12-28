### features/step.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 8322e87d
features-step-stopped = angehalten
# b6fdf2b0
features-step-count-curves = { $count ->
    [one] { $count } Kurve
   *[other] { $count } Kurven
}
# 8dbac0a7
features-step-count-points = { $count ->
    [one] { $count } Punkt
   *[other] { $count } Punkte
}
# 93fc8228
features-step-file-name-could-not-be-read = { $file_name } konnte nicht als STEP gelesen werden
# 9403afa4
features-step-the-file-is-empty = die Datei ist leer
# 57bded50
features-step-file-name-has-no-solids-or = { $file_name } konnte nicht importiert werden. Die Datei enthält keine Volumenkörper oder Oberflächen.
# 3b1d97f2
features-step-file-name-contains-only = { $file_name } konnte nicht importiert werden. Die Datei enthält nur { $and }.
