### engine/part-templates.ftl in German. Over each message, the mark of the English it was made from
### (scripts/words-translate.py).

# cacfb88f
engine-part-templates-this-part-has-no-such-template = Diese Vorlage ist nicht mehr in diesem Teil
# 84120071
engine-part-templates-name-the-template = Vorlage benennen
# 1db9cc9e
engine-part-templates-this-part-has-a-template-called = Dieses Teil hat bereits eine Vorlage namens { $name }. Verwenden Sie einen anderen Namen.
# 64c58ffa
engine-part-templates-name-is-used-n-times = 
    { $uses ->
        [one] { $name } wird in diesem Teil einmal verwendet. Löschen Sie zuerst diese Kopie.
       *[other] { $name } wird in diesem Teil { $uses }-mal verwendet. Löschen Sie zuerst diese Kopien.
    }
# 03641fad
engine-part-templates-a-copy-in-sketch-cannot-follow = Eine Kopie in { $sketch } kann der Änderung nicht folgen. { UPPER_FIRST($why) }
