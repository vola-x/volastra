#!/usr/bin/env python3
"""What the translations need, out to be translated and back in.

The app's text is written in English (crates/cad-words/locales/en-GB); its
translations are the same files under locales/de, fr and it. A message a
translation has not is shown in English, so nothing waits for one. Each
translated message has the mark of the English it was made from in a comment
over it (`# 3fa9c1d2`), so one whose English changed since is found again.

    python3 -I scripts/words-translate.py                # how much each has
    python3 -I scripts/words-translate.py todo de out/   # what is new or changed, in chunks
    python3 -I scripts/words-translate.py check de out/  # whether what came back is whole
    python3 -I scripts/words-translate.py take de out/   # the checked chunks into locales/de

`todo` writes out/en/<chunk>.txt: `@ file`, `# where it shows` and `N = text`
in Fluent. A translator writes out/de/<chunk>.txt, `N = text` for the same
numbers. How to translate, and the words to use: crates/cad-words/translations/.
Standard library only.
"""
import hashlib
import json
import os
import re
import sys

LOCALES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                       "crates", "cad-words", "locales")
LANGUAGES = {"de": "German", "fr": "French", "it": "Italian"}
CHUNK = 9000  # characters of text in a chunk

# Not translated: developers' commands, the mock kernel's words, a command's
# refusal of an argument ("pdm.ui: no { $other }"), and what has no words
OUTSIDE = re.compile(r"^(commands-internal\.ftl$|kernel/mock)")
DEVELOPERS = re.compile(r"^(?:debug|[a-z_]+)\.[a-z_]+(?: [a-z_]+)?: ")
HEAD = re.compile(r"^([A-Za-z][\w-]*) *= ?(.*)$")
NUMBERED = re.compile(r"^(\d+) = ?(.*)$")
MARK = re.compile(r"^[0-9a-f]{8}$")


def read(path):
    """A file's messages: (id, the comment over it, the Fluent after `id =`)."""
    out, note, cur = [], [], None
    with open(path, encoding="utf-8") as f:
        for line in f.read().split("\n"):
            head = HEAD.match(line)
            if line.startswith("##"):
                cur, note = None, []
            elif line.startswith("#"):
                if cur is not None:
                    cur, note = None, []
                note.append(line.lstrip("# ").rstrip())
            elif head:
                cur = [head[1], " ".join(note), [head[2]]]
                out.append(cur)
                note = []
            elif cur is not None and (line[:1] in (" ", "}", "")):
                cur[2].append(line)
            elif line.strip():
                sys.exit(f"{path}: not read: {line!r}")
    return [(i, c, "\n".join(b).rstrip()) for i, c, b in out]


def files():
    root = os.path.join(LOCALES, "en-GB")
    found = (os.path.relpath(os.path.join(d, n), root) for d, _, ns in os.walk(root) for n in ns)
    return sorted(f.replace(os.sep, "/") for f in found if f.endswith(".ftl"))


def english():
    """Every message to translate: (file, id, comment, text)."""
    for f in files():
        if OUTSIDE.match(f):
            continue
        for i, c, b in read(os.path.join(LOCALES, "en-GB", f)):
            if not DEVELOPERS.match(b) and has_words(b):
                yield f, i, c, b


def has_words(text):
    """Whether it says anything of its own: not its variables, a choice's keys or a term."""
    text = re.sub(r"\{\s*[^{}]*?->", "", text)
    text = re.sub(r"^\s*\*?\[[^\]]*\]", "", text, flags=re.M)
    return re.search(r"[A-Za-z]", re.sub(r"\{[^{}]*\}", "", text)) is not None


def wordless(lang):
    """Every message that only puts others together ("{ $who }: { $what }"), as
    the language writes it: French's space before a colon and its quotes, no
    capital lost in German. No translator is asked for them."""
    for f in files():
        if OUTSIDE.match(f):
            continue
        for i, _, b in read(os.path.join(LOCALES, "en-GB", f)):
            if DEVELOPERS.match(b) or has_words(b):
                continue
            t = b
            if lang == "de":
                t = re.sub(r"LOWER(?:_FIRST)?\((\$[\w-]+)\)", r"\1", t)
                t = t.replace("“", "„").replace("”", "“")
            if lang == "fr":
                # (after a value and inside a choice of separator alone)
                t = re.sub(r"(?<=\})([:;?!])", "\u00a0\\1", t)
                t = re.sub(r'(?<=\{")([:;?!])', "\u00a0\\1", t)
                t = t.replace("“", "«\u00a0").replace("”", "\u00a0»")
            yield f, i, b, t


def mark(text):
    return hashlib.sha256(text.encode()).hexdigest()[:8]


def translated(lang):
    """What a language has: id to (the mark of its English, its text)."""
    out = {}
    root = os.path.join(LOCALES, lang)
    for f in files():
        path = os.path.join(root, f)
        if os.path.isfile(path):
            for i, c, b in read(path):
                out[i] = (c if MARK.match(c) else "", b)
    return out


def needed(lang):
    have = translated(lang)
    return [r for r in english() if have.get(r[1], ("", ""))[0] != mark(r[3])]


def todo(lang, folder):
    os.makedirs(os.path.join(folder, "en"), exist_ok=True)
    os.makedirs(os.path.join(folder, lang), exist_ok=True)
    keys, chunk, size, at, last = {}, [], 0, 0, None

    def flush():
        nonlocal chunk, size, at, last
        if chunk:
            at += 1
            with open(os.path.join(folder, "en", f"{at:03}.txt"), "w", encoding="utf-8") as out:
                out.write("\n".join(chunk).lstrip("\n") + "\n")
        chunk, size, last = [], 0, None

    for n, (f, i, c, b) in enumerate(needed(lang), 1):
        if size > CHUNK:
            flush()
        if f != last:
            chunk.append(f"\n@ {f}")
            last = f
        keys[n] = i
        if c:
            chunk.append("# " + re.sub(r", passed to ", " > ", re.sub(r"^in ", "", c)))
        chunk.append(f"{n} = {b}")
        size += len(b)
    flush()
    with open(os.path.join(folder, "keys.json"), "w", encoding="utf-8") as out:
        json.dump(keys, out)
    print(f"{len(keys)} messages in {at} chunks for {LANGUAGES[lang]}")


def chunk_of(path):
    """A chunk's messages by number, and what in it belongs to none."""
    out, cur, bad = {}, None, []
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f.read().split("\n"), 1):
            m = NUMBERED.match(line)
            if line.startswith(("#", "@")):
                cur = None
            elif m:
                cur = int(m[1])
                if cur in out:
                    bad.append(f"{cur}: there twice")
                out[cur] = [m[2]]
            elif cur is not None and line[:1] in (" ", "}", ""):
                out[cur].append(line)
            elif line.strip():
                bad.append(f"line {n} belongs to no message: {line[:60]!r}")
    return {k: "\n".join(v).rstrip() for k, v in out.items()}, bad


VARIABLE = re.compile(r"\$([A-Za-z][\w-]*)")
TERM = re.compile(r"\{ *(-[a-z][\w-]*)")
FUNCTION = re.compile(r"\b([A-Z][A-Z_]+)\(")
CHOICE = re.compile(r"^\s*\*?\[ *([\w-]+) *\]", re.M)
PLURALS = {"zero", "one", "two", "few", "many", "other"}


def faults(e, t):
    """What is wrong with `t` as a translation of `e`, by its form."""
    if not t.strip():
        return ["empty"]
    out = []
    for what, name in ((VARIABLE, "variables"), (TERM, "terms")):
        a, b = set(what.findall(e)), set(what.findall(t))
        if a != b:
            out.append(f"{name}: the English has {sorted(a)}, this {sorted(b)}")
    out += [f"no function {f}" for f in FUNCTION.findall(t)
            if f not in ("LOWER", "LOWER_FIRST", "UPPER_FIRST", "NO_STOP")]
    if t.count("{") - t.count("}") != e.count("{") - e.count("}"):
        out.append("braces do not balance")
    if (".keywords" in e) != (".keywords" in t):
        out.append(".keywords is in one and not the other")
    if "->" in t and t.count("->") > len(re.findall(r"^\s*\*\[", t, re.M)):
        out.append("a choice has no default, *[…]")
    a, b = set(CHOICE.findall(e)) - PLURALS, set(CHOICE.findall(t)) - PLURALS
    # (more keys than the English's are a choice of the translation's own)
    if a - b and ("->" in t or not all(k.isdigit() for k in a)):
        out.append(f"choice keys: the English has {sorted(a)}, this {sorted(b)}")
    if "..." in t:
        out.append("... for …")
    out += [f"{c} is in one and not the other" for c in "…⌘⇧⌥⌃↵›×·°Ø±" if (c in e) != (c in t)]
    if "—" in t and "—" not in e:
        out.append("a dash the English has not")
    if (e[:1] == " ") != (t[:1] == " "):
        out.append("starts with a space in one and not the other")
    return out


def check(lang, folder):
    bad = whole = 0
    for name in sorted(os.listdir(os.path.join(folder, "en"))):
        path = os.path.join(folder, lang, name)
        if not os.path.isfile(path):
            print(f"{name}: not there")
            bad += 1
            continue
        e, _ = chunk_of(os.path.join(folder, "en", name))
        t, wrong = chunk_of(path)
        wrong += [f"{k}: missing" for k in e if k not in t]
        wrong += [f"{k}: not a number of this chunk" for k in t if k not in e]
        wrong += [f"{k}: {w}" for k in e if k in t for w in faults(e[k], t[k])]
        for w in wrong:
            print(f"{name}: {w}")
        bad += len(wrong)
        whole += len(t)
    print(f"{whole} messages, {bad} to put right")
    return bad == 0


def typography(lang, text):
    """French's spaces before : ; ? ! and inside « » do not break a line."""
    if lang != "fr":
        return text
    out = []
    for line in text.split("\n"):
        # a choice's `{ $n ->` and an argument's braces are code
        for part in re.split(r"(\{[^{}]*\}|\{[^{}]*->)", line):
            if not part.startswith("{"):
                part = re.sub(r"(?<=\S) (?=[:;?!»](?:\s|$|[)»]))", "\u00a0", part)
                part = re.sub(r"^ (?=[:;?!»](?:\s|$))", "\u00a0", part) if out else part
                part = part.replace("« ", "«\u00a0")
            out.append(part)
        out.append("\n")
    return "".join(out[:-1])


def take(lang, folder):
    if not check(lang, folder):
        sys.exit("nothing taken")
    with open(os.path.join(folder, "keys.json"), encoding="utf-8") as f:
        keys = {int(k): v for k, v in json.load(f).items()}
    new = {}
    for name in sorted(os.listdir(os.path.join(folder, "en"))):
        e, _ = chunk_of(os.path.join(folder, "en", name))
        t, _ = chunk_of(os.path.join(folder, lang, name))
        for k in e:
            new[keys[k]] = (mark(e[k]), typography(lang, t[k]))
    have = translated(lang)
    have.update(new)
    have.update({i: (mark(b), t) for _, i, b, t in wordless(lang)})
    by_file = {}
    for f in files():
        if not OUTSIDE.match(f):
            for i in dict.fromkeys(i for i, _, _ in read(os.path.join(LOCALES, "en-GB", f))):
                if i in have:
                    by_file.setdefault(f, []).append(i)
    for f in files():
        path = os.path.join(LOCALES, lang, f)
        if f not in by_file:
            if os.path.isfile(path):
                os.remove(path)
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        lines = [f"### {f} in {LANGUAGES[lang]}. Over each message, the mark of the English it was made from",
                 "### (scripts/words-translate.py).", ""]
        for i in by_file[f]:
            lines += [f"# {have[i][0]}", f"{i} = {have[i][1]}"]
        with open(path, "w", encoding="utf-8") as out:
            out.write("\n".join(lines) + "\n")
    print(f"{len(new)} messages into locales/{lang}")


def main():
    args = sys.argv[1:]
    if not args:
        every = len(list(english()))
        for lang, name in LANGUAGES.items():
            left = len(needed(lang))
            print(f"{name}: {every - left} of {every}" + (f", {left} new or changed" if left else ""))
        return
    if len(args) != 3 or args[0] not in ("todo", "check", "take") or args[1] not in LANGUAGES:
        sys.exit(__doc__)
    done = {"todo": todo, "check": check, "take": take}[args[0]](args[1], args[2])
    if done is False:
        sys.exit(1)


if __name__ == "__main__":
    main()
