#!/usr/bin/env python3
"""Refuses messages a user would not understand.

A message is written in the middle of the code, where what "it" is is plain to
whoever writes it. The user has only the message. This holds every text of the
English catalogue (crates/cad-words/locales/en-GB) to the rules in AGENTS.md,
"Text and languages", in two ways. Standard library only.

    python3 -I scripts/words-plain.py              # the check (make check)
    python3 -I scripts/words-plain.py --read       # read what is new or changed
    python3 -I scripts/words-plain.py --mark CODE  # it has been read

1. It refuses the wordings in RULES, in the catalogue and in the texts typed
   outside it: Imbrex's server and set-up, and Flow. scripts/words-plain.tsv
   lists the few that may keep one: the message's id, or the text as typed, then
   the rule's name and why.

2. It refuses a new or changed message until it has been read by itself, away
   from the code. --read prints each with where it shows, and with sample values
   in place of its variables, as a user sees it. Its last line gives the code
   that --mark takes. The code is made from the texts, so a text changed after it was
   read has to be read again. Never mark what you have not read.

scripts/words-read.txt holds a mark for each message that has been read, made
from its id and its text.
"""
import argparse
import ast
import glob
import hashlib
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
ENGLISH = os.path.join(ROOT, "crates", "cad-words", "locales", "en-GB")
ALLOWED = os.path.join(HERE, "words-plain.tsv")
READ = os.path.join(HERE, "words-read.txt")
# Texts a user reads that are typed in the code, not in the catalogue
TYPED = ("imbrex/server/src", "crates/pdm-cloud/src", "crates/pdm-link/src",
         "crates/pdm-protocol/src", "crates/pdm-client/src", "extensions/flow")

# name, what is refused, what to write instead. {} is a variable in the text
RULES = [
    ("is-no", r"(?<![Tt]here )\b(?:is|are|was|were) no (?!longer\b|more than\b|less than\b|later than\b)",
     "say “is not a …”, or “There is no …”"),
    ("gone", r"\b(?:is|are|was|were) gone\b|, gone\b|\(gone\)", "say “no longer exists”"),
    ("not-there", r"\b(?:is|are) not there\b|\bnot there any more\b", "say “does not exist” or “no longer exists”"),
    ("no-such", r"\bno such\b", "say “That … does not exist” or “There is no … called …”"),
    ("does-not-do", r"\b(?:does|do|did) not (?:build|knit|fill|trim(?! at)|loft|sweep|offset|fold|unfold|draft|thicken|answer|read|load|parse|lie flat|divide|shell|fillet)\b",
     "say it as a failure: “could not be filled”"),
    ("cannot-be-read", r"\bcannot be (?:read|written|fetched|made|built|parsed)\b(?! \{\})", "it was tried: say “could not be read”"),
    ("says-why", r"\b(?:says?|said|saying) (?:why|what|where|how|so)\b", "say where to look, or give the reason itself"),
    ("as-it-comes", r"\bas (?:it|they) comes?\b|\bas (?:it|they) (?:is|are)$", "say what happens to it"),
    ("less-far", r"\bless far\b|\bfurther out of\b", "say “a shorter distance”"),
    ("question", r"^(?:Which|Whose|From where|To where|Where to|Add what|Move what|As what)\b[^.]*\?$", "an error is not a question: say “No … was given”"),
    ("starts-with-it", r"^(?:It|They|Its|Their)\b", "name the thing"),
    ("starts-with-what", r"^(?:What|Whatever) (?:it|its|they|this|that|was|is|you)\b", "name the thing"),
    ("past-participle", r"\b(?:is|are) (?:drawn|given|asked|told) of\b|\bpast its (?:time|end|start)\b", "use an ordinary sentence"),
    ("must-is", r"^\{\} (?:is|are) (?:a number|one of|true or false)\b", "say “must be …”"),
    ("odd-word", r"\b(?:lately|anew|thereof|whole again|by itself again|left alone|make fewer|mended|weighed|baked|squashed)\b", "use an everyday word"),
    ("code-word", r"\b(?:meshed|tessellated|journal|kernel|mock|bytes|manifest lists|null|nil|NaN|finite|enum|payload|serialis\w*|deserialis\w*|parse[sd]?|mutex|panic(?:ked)?|timed? out after)\b", "that is the code's word, not the user's"),
    ("square-to", r"\bsquare to\b", "say “at right angles to”"),
    ("pick", r"\b[Pp]ick(?:s|ed|ing)?\b", "say “select” for a thing in the model, “choose” from a list"),
    ("stops", r"[a-z)”][.] [A-Z][^.!?…]*[^.!?…:}”]$", "two sentences each end with a full stop"),
]


def texts():
    """Every message: (id, its text on one line, the comment over it, file)."""
    for path in sorted(glob.glob(os.path.join(ENGLISH, "**", "*.ftl"), recursive=True)):
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
        note, key, parts = [], None, []
        rel = os.path.relpath(path, ENGLISH)
        for line in lines + [""]:
            m = re.match(r"([a-zA-Z][\w-]*) =(.*)$", line)
            if m or not line.startswith((" ", "}")):
                if key:
                    yield from values(key, parts, " ".join(note), rel)
                    note = []
                key, parts = None, []
            if m:
                key, parts = m[1], [m[2]]
            elif key:
                parts.append(line)
            elif line.startswith("# "):
                note.append(line[2:])
            elif not line.strip():
                note = []


def typed():
    """Every text typed outside the catalogue: (file:line, the text)."""
    spec = importlib.util.spec_from_file_location("words_inventory", os.path.join(HERE, "words-inventory.py"))
    rust = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(rust)
    for top in TYPED:
        for folder, inner, names in os.walk(os.path.join(ROOT, top)):
            inner[:] = sorted(d for d in inner if d not in ("tests", "testdata", "recordings", "__pycache__"))
            for name in sorted(names):
                path = os.path.join(folder, name)
                rel = os.path.relpath(path, ROOT)
                if name.endswith(".rs") and not name.endswith("tests.rs"):
                    rows = []
                    rust.scan_rust(path, rel, "pdm-client", rows, set())
                    for _, _, line, text, chain in rows:
                        if rust.kind_of(text, chain, "pdm-client") in ("text", "error-attr"):
                            yield f"{rel}:{line}", text
                elif name.endswith(".py"):
                    for line, text in python(path):
                        yield f"{rel}:{line}", text


def python(path):
    """A Python file's texts of more than one word, but its doc strings."""
    with open(path, encoding="utf-8") as f:
        tree = ast.parse(f.read())
    not_shown = set()
    for node in ast.walk(tree):
        body = getattr(node, "body", None)
        if isinstance(body, list) and body and isinstance(body[0], ast.Expr):
            not_shown.add(id(body[0].value))
        if isinstance(node, ast.JoinedStr):
            not_shown.update(id(v) for v in node.values)
    for node in ast.walk(tree):
        if id(node) in not_shown:
            continue
        if isinstance(node, ast.JoinedStr):
            text = "".join(v.value if isinstance(v, ast.Constant) else "{}" for v in node.values)
        elif isinstance(node, ast.Constant) and isinstance(node.value, str):
            text = node.value
        else:
            continue
        if re.search(r"[A-Za-z]{2,} +[A-Za-z]{2,}", text):
            yield node.lineno, text


def values(key, parts, note, rel):
    """The message's own text and each attribute's, but what a search looks for."""
    name, held = key, []
    for part in parts:
        m = re.match(r"\s+\.([\w-]+) =(.*)$", part)
        if m:
            yield name, " ".join(" ".join(held).split()), note, rel
            name, held = f"{key}.{m[1]}", [m[2]]
        else:
            held.append(part)
    yield name, " ".join(" ".join(held).split()), note, rel


def close(text, start):
    depth = 0
    for i in range(start, len(text)):
        depth += (text[i] == "{") - (text[i] == "}")
        if depth == 0:
            return i
    return len(text) - 1


def forms(text, value):
    """The text as it can show: each choice of a select in turn, and `value`
    for each variable."""
    start = text.find("{")
    if start < 0:
        return [text]
    end = close(text, start)
    inner = text[start + 1:end].strip()
    after = forms(text[end + 1:], value)
    if "->" in inner:
        head, rest = inner.split("->", 1)
        shown, depth, at = [], 0, []
        for m in re.finditer(r"[{}]|\*?\[[^\]{}]+\]", rest):
            if m[0] in "{}":
                depth += 1 if m[0] == "{" else -1
            elif depth == 0:
                at.append(m)
        for m, following in zip(at, at[1:] + [None]):
            body = rest[m.end():following.start() if following else None].strip()
            shown += forms(body, value)
        # each choice with the text after it, not every pair of choices
        return [text[:start] + s + after[min(i, len(after) - 1)] for i, s in enumerate(shown)]
    literal = re.fullmatch(r'"(.*)"', inner)
    put = literal[1] if literal else value(inner)
    return [text[:start] + put + a for a in after]


TERMS = {"-app": "Volastra", "-apps": "Volastras", "-pdm": "Imbrex", "-link": "Imbrex Link", "-files-app": "Finder"}
SAMPLES = [
    (r"name|label|title|what|who|item|feature|part\b|tool", "Boss-Extrude1"),
    (r"path|file|dir|folder|src|dst", "Bracket.volapart"),
    (r"key|chord", "⌘S"),
    (r"^n$|count|total|len|left|most", "3"),
    (r"mm|size|radius|distance|length|thick|deep|value", "12"),
    (r"^e$|why|error|reason|message|detail", "the disk is full"),
]


def sample(inner):
    name = re.search(r"-[a-z][\w-]*|\$[\w-]+", inner)
    if not name:
        return "…"
    if name[0] in TERMS:
        return TERMS[name[0]]
    word = name[0].lstrip("$")
    for like, shown in SAMPLES:
        if re.search(like, word):
            return shown
    return f"‹{word}›"


def bare(inner):
    name = re.search(r"-[a-z][\w-]*", inner)
    return TERMS.get(name[0], "{}") if name else "{}"


def mark(key, text):
    return hashlib.sha256(f"{key}\0{text}".encode()).hexdigest()[:12]


def checked(key):
    return not key.endswith((".keywords",))


def to_read(text):
    """A single word is a label: there is nothing to misread."""
    return len(re.findall(r"[^\W\d_]{2,}", " ".join(forms(text, bare)))) > 1


def faults(shown):
    said = set()
    for form in shown:
        for name, pattern, instead in RULES:
            if name not in said and re.search(pattern, form):
                said.add(name)
                yield name, instead


def allowed():
    out = set()
    with open(ALLOWED, encoding="utf-8") as f:
        for line in f:
            if line.strip() and not line.startswith("#"):
                key, name = line.split("\t")[:2]
                out.add((key, name))
    return out


def marks():
    if not os.path.exists(READ):
        return set()
    with open(READ, encoding="utf-8") as f:
        return {line.strip() for line in f if line.strip() and not line.startswith("#")}


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--read", action="store_true", help="print each message not read yet, as a user sees it")
    ask.add_argument("--mark", metavar="CODE", help="the messages --read printed have been read")
    args = ask.parse_args()

    every = [t for t in texts() if checked(t[0])]
    may, read = allowed(), marks()
    unread = [t for t in every if to_read(t[1]) and mark(t[0], t[1]) not in read]
    code = hashlib.sha256("".join(mark(t[0], t[1]) for t in unread).encode()).hexdigest()[:6]

    if args.mark:
        if args.mark != code:
            sys.exit("words-plain: the messages have changed since that code was given, or it is another's: run --read again")
        now = sorted(mark(t[0], t[1]) for t in every if to_read(t[1]))
        with open(READ, "w", encoding="utf-8") as f:
            f.write("# A mark for each message that has been read by itself: scripts/words-plain.py writes it.\n")
            f.write("\n".join(now) + "\n")
        print(f"words-plain: {len(unread)} messages marked as read")
        return

    bad = 0
    for key, text, _, rel in every:
        for name, instead in faults(forms(text, bare)):
            if (key, name) not in may:
                bad += 1
                print(f"{rel}: {key}\n    {text}\n    {name}: {instead}")
    outside = [t for t in typed() if "\n" not in t[1]]
    for where, text in outside:
        for name, instead in faults([re.sub(r"\{[^{}]*\}", "{}", text)]):
            if (text, name) not in may:
                bad += 1
                print(f"{where}\n    {text}\n    {name}: {instead}")

    if args.read:
        for key, text, note, rel in unread:
            print(f"\n{key}")
            if note:
                print(f"  where: {note}")
            for form in dict.fromkeys(forms(text, sample)):
                print(f"  reads: {form}")
        if unread:
            print(f"""
{len(unread)} to read. For each, as someone who has never seen the code:
  - What happened, or what does this do? Is everything it speaks of named?
  - What does it mean for my part, or what do I do now?
  - Would I say it like this to a colleague?
Reword each one that fails, and read again. Then: python3 -I scripts/words-plain.py --mark {code}""")
        return

    if unread:
        print(f"words-plain: {len(unread)} new or changed messages have not been read by themselves:")
        for key, text, _, _ in unread[:10]:
            print(f"    {key} = {text}")
        if len(unread) > 10:
            print(f"    and {len(unread) - 10} more")
        print("  Read them as a user does: python3 -I scripts/words-plain.py --read")
    if bad:
        print(f"words-plain: {bad} messages a user would not understand. AGENTS.md, “Text and languages”, has the rules.")
    if bad or unread:
        sys.exit(1)
    print(f"words-plain: {len(every)} messages, all read, and {len(outside)} texts outside the catalogue")


if __name__ == "__main__":
    main()
