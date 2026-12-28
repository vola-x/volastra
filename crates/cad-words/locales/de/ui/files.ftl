### ui/files.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 9c178317
ui-files-part-assembly-drawing-and-algo = {"."}{ $part }, .{ $assembly }, .{ $drawing } und .{ $algo }
# 172378bb
ui-files-path-was-saved-by-an-earlier = { $path } wurde von einer früheren Version von { -app } gespeichert und kann nicht geöffnet werden. Diese Version öffnet { $extensions_said }-Dateien.
# d19d149a
ui-files-open-path-first = { $path } kann hier nicht verwendet werden. Öffnen und speichern Sie die Datei zuerst und verwenden Sie dann die gespeicherte Datei.
# fa3f3da1
ui-files-this-engine-saves-extensions-said-files = Dateien werden als { $extensions_said } gespeichert. Nennen Sie die Datei { $kind }.
# dcebdb40
ui-files-one-is-already-there = { $one } existiert bereits
# 01066413
ui-files-first-and-count-more-are-already = { $count ->
    [one] { $first } und { $count } weitere Datei existieren bereits
    *[other] { $first } und { $count } weitere Dateien existieren bereits
}
# 7ee873bc
ui-files-the-file-is-already-there = Eine Datei mit diesem Namen existiert bereits
# e8185df5
ui-files-path-changed-on-disk-since-you = { $path } wurde von einem anderen Programm geändert, nachdem Sie die Datei { $opened ->
    [saved] gespeichert
    *[opened] geöffnet
} hatten
# 7bd01619
ui-files-in-place-replace-writes-over-them = In { $place }. „Ersetzen“ überschreibt { $n ->
    [one] sie
    *[other] alle
}. Mit „Speichern unter…“ wählen Sie einen anderen Ort.
# dcc563d4
ui-files-another-program-or-another-volastra-wrote = Ein anderes Programm oder ein anderes Fenster von { -app } hat diese Datei geändert. „Ersetzen“ überschreibt diese Änderungen, und „Speichern unter…“ behält beide.
# ecc206d9
ui-files-nothing-can-be-saved-while-the = Solange der Kern nicht läuft, kann nichts gespeichert werden
# 344ad75d
ui-files-failed-to-process-features = { $total ->
    [one] 1 von 1 Feature konnte nicht verarbeitet werden
   *[other] { $failed } von { $total } Features konnten nicht verarbeitet werden
}
# 631019f3
ui-files-feature-geometry-was-imported-but = Die Geometrie der Features wurde importiert, kann aber nicht bearbeitet werden.
# 9bfd4b5c
ui-files-some-feature-geometry-was-imported = Ein Teil der Feature-Geometrie wurde importiert, kann aber nicht bearbeitet werden. Der Rest wurde nicht importiert.
# 439326b2
ui-files-geometry-was-not-imported = { $n ->
    [one] Die Geometrie des Features wurde nicht importiert.
   *[other] Die Geometrie der Features wurde nicht importiert.
}
# 5b6245fd
ui-files-some-bodies-may-be-wrong = Einige Körper in { $file } sind möglicherweise falsch
# a29e2981
ui-files-check-the-bodies-listed = Einige Formen stimmen nicht mit der Originaldatei überein. Prüfen Sie die unter „Details“ aufgeführten Körper.
# ffdd7319
ui-files-body-does-not-match = { $body }: Die Form stimmt nicht mit der Originaldatei überein
# eaa1aabf
ui-files-row-step-why = { $row } („{ $step }“ in der Originaldatei): { $why }
# 06604be5
ui-files-step-not-imported-because = { $step }: nicht importiert, Grund: { $why }
# d4913b0a
ui-files-failed-to-import-relations = { $n ->
    [one] 1 Skizzenbeziehung oder Bemaßung konnte nicht importiert werden
   *[other] { $n } Skizzenbeziehungen oder Bemaßungen konnten nicht importiert werden
}
# bf50030a
ui-files-sketch-geometry-is-correct-but = Die Skizzengeometrie ist richtig, aber Teile davon sind möglicherweise frei beweglich.
# 50635c51
ui-files-failed-to-import-linked-copies = { $n ->
    [one] 1 verknüpfte Kopie konnte nicht importiert werden
   *[other] { $n } verknüpfte Kopien konnten nicht importiert werden
}
# 7e776766
ui-files-some-linked-copies-are-not = Einige Arten von verknüpften Kopien werden nicht unterstützt.
# ef205183
ui-files-name-why = { $name }: { $why }
# c4089613
ui-files-failed-to-import-parts = { $n ->
    [one] 1 Teil konnte nicht importiert werden
   *[other] { $n } Teile konnten nicht importiert werden
}
# 32f03a43
ui-files-the-other-parts-are-in-place = Die anderen Teile befinden sich an ihren ursprünglichen Positionen.
# 27b3c634
ui-files-failed-to-import-joints = { $total ->
    [one] 1 von 1 Gelenk konnte nicht importiert werden
   *[other] { $failed } von { $total } Gelenken konnten nicht importiert werden
}
# d5791416
ui-files-parts-are-in-place-but-some = Die Teile befinden sich an ihren ursprünglichen Positionen, aber einige sind freier beweglich.
# 85088314
ui-files-constraints-were-not-imported = Die Verknüpfungen in { $file } wurden nicht importiert
# c8146992
ui-files-parts-are-in-place-but-free = Die Teile befinden sich an ihren ursprünglichen Positionen, sind aber frei beweglich.
# bc6813a0
ui-files-parts-are-geometry-only = { $n ->
    [one] Von 1 Teil wurde nur die Geometrie importiert
   *[other] Von { $n } Teilen wurde nur die Geometrie importiert
}
# 77156867
ui-files-they-have-no-features = { $n ->
    [one] Dieses Teil hat keine Features, die bearbeitet werden können.
   *[other] Diese Teile haben keine Features, die bearbeitet werden können.
}
# 55c83892
ui-files-not-all-of-file-could-be = Ein Teil von { $file } konnte nicht gelesen werden
# 96c9a8be
ui-files-something-in-it-did-not-come = Ein Teil der Datei konnte nicht geladen werden. Prüfen Sie das Modell, bevor Sie die Datei überschreiben.
# 1e7c97b5
ui-files-locate-needs-a-path-here = „Suchen“ braucht einen Pfad: {"{"}"path": "…"{"}"}
# 1509f561
ui-files-save = Speichern
# ed077f3d
ui-files-open = Öffnen
# b229562e
ui-files-the-panel-panel-did-not-open = macOS konnte das Fenster „{ $panel }“ nicht öffnen. Versuchen Sie es erneut.
# 7de44524
ui-files-recent-shows-all-computer-or-pdm = „Zuletzt verwendet“ muss all, computer oder pdm sein, nicht { $which }
# aaa405b4
ui-files-there-are-no-recent-files = Keine zuletzt verwendeten Dateien
# 6d99e051
ui-files-open-a-part-or-a-drawing = Zum Speichern ein Teil oder eine Zeichnung öffnen
# 9ba2c501
ui-files-what-was-not-saved-e = { $what } wurde nicht gespeichert: { $e }
# 2459f433
ui-files-a-toast = Eine Meldung
# cb3c9914
ui-files-nothing-to-save = Es gibt nichts zu speichern
# 476eb883
ui-files-name-edited = { $name } — Bearbeitet
# 1d9d3f1b
ui-files-open-needs-a-path-here = „Öffnen“ braucht einen Pfad: {"{"}"path": "…"{"}"}
# 60549738
ui-files-path-could-not-be-opened-it = { $path } konnte nicht geöffnet werden. Die Datei liegt nicht unter { $to_string } und wurde möglicherweise verschoben oder gelöscht.
# e3ebaa16
ui-files-not-found = Nicht gefunden
# e18118e6
ui-files-opening-path = { $path } wird geöffnet…
# b5ad741a
ui-files-reading-path = { $path } wird gelesen
# e3e367c7
ui-files-not-sent-to-an-engine-yet = es wurde noch nicht an einen Kern gesendet
# f2059cd3
ui-files-read-in-the-first-engine-which = es wird vom Hauptkern gelesen, der weiterlaufen muss
# d0e63058
ui-files-its-engine-holds-other-documents = sein Kern hat andere Dokumente geöffnet
# f8081323
ui-files-its-engine-has-stopped-already = sein Kern wurde bereits beendet
# 0c4b94de
ui-files-name-could-not-be-opened = { $name } konnte nicht geöffnet werden
# 9de9cbb3
ui-files-name-could-not-be-opened-message = { $name } konnte nicht geöffnet werden: { $message }
# b8c62486
ui-files-importing-path = { $path } wird importiert…
# 321f179c
ui-files-imported = Importiert
# 4b3ec98b
ui-files-importing-path-2 = Import von { $path }
# d643ff17
ui-files-path-could-not-be-read-as = { $path } konnte nicht als STEP gelesen werden
# 5b523ced
ui-files-recovered-label = { $label } wiederhergestellt
# 2b880e38
ui-files-opened-label = { $label } geöffnet
# a092bcc3
ui-files-opened-path = { $path } geöffnet
# cb82c880
ui-files-close-label = { $label } schließen
# 660d24e0
ui-files-the-copy-was-not-saved-why = Die Kopie wurde nicht gespeichert: { $why }
# 53c60675
ui-files-saved-a-copy-as-path-this = Eine Kopie wurde als { $path } gespeichert. In dieser Registerkarte ist weiterhin das ursprüngliche Objekt geöffnet.
# 91402e35
ui-files-path-could-not-be-opened = { $path } konnte nicht geöffnet werden
# 67567c9a
ui-files-path-could-not-be-opened-message = { $path } konnte nicht geöffnet werden: { $message }
# da160f8f
ui-files-what-was-not-saved = { $what } wurde nicht gespeichert
# 5e2935cb
ui-files-what-was-not-saved-message = { $what } wurde nicht gespeichert: { $message }
# 35c5fe43
ui-files-not-saved-yet = Noch nicht gespeichert
# 367b04eb
ui-files-only-imbrex-writes-in-that-folder = In diesen Ordner kann nicht gespeichert werden. Verwenden Sie „Committen“, um Ihre Änderungen in { -pdm } zu behalten.
# 521f6daf
ui-files-path-is-open-in-another-tab = { $path } ist in einer anderen Registerkarte geöffnet. Verwenden Sie einen anderen Namen oder schließen Sie zuerst diese Registerkarte.
# 10e560e1
ui-files-target-was-not-saved = { $target } wurde nicht gespeichert
# 09b99fdc
ui-files-debug-touch-file-needs-a-path = debug.touch_file braucht einen Pfad
# 9fedd082
ui-files-path-is-not-a-scratch-file = { $path } ist keine Arbeitsdatei
# 7f46cd09
ui-files-target-changed-on-disk = { $target } wurde auf dem Datenträger geändert
# b15af524
ui-files-save-as-needs-a-path-here = „Speichern unter“ braucht einen Pfad: {"{"}"path": "…"{"}"}
# 79591182
ui-files-that-part-is-not-open = Dieses Teil ist nicht geöffnet
# 59b332d9
ui-files-saving-a-copy-as-to = Kopie wird als { $to } gespeichert…
# f1f1f303
ui-files-saving-shown = { $shown } wird gespeichert…
# ad38473e
ui-files-saved-target = { $target } gespeichert
# 2f053f57
ui-files-saved-p = { $p } gespeichert
# e46134ad
ui-files-no-close = es gibt kein „Schließen“
# 87a41db9
ui-files-not-sent-to-imbrex-its-part = Nicht an { -pdm } gesendet, weil das zugehörige Teil nicht gespeichert wurde
# 6453303f
ui-files-saved-a-copy-as-path = Kopie als { $path } gespeichert
# 759bf276
ui-files-name-is-not-a-part-or = { $name } ist weder Teil noch Baugruppe
# cc4fc790
ui-files-a-copy-is-of-a-part = „Kopie speichern“ braucht ein Teil oder eine Baugruppe und einen Pfad
