#!/usr/bin/env python3
"""Whether the language showing reaches what is kept or sent.

A language is only what is drawn: a part made in German is the part made in
English. Every test runs in English, so a shown text that is saved, or sent to
the engine and compared there later, looks right in all of them. This plays the
app's scripts (tests/visual) twice, in English and in the accented test
language, whose every vowel is doubled ("Frónt" is never typed by anybody), and
holds the two together:

- nothing asked of the engine, and nothing in the file saved at the end, has a
  text of the accented language in it;
- the engine is asked for the same things;
- the file saved at the end is the same;
- each document saved in the other language, opened in both, asks for the same,
  shows nothing of it as changed and is saved again the same.

A script whose clicks miss in the other language (a longer word pushed what they
aim at away) is counted apart: what it asked and saved until then is searched for
shown text all the same. `--language en-GB` plays English against English, which
says what differs between any two runs.

    scripts/words-leaks.py                  # every script that runs on the engine
    scripts/words-leaks.py free-curves ...  # these alone
    scripts/words-leaks.py --language de    # in German, with a decimal comma typed

Needs the app (cargo build -p cad-app --features harness) and the engine (cargo
build --release -p cad-engine). Standard library only.
"""
import argparse
import glob
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import zipfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPTS = os.path.join(ROOT, "tests", "visual")
LOCALES = os.path.join(ROOT, "crates", "cad-words", "locales")
APP = os.environ.get("CAD_APP_BIN", os.path.join(ROOT, "target", "debug", "cad"))
ENGINE = os.environ.get("CAD_ENGINE_BIN", os.path.join(ROOT, "target", "release", "cad-engine"))

# the accented language's vowels, in a text in quotes
ACCENTED = re.compile(r'"([^"]*(?:áá|éé|íí|óó|úú|ÁÁ|ÉÉ|ÍÍ|ÓÓ|ÚÚ)[^"]*)"')
# ids made anew in every run
ID = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|\b[0-9a-f]{32}\b")
# a process's number: in a scratch folder's name, a drawing's key, an autosave's folder
PROCESS = re.compile(r"(showcase-|-\d+-|/end/)\d{2,6}\b(?:-\d{9,})?")
# the clock, which numbers a step of the app's own (`library_step`)
STAMP = re.compile(r'("(?:library_)?step": ?)\d{12,}')
# a document's number, which starts with its engine's: the engines start in any order
DOCUMENT = re.compile(r'("doc": ?)(\d{6,})\b')
LONG = re.compile(r"-?\b\d+\.\d{6,}(?:e[-+]?\d+)?\b")
# asked as often as there is time for, and saying nothing of the document
OFTEN = {"algo.functions", "feature.preview_mesh", "shape.tessellate", "sketch.tessellate",
         "engine.hello", "kernel.hello"}


def accented(text):
    """`text` as the accented test language shows it (`cad_words`' `accented`)."""
    doubled = {v: a * 2 for v, a in zip("aeiouAEIOU", "áéíóúÁÉÍÓÚ")}
    others = dict(zip("cCnNsSyYzZ", "çÇñÑšŠýÝžŽ"))
    return "[" + "".join(doubled.get(c) or others.get(c, c) for c in text) + "]"


def catalogue(language):
    """Each message of `language` that is one line and has no argument, by id."""
    out = {}
    for path in sorted(glob.glob(os.path.join(LOCALES, language, "**", "*.ftl"), recursive=True)):
        with open(path, encoding="utf-8") as f:
            for m in re.finditer(r"^([a-z][\w-]*) = ([^{\n]+)$", f.read(), re.M):
                out[m[1]] = m[2].strip()
    return out


def shown_in(language):
    """What each English label is drawn as: a menu's row and a tree's are named to
    a script by what they show."""
    english = catalogue("en-GB")
    if language == "accented":
        return {text: accented(text) for text in english.values()}
    other, out = catalogue(language), {}
    # a command's title first: most menu rows are commands
    for key in sorted(english, key=lambda k: not k.startswith(("cmd-", "core-document-"))):
        if key in other:
            out.setdefault(english[key], other[key])
    return out


def renamed(value, shown):
    """A step with what it points at by a label (`menu/Suppress`) named as drawn."""
    if isinstance(value, list):
        return [renamed(v, shown) for v in value]
    if not isinstance(value, dict):
        return value
    out = {k: renamed(v, shown) for k, v in value.items()}
    if isinstance(on := out.get("on"), str) and "/" in on:
        place, label = on.split("/", 1)
        out["on"] = f"{place}/{shown.get(label, label)}"
    return out


def script(name, language, folder):
    """The steps of a script, played in `language`, every document open at the end
    written as an autosave writes it (a drawing's part has no file to ask for)."""
    with open(os.path.join(SCRIPTS, name + ".json"), encoding="utf-8") as f:
        steps = json.load(f)
    steps = steps["steps"] if isinstance(steps, dict) else steps
    if language != "en-GB":
        steps = renamed(steps, shown_in(language))
    out = [{"command": "debug.language", "args": {"language": language, "quiet": True}}]
    for step in steps:
        if isinstance(step, dict) and ({"check", "screenshot", "geometry"} & step.keys()):
            continue
        step = json.loads(json.dumps(step).replace(f"/tmp/cad-visual/{name}/", folder + "/"))
        if language in ("de", "fr", "it") and isinstance(step, dict):
            typed = step.get("type")
            if isinstance(typed, str) and re.fullmatch(r"[=\d.+*/() -]+", typed):
                step["type"] = typed.replace(".", ",")
            # the point of a number typed a key at a time; alone it is Point's key
            last = out[-1].get("key") if isinstance(out[-1], dict) else None
            if step.get("key") == "." and isinstance(last, str) and last.isdigit():
                step["key"] = ","
        out.append(step)
    return out + [{"wait_ms": 300},
                  {"command": "debug.recovery_root", "args": {"dir": folder + "/end"}},
                  {"command": "debug.autosave"},
                  {"wait_ms": 500}]


def opened(path, language, folder):
    """The steps that open the document at `path`, in `language`, and save it again
    under another name: first as an autosave, which writes only what has changed."""
    return [{"command": "debug.language", "args": {"language": language, "quiet": True}},
            {"command": "file.open", "args": {"path": path}},
            {"wait_ms": 700},
            {"command": "debug.recovery_root", "args": {"dir": folder + "/end"}},
            {"command": "debug.autosave"},
            {"wait_ms": 300},
            {"command": "file.save_as",
             "args": {"path": folder + "/again" + os.path.splitext(path)[1]}},
            {"wait_ms": 300}]


class Run:
    """One script played: what it asked, what it saved."""

    def __init__(self, steps, folder):
        self.folder = folder
        os.makedirs(folder + "/trace")
        with open(folder + "/script.json", "w", encoding="utf-8") as f:
            json.dump(steps(folder), f)
        env = {**os.environ, "CAD_ENGINE_TRACE": folder + "/trace", "CAD_ENGINE_BIN": ENGINE,
               "RUST_LOG": "warn"}
        try:
            r = subprocess.run([APP, "--offscreen", "--size", "1920x1080", "--delay-ms", "0",
                                "--script", folder + "/script.json"],
                               env=env, capture_output=True, text=True, timeout=240)
            self.log = r.stdout + r.stderr
        except subprocess.TimeoutExpired:
            self.log = "FAILED: not finished in 240 s"
        self.failed = [x for x in self.log.splitlines() if "FAILED" in x]
        self.asked = self.requests()
        self.kept = self.saved()

    def plain(self, text):
        """What differs between any two runs made the same: folders, new ids."""
        text = text.replace(self.folder + "/", "/run/")
        text = STAMP.sub(r"\g<1>0", text)
        text = DOCUMENT.sub(lambda m: f"{m[1]}{int(m[2]) % 100000}", text)
        # a click goes through the window's pixels, which a wider panel moves
        text = LONG.sub(lambda m: f"{float(m[0]):.5f}", text)
        return PROCESS.sub(r"\1n", ID.sub("id", text))

    def requests(self):
        engines = []
        for path in glob.glob(self.folder + "/trace/*"):
            with open(path, encoding="utf-8") as f:
                lines = f.read().splitlines()
            if lines:
                engines.append((json.loads(lines[0]).get("base", 0), lines))
        text = "\n".join(x for _, lines in sorted(engines, key=lambda e: e[0]) for x in lines)
        out = []
        for line in self.plain(text).splitlines():
            v = json.loads(line)
            if v.get("method") in OFTEN or "method" not in v:
                continue
            params = v.get("params")
            if isinstance(params, dict) and isinstance(params.get("have"), list):
                params["have"] = []  # the meshes the app has yet
            out.append({k: x for k, x in v.items() if k not in ("id", "task")})
        return out

    def saved(self):
        """Every file written, what a document's archive holds each by itself."""
        out = {}
        for folder, _, names in sorted(os.walk(self.folder)):
            if folder.startswith(self.folder + "/trace"):
                continue
            for name in sorted(names):
                path = os.path.join(folder, name)
                if name == "script.json" or name.endswith((".png", ".pdf", ".step", ".stl")):
                    continue
                if zipfile.is_zipfile(path):
                    with zipfile.ZipFile(path) as z:
                        files = {e: z.read(e) for e in z.namelist()}
                    # its entries' checksums and when it was saved: the entries are held
                    files.pop("manifest.json", None)
                else:
                    with open(path, "rb") as f:
                        files = {"": f.read()}
                kind = os.path.splitext(name)[1] or name
                n = sum(1 for k in out if k.startswith(kind + " "))
                for entry, data in files.items():
                    try:
                        text = self.plain(data.decode("utf-8"))
                    except UnicodeDecodeError:
                        text = data
                    if not entry and isinstance(text, str):
                        text = re.sub(r"\d{5,}", "n", text)  # when, and by which process
                    out[f"{kind} {n} {entry}".rstrip()] = text
        return out


def first_difference(a, b, at=""):
    """Where two JSON values part, and what each has there."""
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(a.keys() | b.keys()):
            if a.get(k) != b.get(k):
                return first_difference(a.get(k), b.get(k), f"{at}.{k}")
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b)):
            if x != y:
                return first_difference(x, y, f"{at}[{i}]")
    return f"{at}: {json.dumps(a)[:120]} -> {json.dumps(b)[:120]}"


def leaks(run):
    """The accented language's text in what `run` asked and saved."""
    out = []
    for v in run.asked:
        for m in ACCENTED.finditer(json.dumps(v, ensure_ascii=False)):
            out.append(f"sent in {v['method']}: {m[1][:90]}")
    for entry, text in run.kept.items():
        for m in ACCENTED.finditer(text if isinstance(text, str) else ""):
            out.append(f"saved in {entry}: {m[1][:90]}")
    return list(dict.fromkeys(out))[:6]


def differences(a, b):
    """What `b` asked and saved that `a` did not, or otherwise."""
    out = []
    # what runs beside each other asks in either order
    x, y = (Counter(json.dumps(v, sort_keys=True) for v in r.asked) for r in (a, b))
    if gone := list((x - y).elements()):
        first = json.loads(gone[0])
        near = next((n for n in map(json.loads, (y - x).elements())
                     if n["method"] == first["method"]), None)
        out.append(f"asked otherwise, {first['method']}: "
                   + (first_difference(first, near) if near else f"not asked, {gone[0][:160]}"))
    elif new := list((y - x).elements()):
        out.append(f"asked besides: {new[0][:200]}")
    for entry in sorted(a.kept.keys() | b.kept.keys()):
        x, y = a.kept.get(entry), b.kept.get(entry)
        # an autosave's own marker says when and by which process
        if x == y or entry.startswith(".json "):
            continue
        try:
            out.append(f"saved in {entry}{first_difference(json.loads(x), json.loads(y))}")
        except (TypeError, ValueError):
            out.append(f"saved in {entry}: not the same")
    return out[:12]


def held(name, language):
    """What is wrong with `name` played in `language`, in words, why it was not
    played to its end there, if it was not, and how many documents were opened again."""
    with tempfile.TemporaryDirectory(prefix="words-leaks-") as folder:
        root = os.path.realpath(folder)
        a = Run(lambda f: script(name, "en-GB", f), root + "/english")
        b = Run(lambda f: script(name, language, f), root + "/other")
        # a script that did nothing proves nothing
        if not a.asked or not b.asked:
            last = (a if not a.asked else b).log.strip().splitlines()[-1:]
            return [], f"nothing was asked of the engine: {''.join(last)[:200]}", 0
        out = leaks(b)
        if a.failed:
            return out, f"fails in English: {a.failed[0][:160]}", 0
        if b.failed:
            return out, b.failed[0][:200], 0
        out += differences(a, b)
        documents = sorted(glob.glob(b.folder + "/end/**/*.vola*", recursive=True))
        for n, path in enumerate(documents):
            x, y = (Run(lambda f, l=l: opened(path, l, f), f"{root}/{n}-{way}")
                    for way, l in enumerate(("en-GB", language)))
            kind = os.path.splitext(path)[1]
            again = leaks(y) + differences(x, y)
            if x.failed or y.failed:
                again.append((x.failed + y.failed)[0][:200])
            if not all(any(k.startswith(kind) for k in r.kept) for r in (x, y)):
                again.append("not saved again")
            if y.kept.keys() != x.kept.keys():
                again.append("changed by opening it")
            out += [f"{kind} opened again: {o}" for o in again[:4]]
        unsaved = None if a.kept or b.kept else "nothing was left to save at the end"
        return out, unsaved, len(documents)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("names", nargs="*", help="scripts of tests/visual; every one with none")
    p.add_argument("--language", default="accented")
    p.add_argument("--jobs", type=int, default=max(2, (os.cpu_count() or 4) // 2))
    a = p.parse_args()
    for need in (APP, ENGINE):
        if not os.path.exists(need):
            sys.exit(f"{need} is not built")
    names = a.names
    if not names:
        for path in sorted(glob.glob(SCRIPTS + "/*.json")):
            with open(path, encoding="utf-8") as f:
                v = json.load(f)
            if isinstance(v, dict) and v.get("kernel") == "engine":
                names.append(os.path.basename(path)[:-5])
    start, wrong, unplayed, again = time.time(), 0, 0, 0
    with ThreadPoolExecutor(a.jobs) as pool:
        played = pool.map(lambda n: held(n, a.language), names)
        for name, (found, unended, documents) in zip(names, played):
            again += documents
            if found:
                wrong += 1
                print(name, *found, sep="\n    ", flush=True)
            if unended:
                unplayed += 1
                print(f"{name}: not played to its end: {unended}", flush=True)
    print(f"words-leaks: {len(names) - wrong} of {len(names)} scripts keep and ask in {a.language} "
          f"what they do in English, {unplayed} not played to their end, "
          f"{again} documents opened again in both, "
          f"{time.time() - start:.0f} s")
    sys.exit(1 if wrong else 0)


if __name__ == "__main__":
    main()
