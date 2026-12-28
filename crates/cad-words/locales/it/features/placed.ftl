### features/placed.ftl in Italian. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# 90b093bc
features-placed-that-face-is-not-flat-pick = Questa faccia non è piana. Seleziona una faccia piana o un piano.
# 61856ce8
features-placed-that-face-cannot-take-a-sketch = Impossibile posizionare uno schizzo su quella faccia: { $e }
# 0772866b
features-placed-the-face-it-is-on = La faccia su cui si trova
# ab3dac53
features-placed-the-face-it-is-on-is = La faccia di appoggio non esiste più
# b6a9d87a
features-placed-the-face-it-is-on-was = La faccia di appoggio è stata divisa in facce che non sono su un solo piano
# 5309ae55
features-placed-it = La geometria di riferimento
# 852261b0
features-placed-the-plane-this-sketch-is-on = Il piano di questo schizzo non è riuscito o non esiste più. Lo schizzo resta dov'era, ma non segue più il piano.
# f5b7deda
features-placed-the-face-this-sketch-is-on = La faccia su cui si trova questo schizzo non esiste più – lo schizzo resta dov'era e non seguirà il modello.
# e75f6113
features-placed-missing-geometry = geometria mancante
# 2f93222b
features-placed-the-plane-it-is-on-did = Il piano di appoggio non è riuscito o non esiste più
# ef0fc947
features-placed-the-body-it-is-on-is = Il corpo di appoggio viene dopo nell'albero
# 440868ac
features-placed-links-lost = { $how ->
    [turned] { $n ->
        [one] Visto dal piano attuale dello schizzo, un elemento del modello collegato non vi si proietta più come prima
       *[other] Visti dal piano attuale dello schizzo, { $n } elementi del modello collegati non vi si proiettano più come prima
    }
    [cross] { $n ->
        [one] Un elemento del modello collegato a questo schizzo non attraversa più il piano dello schizzo
       *[other] { $n } elementi del modello collegati a questo schizzo non attraversano più il piano dello schizzo
    }
    [gone] { $n ->
        [one] Un elemento del modello collegato a questo schizzo non esiste più
       *[other] { $n } elementi del modello collegati a questo schizzo non esistono più
    }
    [mixed] { $n } elementi del modello collegati a questo schizzo non esistono più, non ne attraversano più il piano o non vi si proiettano più come prima
   *[some] { $n } elementi del modello collegati a questo schizzo non esistono più o non ne attraversano più il piano
} – quei collegamenti sono ora interrotti e non si aggiorneranno.
