### ui/sub-assembly.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# f88c3ff8
ui-sub-assembly-make-sub-assembly = Crea sottoassieme
# 45da7ec0
ui-sub-assembly-dissolve-sub-assembly = Sciogli sottoassieme
# a150ce22
ui-sub-assembly-components = Componenti
# 0c363f1a
ui-sub-assembly-sub-assembly = Sottoassieme
# db5606c9
ui-sub-assembly-mates = Accoppiamenti
# 50009ce1
ui-sub-assembly-file = File
# ce568fef
ui-sub-assembly-select-components = Seleziona i componenti
# 7f736ef9
ui-sub-assembly-select-a-sub-assembly = Seleziona un sottoassieme
# adb85cf2
ui-sub-assembly-none-yet = Ancora nessuno
# 568deea3
ui-sub-assembly-with-its-pattern = { $component }, { $pattern }
# dcd1d522
ui-sub-assembly-name = Nome
# 5f5f6ecd
ui-sub-assembly-fixed-inside = Fisso all'interno
# 177d042f
ui-sub-assembly-fixed-inside-tip = Questo componente resta fisso. Gli altri possono muoversi rispetto a esso quando apri il sottoassieme o lo rendi flessibile.
# 1870a137
ui-sub-assembly-move-inside = { $n ->
    [one] 1 va all'interno
   *[other] { $n } vanno all'interno
}
# 8c6fcfa0
ui-sub-assembly-stay = { $n ->
    [one] 1 accoppiamento resta e ora si applica a { $name }
    *[other] { $n } accoppiamenti restano e ora si applicano a { $name }
}
# dc937b59
ui-sub-assembly-no-mates = Nessuno
# 80469a6b
ui-sub-assembly-between = { $a } ↔ { $b }
# a57bc3d4
ui-sub-assembly-attach-again = Collega di nuovo questo elemento
# 6a0e5325
ui-sub-assembly-can-move = { $n ->
    [one] { $names } non si muoverà più da solo. Per consentirlo, fai clic destro sul nuovo sottoassieme e scegli Rendi flessibile.
   *[other] { $names } non si muoveranno più da soli. Per consentirlo, fai clic destro sul nuovo sottoassieme e scegli Rendi flessibile.
}
# 52dae46e
ui-sub-assembly-many-can-move = { $n } componenti non si muoveranno più da soli. Per consentirlo, fai clic destro sul nuovo sottoassieme e scegli Rendi flessibile.
# 91618230
ui-sub-assembly-still-reading = Calcolo di ciò che verrà spostato. Attendi un momento.
# c68b9daf
ui-sub-assembly-give-it-a-name = Assegna un nome al sottoassieme
# e241dcda
ui-sub-assembly-select-at-least-two = Seleziona almeno due componenti
# 9eebcee7
ui-sub-assembly-click-to-add-or-remove = Fai clic su un componente per aggiungerlo o rimuoverlo
# 7fe5e926
ui-sub-assembly-click-to-choose-another = Fai clic su un altro sottoassieme per scomporre quello
# d71c06a6
ui-sub-assembly-open-an-assembly-first = Apri prima un assieme
# 05c9aa7f
ui-sub-assembly-not-open = Crea sottoassieme non è aperto
# 1bb24e1a
ui-sub-assembly-not-a-component = Fai clic su un componente di questo assieme
# 7f736ef9
ui-sub-assembly-not-a-sub-assembly = Seleziona un sottoassieme
# 8cd66233
ui-sub-assembly-save-it-first = Salva prima { $name }. La sua scheda contiene modifiche non salvate.
# 95ea6cd4
ui-sub-assembly-making = Creazione del sottoassieme
# 8d4836d6
ui-sub-assembly-dissolving = Scioglimento del sottoassieme
# e0592460
ui-sub-assembly-made = { $name } creato da { $n } componenti
# d1533548
ui-sub-assembly-it-is-saved-in-the-assembly = Salvato nel file di questo assieme finché non usi Salva in un file proprio…
# 6ba70318
ui-sub-assembly-dissolved = Sciolto { $name }. { $n ->
    [one] 1 componente è tornato nell'assieme.
   *[other] { $n } componenti sono tornati nell'assieme.
}
# b18c5714
ui-sub-assembly-come-back = { $n ->
    [one] 1 torna
   *[other] { $n } tornano
}
# b85d5ce0
ui-sub-assembly-renamed = { $was } come { $is }
# 929b3cd6
ui-sub-assembly-hold-again = { $n ->
    [one] 1 accoppiamento torna ai componenti
    *[other] { $n } accoppiamenti tornano ai componenti
}
# e1afdd58
ui-sub-assembly-go-with-it = { $n ->
    [one] { $names } verrà eliminato, perché usa un piano, un asse o l'origine del sottoassieme.
    *[other] { $names } verranno eliminati, perché usano piani, assi o l'origine del sottoassieme.
}
# 8eeb67a7
ui-sub-assembly-to-attach-again = { $n ->
    [one] { $names }: da ricollegare.
   *[other] { $names }: da ricollegare.
}
# 12ed9705
ui-sub-assembly-file-stays = { $file } resta sul disco.
# a05ef794
ui-sub-assembly-file-stays-in-use = { $file } non viene eliminato dal disco. { $n ->
    [one] { $names } lo usa ancora.
    *[other] { $names } lo usano ancora.
}
