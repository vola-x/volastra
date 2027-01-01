#!/usr/bin/env python3
"""Inventory of the text in the app's code: every string literal in a
crate's src/, outside comments and test code, with what it is passed to and
a guess at who reads it. Standard library only.

    python3 -I scripts/words-inventory.py . target/words

Writes inventory.tsv (one literal a row) and summary.txt.
"""
import os
import re
import sys
import tokenize
import io

LOG_MACROS = {"info", "warn", "error", "debug", "trace", "eprintln", "println",
              "eprint", "print", "log", "dbg"}
PANIC_MACROS = {"panic", "unreachable", "todo", "unimplemented", "assert",
                "assert_eq", "assert_ne", "debug_assert", "debug_assert_eq",
                "debug_assert_ne", "assert_matches"}
PANIC_METHODS = {"expect", "expect_err"}
BRAND = {"app": "{APP}", "pdm": "{PDM}", "apps": "{APPS}", "app_id": "{APP_ID}",
         "pdm_id": "{PDM_ID}", "part_ext": "{PART_EXT}",
         "assembly_ext": "{ASSEMBLY_EXT}", "drawing_ext": "{DRAWING_EXT}",
         "algo_ext": "{ALGO_EXT}", "store_ext": "{STORE_EXT}",
         "template_ext": "{TEMPLATE_EXT}",
         "entity_template_ext": "{ENTITY_TEMPLATE_EXT}", "link": "{LINK}",
         "motto": "{MOTTO}"}

# Who reads a crate's text (the Terminal's help and log lines stay English; the
# engine and Imbrex send ids).
AUDIENCE = {
    "cad-ui": "app", "cad-app": "app", "cad-commands": "app",
    "cad-tools": "app", "cad-sketch": "app",
    "cad-drawing": "app", "cad-core": "app", "cad-model": "app",
    "cad-render": "app", "cad-theme": "app",
    "cad-extension": "app", "cad-brand": "app",
    "pdm-client": "app", "pdm-link": "app",
    "cad-engine": "engine", "cad-features": "engine",
    "cad-gcs": "engine", "velarium": "engine", "cad-topo": "engine",
    "cad-files": "engine", "cad-kernel": "engine",
    "cad-protocol": "engine", "cad-occt": "engine",
    "cad-algo": "engine", "cad-fcstd": "engine",
    "pdm-server": "imbrex", "pdm-cloud": "app",
    "pdm-protocol": "imbrex",
    "cad-script": "terminal", "cad-terminal": "terminal",
    # its errors are for the log: the app says them in words of its own
    "cad-update": "dev",
}
SKIP_CRATES = {"cad-baselines", "pdm-testing"}


def lex(src):
    """Tokens of Rust source: (kind, value, line). Kinds: id, str, bstr,
    punct, num, char, life. Comments dropped."""
    i, n, line = 0, len(src), 1
    out = []
    while i < n:
        c = src[i]
        if c == "\n":
            line += 1
            i += 1
            continue
        if c.isspace():
            i += 1
            continue
        if src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
            continue
        if src.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if src.startswith("/*", i):
                    depth += 1
                    i += 2
                elif src.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    if src[i] == "\n":
                        line += 1
                    i += 1
            continue
        m = re.match(r'(b|c)?r(#*)"', src[i:i + 40])
        if m and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            hashes = m.group(2)
            start = i + m.end()
            end = src.find('"' + hashes, start)
            text = src[start:end]
            out.append(("bstr" if m.group(1) == "b" else "str", text, line))
            line += text.count("\n")
            i = end + 1 + len(hashes)
            continue
        if c == '"' or (c in "bc" and i + 1 < n and src[i + 1] == '"'
                        and not (i > 0 and (src[i - 1].isalnum() or src[i - 1] == "_"))):
            kind = "bstr" if c == "b" else "str"
            j = i + (1 if c == '"' else 2)
            buf, start_line = [], line
            while j < n and src[j] != '"':
                if src[j] == "\\":
                    e = src[j + 1]
                    if e == "\n":
                        line += 1
                        j += 2
                        while j < n and src[j] in " \t\r\n":
                            if src[j] == "\n":
                                line += 1
                            j += 1
                        continue
                    if e == "u":
                        k = src.find("}", j)
                        try:
                            buf.append(chr(int(src[j + 3:k], 16)))
                        except ValueError:
                            pass
                        j = k + 1
                        continue
                    if e == "x":
                        buf.append(chr(int(src[j + 2:j + 4], 16)))
                        j += 4
                        continue
                    buf.append({"n": "\n", "t": "\t", "r": "", "0": ""}.get(e, e))
                    j += 2
                    continue
                if src[j] == "\n":
                    line += 1
                buf.append(src[j])
                j += 1
            out.append((kind, "".join(buf), start_line))
            i = j + 1
            continue
        if c == "'":
            if src.startswith("\\", i + 1):
                j = src.find("'", i + 3)
                out.append(("char", src[i:j + 1], line))
                i = j + 1
                continue
            if i + 2 < n and src[i + 2] == "'":
                out.append(("char", src[i:i + 3], line))
                i += 3
                continue
            m = re.match(r"'[A-Za-z_]\w*", src[i:])
            if m:
                out.append(("life", m.group(0), line))
                i += m.end()
                continue
            # a multi-byte char literal
            j = src.find("'", i + 1)
            out.append(("char", src[i:j + 1], line))
            i = j + 1
            continue
        if c.isalpha() or c == "_":
            m = re.match(r"[A-Za-z_]\w*", src[i:])
            out.append(("id", m.group(0), line))
            i += m.end()
            continue
        if c.isdigit():
            m = re.match(r"[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?[A-Za-z0-9_]*", src[i:])
            out.append(("num", m.group(0), line))
            i += m.end()
            continue
        if src.startswith("::", i):
            out.append(("punct", "::", line))
            i += 2
            continue
        out.append(("punct", c, line))
        i += 1
    return out


class Frame:
    __slots__ = ("opener", "caller", "macro", "attr", "arg", "pieces", "line",
                 "skip", "concat")

    def __init__(self, opener, caller, macro, attr, line):
        self.opener, self.caller, self.macro, self.attr = opener, caller, macro, attr
        self.arg, self.pieces, self.line, self.skip = 0, [], line, False
        self.concat = macro and caller == "concat"


def scan_rust(path, rel, crate, rows, test_files):
    src = open(path, encoding="utf-8", errors="replace").read()
    toks = lex(src)
    stack = []
    pending_test = False
    skip_depth = None  # stack depth at which a test item's body began
    test_mods = []
    i = 0
    attr_text = None
    while i < len(toks):
        kind, val, line = toks[i]
        prev = toks[i - 1] if i else ("", "", 0)
        prev2 = toks[i - 2] if i > 1 else ("", "", 0)
        if kind == "punct" and val in "([{":
            caller, macro, attr = "", False, False
            if val == "[" and prev[1] == "#" or (val == "[" and prev[1] == "!" and prev2[1] == "#"):
                attr = True
                # gather the attribute's text
                depth, j, parts = 1, i + 1, []
                while j < len(toks) and depth:
                    if toks[j][1] in "([{" and toks[j][0] == "punct":
                        depth += 1
                    elif toks[j][1] in ")]}" and toks[j][0] == "punct":
                        depth -= 1
                    if depth:
                        parts.append(toks[j][1] if toks[j][0] != "str" else '"%s"' % toks[j][1])
                    j += 1
                attr_text = "".join(parts)
                if attr_text in ("test", "cfg(test)", "tokio::test") or attr_text.startswith("cfg(all(test"):
                    pending_test = True
                pm = re.match(r'path="(.+)"', attr_text)
                if pm and pending_test:
                    test_mods.append(("path", pm.group(1)))
            elif prev[0] == "id":
                caller = prev[1]
            elif prev[1] == "!" and prev2[0] == "id":
                caller, macro = prev2[1], True
            elif prev[1] == ">" or prev[1] == ")":
                caller = ""
            f = Frame(val, caller, macro, bool(attr or (stack and stack[-1].attr)), line)
            if val == "{" and pending_test and not attr:
                f.skip = True
                pending_test = False
            if stack and stack[-1].skip:
                f.skip = True
            stack.append(f)
            i += 1
            continue
        if kind == "punct" and val in ")]}":
            if stack:
                f = stack.pop()
                if f.concat and f.pieces and not f.skip:
                    text = "".join(f.pieces)
                    emit(rows, crate, rel, f.line, text, stack, test=False)
            i += 1
            continue
        if kind == "punct" and val == ";" and pending_test:
            # `#[cfg(test)] mod name;` names a file of tests
            if prev[0] == "id" and prev2[1] == "mod":
                test_mods.append(("mod", prev[1]))
            pending_test = False
        if kind == "punct" and val == "," and stack:
            stack[-1].arg += 1
        if kind == "id" and val in BRAND and i + 1 < len(toks) and toks[i + 1][1] == "!" \
                and stack and stack[-1].concat:
            stack[-1].pieces.append(BRAND[val])
        if kind == "str":
            in_test = bool(stack and stack[-1].skip)
            if stack and stack[-1].concat:
                stack[-1].pieces.append(val)
            elif prev == ("id", "extern", prev[2]):
                pass  # an ABI's name (`extern "Rust"`, cxx's bridge)
            elif not in_test and not (stack and stack[-1].attr and stack[-1].caller in ("path", "doc", "cfg", "cfg_attr", "allow", "deny", "serde", "derive", "test", "ignore", "should_panic")):
                emit(rows, crate, rel, line, val, stack, test=False)
        i += 1
    base = os.path.dirname(path)
    stem = os.path.splitext(os.path.basename(path))[0]
    for how, name in test_mods:
        if how == "path":
            test_files.add(os.path.normpath(os.path.join(base, name)))
        else:
            for cand in (os.path.join(base, name + ".rs"), os.path.join(base, name, "mod.rs"),
                         os.path.join(base, stem, name + ".rs"), os.path.join(base, stem, name, "mod.rs")):
                test_files.add(os.path.normpath(cand))


def emit(rows, crate, rel, line, text, stack, test):
    chain = []
    for f in reversed(stack[-3:]):
        name = f.caller + ("!" if f.macro else "")
        if f.attr and f.caller:
            name = "#[" + f.caller + "]"
        chain.append("%s:%d" % (name or f.opener, f.arg))
    rows.append([crate, rel, line, text, chain])


ID_RE = re.compile(r"^[A-Za-z0-9_.:\-/@#+*=<>]*$")
WORD_RE = re.compile(r"^[A-Z][a-z’']+$|^[A-Z]{2,5}$|^[A-Z][a-z]+(-[A-Za-z][a-z]+)+$")
SQL_RE = re.compile(r"^\s*(SELECT|INSERT|UPDATE|DELETE|CREATE|ALTER|PRAGMA|WITH|BEGIN|DROP|COMMIT|ROLLBACK)\b")


def kind_of(text, chain, crate):
    top = chain[0].split(":")[0] if chain else ""
    callers = [c.rsplit(":", 1)[0] for c in chain]
    if any(c.rstrip("!") in LOG_MACROS and c.endswith("!") for c in callers[:2]):
        return "log"
    if top.rstrip("!") in PANIC_MACROS or top in PANIC_METHODS:
        return "panic"
    if not re.search(r"[A-Za-z]", text):
        return "no-letters"
    # an address alone is data; a sentence that names one ("its address must
    # start https://") is text
    url = "://" in text and words(text) < 3
    # SQL's words are English's too ("to insert into it", "select the body",
    # "$6 a month"): SQL is read by what follows them
    sql = re.search(r"[=(,]\s*\$\d|::[a-z]+\b|\b(order by [a-z_.]+|group by [a-z_.]+|left join|inner join|on conflict|insert into [a-z_]+ *\(|delete from [a-z_]+|select \w+\.\w+|select (id|exists|count)\b)|^\{\} (where|join|order) [a-z_]+ *(=|\.|by\b)|^\s*(select [\w.,* ]+ from|update [a-z_]+ set|delete from) ", text)
    if SQL_RE.match(text) or text.lstrip().startswith(("<", "{\"", "#version", "@group", "struct ", "fn ")) \
            or url or "\n    " in text and ";" in text \
            or sql \
            or re.search(r"\n\s+[a-z_]+:", text) or text.count("\n") > 3:
        return "code-or-data"
    if top == "#[error]":
        return "error-attr"
    if len(chain) > 1 and chain[0].startswith("[:") and chain[1].startswith("cmd:3"):
        return "search-keyword"
    if chain and chain[0].startswith("cmd:1"):
        return "command-title"
    stripped = re.sub(r"\{[^{}]*\}", "X", text).strip()
    if " " not in stripped:
        if WORD_RE.match(stripped) or "…" in stripped:
            return "label-word"
        return "id-or-key"
    if re.fullmatch(r"[\w.\-/ ]+\.(rs|json|toml|png|svg|step|stp|dxf|pdf|wgsl|ttf)", text):
        return "id-or-key"
    return "text"


def words(text):
    t = re.sub(r"\{[^{}]*\}", "X", text)
    return len([w for w in re.split(r"\s+", t.strip()) if re.search(r"\w", w)])


def fragment(text):
    """A piece of a sentence: it starts in lower case or with a space or a
    placeholder's piece, ends in a space, or is placeholders more than words."""
    if not text.strip():
        return ""
    holes = len(re.findall(r"\{[^{}]*\}|%[sdf.0-9]+", text))
    t = re.sub(r"\{[^{}]*\}|%[sdf.0-9]+", "", text)
    real = len([w for w in t.split() if re.search(r"[A-Za-z]", w)])
    if text[0].isspace() or text[-1] == " " or text[0].islower() or text[0] in ",;:)" or (holes and holes >= real):
        return "yes"
    return ""


def area_of(crate, rel):
    if crate != "cad-ui":
        return crate
    name = os.path.basename(rel)
    for prefix, area in (("pdm", "imbrex (app)"), ("drawing", "drawings"),
                         ("sketch", "sketch"), ("assembly", "assemblies"),
                         ("settings", "settings"), ("feature", "features"),
                         ("app_script", "harness and scripts"),
                         ("free", "free mode"), ("sheet", "sheet metal"),
                         ("template", "templates"), ("extension", "extensions"),
                         ("show_me", "show me how"), ("algo", "algorithmic"),
                         ("start", "start page"), ("library", "library"),
                         ("configuration", "configurations"),
                         ("properties", "properties"), ("evaluate", "evaluate"),
                         ("display_state", "display states"), ("menus", "menus"),
                         ("command_bar", "command bar"), ("look", "materials"),
                         ("material", "materials"), ("import", "import"),
                         ("export", "export"), ("files", "files"),
                         ("recovery", "files"), ("busy", "busy and holds")):
        if name.startswith(prefix) or ("/" + prefix) in rel:
            return "ui: " + area
    return "ui: other"


UI_KEYS = {"label", "text", "title", "tip", "message", "placeholder", "note",
           "summary", "heading", "status", "hint", "caption", "description",
           "why", "help", "error", "unit_label", "empty"}


def scan_python(path, rel, rows):
    """Flow's strings a user reads: those given as a UI key (`"label": ...`,
    `label=...`) or raised as an error; the rest (logs, OpenFOAM's
    dictionaries, commands) are counted apart."""
    src = open(path, encoding="utf-8").read()
    toks = [t for t in tokenize.generate_tokens(io.StringIO(src).readline)
            if t.type not in (tokenize.COMMENT, tokenize.NL)]
    # join an f-string's pieces into one token
    joined, k = [], 0
    FS, FM, FE = (getattr(tokenize, n, -1) for n in ("FSTRING_START", "FSTRING_MIDDLE", "FSTRING_END"))
    while k < len(toks):
        t = toks[k]
        if t.type == FS:
            depth, parts, j = 1, [], k + 1
            while j < len(toks) and depth:
                u = toks[j]
                if u.type == FS:
                    depth += 1
                elif u.type == FE:
                    depth -= 1
                elif u.type == FM and depth == 1:
                    parts.append(u.string)
                elif depth == 1 and u.type == tokenize.OP and u.string == "{":
                    parts.append("{X}")
                j += 1
            joined.append(("str", "".join(parts), t.start[0]))
            k = j
            continue
        if t.type == tokenize.STRING:
            try:
                val = eval(t.string, {}, {})  # a literal: safe to evaluate
            except Exception:
                val = None
            joined.append(("str" if isinstance(val, str) else "x", val, t.start[0]))
        else:
            joined.append((tokenize.tok_name[t.type], t.string, t.start[0]))
        k += 1
    for k, (kind, val, line) in enumerate(joined):
        if kind != "str" or not val:
            continue
        p1 = joined[k - 1] if k else ("", "", 0)
        p2 = joined[k - 2] if k > 1 else ("", "", 0)
        p3 = joined[k - 3] if k > 2 else ("", "", 0)
        nxt = joined[k + 1] if k + 1 < len(joined) else ("", "", 0)
        if p1[0] in ("NEWLINE", "INDENT", "DEDENT", "") and nxt[0] in ("NEWLINE", "ENDMARKER"):
            continue  # a docstring
        ui = (p1[1] == ":" and p2[0] == "str" and p2[1] in UI_KEYS) \
            or (p1[1] == "=" and p2[0] == "NAME" and p2[1] in UI_KEYS) \
            or (p1[1] == "(" and p2[0] == "NAME" and p2[1].endswith("Error") and p3[1] == "raise")
        rows.append(["flow (extension)", rel, line, val, ["py-ui:0" if ui else "py:0"]])


def main():
    repo, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    rows, test_files = [], set()
    files = []
    for crate in sorted(e.name for e in os.scandir(os.path.join(repo, "crates")) if e.is_dir()):
        if crate in SKIP_CRATES:
            continue
        srcdir = os.path.join(repo, "crates", crate, "src")
        for root, dirs, names in os.walk(srcdir):
            dirs[:] = [d for d in dirs if d not in ("tests", "testdata")]
            for nm in names:
                if nm.endswith(".rs"):
                    files.append((crate, os.path.join(root, nm)))
    per_file = {}
    for crate, p in files:
        r = []
        scan_rust(p, os.path.relpath(p, repo), crate, r, test_files)
        per_file[p] = r
    for crate, p in files:
        base = os.path.basename(p)
        if os.path.normpath(p) in test_files or base in ("tests.rs",) or base.endswith("_tests.rs") \
                or "/tests/" in p:
            continue
        rows.extend(per_file[p])
    for root, dirs, names in os.walk(os.path.join(repo, "extensions", "flow")):
        dirs[:] = [d for d in dirs if d not in ("tests", "__pycache__", "replay")]
        for nm in names:
            if nm.endswith(".py") and not nm.startswith("test"):
                p = os.path.join(root, nm)
                scan_python(p, os.path.relpath(p, repo), rows)

    table = []
    for crate, rel, line, text, chain in rows:
        aud = "extension" if crate.startswith("flow") else AUDIENCE.get(crate, "other")
        if "/app_script" in rel or rel.endswith("cad-tools/src/script.rs"):
            aud = "terminal"
        if rel.endswith(("conformance.rs", "harness.rs", "cad-ui/src/film.rs", "cad-gcs/src/feel.rs")) or "/harness" in rel or "/debug" in rel:
            aud = "dev"
        if crate == "cad-kernel":
            base = os.path.basename(rel)
            aud = "document names" if base.startswith("showcase") else "mock" if base.startswith("mock") else "app"
        if crate.startswith("flow"):
            k = kind_of(text, [], crate) if chain[0].startswith("py-ui") else "py-other"
        else:
            k = kind_of(text, chain, crate)
        table.append((aud, area_of(crate, rel), crate, rel, line, k, " < ".join(chain),
                      words(text), fragment(text), text.replace("\t", " ").replace("\n", "⏎")))
    with open(os.path.join(out, "inventory.tsv"), "w") as f:
        f.write("audience\tarea\tcrate\tfile\tline\tkind\tpassed to\twords\tfragment\ttext\n")
        for row in table:
            f.write("\t".join(str(x) for x in row) + "\n")

    def count(filt):
        return sum(1 for r in table if filt(r))

    lines = []
    reads = lambda r: r[5] in ("text", "label-word", "error-attr", "command-title")
    lines.append("literals scanned: %d" % len(table))
    for aud in ("app", "engine", "imbrex", "extension", "terminal", "mock", "document names", "dev", "other"):
        lines.append("\n== %s" % aud)
        for k in ("command-title", "search-keyword", "text", "error-attr", "label-word", "log", "panic", "id-or-key", "code-or-data", "no-letters", "py-other"):
            sub = [r for r in table if r[0] == aud and r[5] == k]
            if sub:
                long = sum(1 for r in sub if r[7] >= 4)
                distinct = len({r[9] for r in sub})
                lines.append("  %-13s %6d  (%d distinct; %d of 4+ words)" % (k, len(sub), distinct, long))
    lines.append("\n== read by a user (text, error-attr, label-word), by area")
    areas = {}
    for r in table:
        if reads(r) and r[0] in ("app", "engine", "imbrex", "extension"):
            a = areas.setdefault((r[0], r[1]), [0, 0])
            a[0] += 1
            a[1] += r[7] >= 4
    for (aud, area), (n, long) in sorted(areas.items(), key=lambda x: -x[1][0]):
        lines.append("  %-9s %-28s %6d  (%d of 4+ words)" % (aud, area, n, long))
    open(os.path.join(out, "summary.txt"), "w").write("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
