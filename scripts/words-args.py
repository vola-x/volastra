#!/usr/bin/env python3
"""Refuses a message's arguments passed in each other's places.

cad-words makes a function for each message with arguments, and it takes
them in the alphabetical order of their names, never in the sentence's:
two texts swapped compile, and the app says "Locked by
10:42 since Ana". This reads every call of a message with several arguments
and fails on one where an argument is named for another's place and the one
in its own place is not: `locked(&l.user.name, &when, &v.number)` for
`{ $n }`, `{ $name }`, `{ $since }`. What the names do not tell apart
(`&a, &b`) passes, so look at a new message on screen all the same.
Standard library only.

    python3 -I scripts/words-args.py .
"""
import collections
import os
import re
import sys

CATALOGUE = os.path.join("crates", "cad-words", "locales", "en-GB")
# how much of a call is read for its arguments
LONGEST = 1200


def files(root, ending):
    for at, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in ("target", ".git"))
        yield from (os.path.join(at, n) for n in sorted(names) if n.endswith(ending))


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def messages(root):
    """(module, function) -> the arguments of each message it can be, as its
    function takes them: files of two areas can have one name."""
    out = collections.defaultdict(list)
    base = os.path.join(root, CATALOGUE)
    for path in files(base, ".ftl"):
        stem = os.path.relpath(path, base)[:-len(".ftl")]
        prefix = stem.replace(os.sep, "-") + "-"
        module = os.path.basename(stem).replace("-", "_")
        texts, now = {}, None
        for line in read(path).splitlines():
            m = re.match(r"([a-z][\w-]*) *=(.*)", line)
            if m:
                now = m[1]
                texts[now] = m[2]
            elif now and line[:1] in (" ", "\t", "}"):
                texts[now] += " " + line
            else:
                now = None
        for key, text in texts.items():
            names = sorted(set(re.findall(r"\$(\w+)", text)))
            if len(names) > 1 and key.startswith(prefix):
                out[module, key[len(prefix):].replace("-", "_").lower()].append(names)
    return out


def arguments(text, at):
    """What a call passes, from after its opening bracket."""
    out, depth, start = [], 1, at
    for i in range(at, min(len(text), at + LONGEST)):
        c = text[i]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0:
                out.append(text[start:i])
                return [a.strip() for a in out if a.strip()]
        elif c == "," and depth == 1:
            out.append(text[start:i])
            start = i + 1
    return []


def words(text):
    return set(re.findall(r"[a-z]+", text.lower()))


def is_count(argument):
    return re.search(r"\.(len|count)\(\)$", argument) is not None


def named(name, argument):
    """The argument says it is `name`, as a word of its own: a list's length
    may be the count of it, or what is named for it."""
    own = words(name)
    said = words(argument) | ({"count"} if is_count(argument) else set())
    return bool(own) and own <= said


def for_another(other, argument):
    """The argument is named for `other`. A list's length is not the list, a
    whole `match` names nothing, and one letter (`n`) says nothing."""
    return (
        len(other) > 1
        and "{" not in argument
        and not is_count(argument)
        and named(other, argument)
    )


def swapped(names, passed):
    """The first argument in another's place, as (its name, what is there)."""
    for k, name in enumerate(names):
        if named(name, passed[k]):
            continue
        for j, other in enumerate(names):
            if j != k and for_another(other, passed[k]) and not named(other, passed[j]):
                return name, passed[k]
    return None


def main(root):
    known = messages(root)
    called = {fn for _, fn in known}
    calls, wrong = 0, []
    for path in files(os.path.join(root, "crates"), ".rs"):
        text = read(path)
        for m in re.finditer(r"\b(\w+)::([a-z]\w+)\(", text):
            if m[2] not in called:
                continue
            passed = arguments(text, m.end())
            found = [
                names
                for (module, fn), several in known.items()
                if fn == m[2]
                and (module == m[1] or re.search(rf"\b{module}\s+as\s+{m[1]}\b", text))
                for names in several
                if len(names) == len(passed)
            ]
            if not found:
                continue
            calls += 1
            each = [swapped(names, passed) for names in found]
            if all(each):
                line = text.count("\n", 0, m.start()) + 1
                wrong.append((os.path.relpath(path, root), line, m[2], found[0], each[0]))
    for path, line, fn, names, (name, there) in wrong:
        there = re.sub(r"\s+", " ", there)
        print(f"{path}:{line}: {fn} takes ({', '.join(names)}), and {name} is given {there}")
    if wrong:
        print("words-args: a message's arguments go in the alphabetical order of their names")
        return 1
    print(f"words-args: {calls} calls of messages with several arguments")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else "."))
