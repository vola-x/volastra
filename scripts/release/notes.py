#!/usr/bin/env python3
"""Reads a release's notes, scripts/release/notes/<version>.md, and refuses
those that break the rules of the README.md beside them.

    python3 -I scripts/release/notes.py 0.1.2-beta              check and print them
    python3 -I scripts/release/notes.py 0.1.2-beta --mark CODE  they have been read

The code is made from the text. publish.py and list.py take only notes marked
with it, so none is published that nobody but its writer has read.
"""

import argparse
import hashlib
import pathlib
import re
import sys

NOTES = pathlib.Path(__file__).resolve().parent / "notes"
# the title of each list, its name in releases.json, the most it may hold and
# the longest its lines may be: two lines in the app at most
LISTS = {
    "New Features": ("features", 3, 100),
    "Minor Updates": ("minor", 8, 90),
    "Bug Fixes & Misc": ("fixes", 15, 90),
}
LONGEST_NAME = 32
MARK = re.compile(r"\n*<!-- read: ([0-9a-f]{8}) -->\s*\Z")
# what people do not say, and what says nothing
REFUSED = [
    (r"\b(?:powerful|seamless(?:ly)?|robust(?:ness)?|effortless(?:ly)?|intuitive|cutting-edge|"
     r"streamlined?|revamped|supercharged?|delightful|next-level|game-chang\w+)\b", "sells it"),
    (r"\b(?:enhance(?:d|s|ments?)?|leverag\w+|utili[sz]\w+|facilitat\w+|functionality|"
     r"implement(?:ed|s|ation)|refactor\w*|optimi[sz](?:ed|ations?))\b", "is not what a person says"),
    (r"\b(?:various|several|miscellaneous|numerous|general) (?:\w+ )?(?:fixes|improvements|changes|bugs)\b",
     "says nothing: name them, or leave it out"),
    (r"\b(?:added|adds|introduc\w+) support for\b|\b(?:allows?|allowing|enables?|enabling) (?:you|users?)\b",
     "say what they can do: “You can …”, or begin with the verb"),
    (r"\busers?\b", "say “you”"),
    (r"[—;`]|\.\s+\S|\.$", "is more than one plain line"),
    (r"https?://|#\d+", "holds an address or an issue's number"),
]


def fail(why):
    sys.exit(f"notes.py: {why}")


def code(text):
    return hashlib.sha256(text.strip().encode()).hexdigest()[:8]


def parse(text):
    """The notes as releases.json has them, and what is wrong with them."""
    notes, wrong, here, last = {}, [], None, -1
    for line in (line.rstrip() for line in text.splitlines()):
        if not line:
            continue
        if line.startswith("## "):
            title = line[3:]
            if title not in LISTS:
                fail(f"“{title}” is not one of the lists: {', '.join(LISTS)}")
            if list(LISTS).index(title) <= last:
                wrong.append(f"“{title}” comes too late, or twice")
            here, last = title, list(LISTS).index(title)
            notes[LISTS[here][0]] = []
            continue
        if not line.startswith("- ") or here is None:
            fail(f"not a list's title or a line of one: {line}")
        name, most, longest = LISTS[here]
        said = line[2:]
        if name == "features":
            found = re.fullmatch(r"\*\*(.+?)\*\*: (.+)", said)
            if not found:
                fail(f"a new feature is written “- **Its name**: what it does”: {line}")
            title, said = found.groups()
            notes[name].append({"name": title, "line": said})
            if len(title) > LONGEST_NAME:
                wrong.append(f"“{title}” is {len(title)} letters, {LONGEST_NAME} at most")
        else:
            notes[name].append(said)
        if len(said) > longest:
            wrong.append(f"“{said}” is {len(said)} letters, {longest} at most")
        for pattern, why in REFUSED:
            bad = re.search(pattern, line[2:], re.IGNORECASE)
            if bad:
                wrong.append(f"“{said}”: “{bad.group(0)}” {why}")
    for title, (name, most, _) in LISTS.items():
        if name in notes and not 1 <= len(notes[name]) <= most:
            wrong.append(f"“{title}” holds {len(notes[name])}, from 1 to {most}")
    return notes, wrong or ([] if notes else ["there is nothing in them"])


def read(version):
    """The text of the notes of `version`, and its mark."""
    path = NOTES / f"{version}.md"
    if not path.is_file():
        fail(f"{version} has no notes: write {path.relative_to(NOTES.parents[2])}")
    whole = path.read_text()
    mark = MARK.search(whole)
    return path, MARK.sub("", whole).strip(), mark and mark.group(1)


def ready(version):
    """The notes of `version`: as releases.json has them, and as written.
    Stops where they break a rule or are not marked as read."""
    _, text, mark = read(version)
    notes, wrong = parse(text)
    if wrong:
        fail("\n  ".join([f"the notes of {version} break the rules:", *wrong]))
    if mark != code(text):
        fail(f"the notes of {version} have not been read since they were changed "
             "(scripts/release/notes/README.md, Checking them)")
    return notes, text


def main():
    parser = argparse.ArgumentParser(description="Checks a release's notes.")
    parser.add_argument("version", help="as in Cargo.toml, such as 0.1.2-beta")
    parser.add_argument("--mark", metavar="CODE", help="they have been read: the code printed with them")
    args = parser.parse_args()
    version = args.version.removeprefix("v")
    path, text, mark = read(version)
    _, wrong = parse(text)
    if wrong:
        fail("\n  ".join([f"the notes of {version} break the rules:", *wrong]))
    now = code(text)
    if args.mark:
        if args.mark != now:
            fail("that code is for another text: read them again")
        path.write_text(f"{text}\n\n<!-- read: {now} -->\n")
        print(f"{version}: marked as read")
        return
    print(f"{text}\n\n{'read already' if mark == now else 'not read yet'}: {now}")


if __name__ == "__main__":
    main()
