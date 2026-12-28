### ui/recovery.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# d092b51f
ui-recovery-what-was-not-saved-the-engine = { $what } wurde nicht gespeichert, weil der Kern beim Speichern beendet wurde
# 84ac2472
ui-recovery-task-stopped-the-engine = { $task }: Der Kern wurde dabei beendet
# 8e5b036e
ui-recovery-stop-restarts-the-engine = „Stoppen“ startet den Kern neu
# a1a36018
ui-recovery-the-part-opens-again-as-it = Das Teil wird in seinem jetzigen Zustand wieder geöffnet.
# 7197a2e5
ui-recovery-changes-to-label-since-its-autosave = Änderungen an { $label } seit der automatischen Speicherung { $at } sind verloren.
# 2da7606d
ui-recovery-changes-to-label-since-it-was = Änderungen an { $label } seit dem Speichern { $at } sind verloren.
# 29089563
ui-recovery-changes-to-label-since-it-was-2 = Änderungen an { $label } seit dem letzten Speichern sind verloren.
# 9b5b4dba
ui-recovery-changes-to-label-since-it-was-3 = Änderungen an { $label } seit dem Import sind verloren.
# 387f0600
ui-recovery-label-has-never-been-saved-or = { $label } wurde nie gespeichert, auch nicht automatisch, und ist deshalb vollständig verloren.
# 92016883
ui-recovery-changes-since-the-last-save-or = In { $names } sind die Änderungen seit der letzten manuellen oder automatischen Speicherung verloren.
# 4012b0d7
ui-recovery-at-w = um { $w }
# 35482cdd
ui-recovery-on-w = am { $w }
# 7ddb44d8
ui-recovery-just-now = gerade eben
# 06c5cd85
ui-recovery-s-min-ago = vor { $s } Min.
# 23444275
ui-recovery-s-h-ago = vor { $s } Std.
# 9d8d71c9
ui-recovery-value-days-ago = vor { $value } Tagen
# f59ab8d1
ui-recovery-untitled = Unbenannt
# f8a3bed9
ui-recovery-autosave-has-no-folder = Es gibt keinen Ordner für automatische Speicherungen
# 711354ab
ui-recovery-it-was-writing-to-d = {" "}Gespeichert wurde in { $d }.
# bb92e751
ui-recovery-autosave-failed = Automatisches Speichern fehlgeschlagen
# 94cebce1
ui-recovery-message-place-volastra-tries-again-in = { $message }{ $place } { -app } versucht es in { $as_secs } Minuten erneut. Speichern Sie, um Ihre Änderungen zu behalten.
# c88a1c05
ui-recovery-the-folder-for-autosaves-could-not = Der Ordner für automatische Speicherungen konnte nicht erstellt werden
# 8a2160e4
ui-recovery-engine-name-stopped-and-could-not = { $engine_name } wurde beendet und konnte nicht neu gestartet werden
# 211d85a7
ui-recovery-engine-stopped-and-was-started-again = { $engine } wurde beendet und neu gestartet
# 2c8d9124
ui-recovery-engine-was-started-again = { $engine } wurde neu gestartet
# 723b2cb1
ui-recovery-kernel-process-is-gone-why = der Kern wurde beendet: { $why }
# f2aeb179
ui-recovery-it-stopped-restarts-times-in-as = Der Kern wurde { $restarts }-mal in { $as_secs } Minuten beendet und deshalb nicht neu gestartet.
# 64c699bf
ui-recovery-restart-starts-it-and-opens-your = „Neu starten“ startet den Kern und öffnet Ihre Teile so, wie sie zuletzt manuell oder automatisch gespeichert wurden.
# 08130ad3
ui-recovery-engine-keeps-stopping = { $engine } wurde wiederholt beendet
# 6b983a81
ui-recovery-restart = Neu starten
# 31bd4c81
ui-recovery-the-engine-is-starting = Der Kern wird gestartet
# 61ed9fcc
ui-recovery-the-engine-is-running = Der Kern läuft
# 69bb4508
ui-recovery-engine-name-was-started-again = { $engine_name } wurde neu gestartet
# d38c5715
ui-recovery-the-copy = Die Kopie
# 1489ce22
ui-recovery-opening-path = Öffnen von { $path }
# 9e3856ee
ui-recovery-not-running = Läuft nicht
# daf07753
ui-recovery-the-engine = Der Kern
# c968e300
ui-recovery-opening-label-again = Erneutes Öffnen von { $label }
# 56408d11
ui-recovery-join-opened-again-from-the-last = { $join } wurde aus der letzten automatischen Speicherung wieder geöffnet
# c57878f7
ui-recovery-join-opened-again-from-its-file = { $join } wurde aus der Datei wieder geöffnet. Änderungen seit dem letzten Speichern sind verloren.
# 45d8f9e7
ui-recovery-join-had-never-been-saved-or = { $join } wurde nie gespeichert, auch nicht automatisch, und ist jetzt leer
# ceb9b1b2
ui-recovery-the-autosaves-were-thrown-away = Die automatischen Speicherungen wurden gelöscht
# 5ec7ca48
ui-recovery-nothing-to-recover = Es gibt nichts wiederherzustellen
# 2de6700b
ui-recovery-recovering-label = Wiederherstellen von { $label }
# 67f17cdd
ui-recovery-label-could-not-be-recovered = { $label } konnte nicht wiederhergestellt werden
# 2a50cfbf
ui-recovery-message-its-autosave-is-kept-in = { $message } Die automatische Speicherung liegt in { $dir }. Sie können sie beim nächsten Öffnen von { -app } wiederherstellen.
# 4b1597cc
ui-recovery-recovered-from-the-last-autosave-save = Aus der letzten automatischen Speicherung wiederhergestellt. Speichern Sie, um den Stand zu behalten.
# 80be7fb8
ui-recovery-the-autosaves-not-recovered-are-kept = Die automatischen Speicherungen, die Sie nicht wiederhergestellt haben, liegen in { $join }. Sie können sie beim nächsten Öffnen von { -app } wiederherstellen.
# 5cb4a701
ui-recovery-dir-is-not-a-scratch-folder = { $dir } ist kein Arbeitsordner
# 0da8ec96
ui-recovery-debug-recovery-root-needs = debug.recovery_root braucht {"{"}"dir"{"}"}
# 06e6d93a
ui-recovery-no-recovery-folder-debug-recovery-root = Es gibt keinen Wiederherstellungsordner. Verwenden Sie zuerst debug.recovery_root.
# c23fde3c
ui-recovery-debug-engine-takes-or = debug.engine nimmt {"{"}"fail": kind{"}"} oder {"{"}"start": "held"|"release"{"}"} an
# 9523d9fb
ui-recovery-yesterday = gestern
