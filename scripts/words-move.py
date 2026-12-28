#!/usr/bin/env python3
"""Moves the text a user reads out of Rust source and into cad-words'
catalogue, unchanged. Standard library only.

    python3 -I scripts/words-move.py [--dry] [--text] [--manifest FILE] PATH...

PATH is a crate's folder (crates/cad-ui) or a source file. Each literal
the inventory (scripts/words-inventory.py) calls a text, a label or an error's
message, outside test code, comparisons, patterns and keys, becomes a message
in locales/en-GB/<crate>/<file>.ftl and the code asks for it:

    "Not built yet"              ->  words::NOT_BUILT_YET.text()
    format!("{title} is gone")   ->  words::title_is_gone(&title).to_string()
    #[error("{0} is gone")]      ->  #[error("{}", words::is_gone(.0))]
    const X: &str = "Text";      ->  const X: &str = words::TEXT;  (its type by hand)

with `use cad_words::<crate>::<file> as words;` at the top. The English
reads as it did: the manifest lists each message's id and the English the code
made, which a program renders from the catalogue and compares. Run again after
a merge: text already moved is not found again, and a message the file's .ftl
has with the same English is used again.

What it leaves is listed with why (--skipped FILE): a key or a comparison, a
pattern, a name with a number, a value with its unit, a macro of the crate's
own, a format it cannot read. scripts/words-keep.tsv lists what it must leave
though it reads as text (a name kept in a file, a keychain item's, an undo
step's matched by name) and what it must move though it reads as a name.

With --text a moved sentence stays the catalogue's where it is written:
`words::NOT_BUILT_YET` (a `Msg`) and `words::title_is_gone(&title)` (a
`Text`), never rendered with `.text()` or `.to_string()`. For code that
sends what it says to a process that draws it (the engine): cargo check then
names each place it would have been rendered, which keeps a `Text` there, or
`.english()` for a log, a file or a fingerprint.

Run it until a --dry run finds nothing: a literal inside a format's arguments
is moved on the next run. Then cargo check names what it could not type: a
constant becomes a `Msg` (`const X: Msg = words::X;`), and a function returning
`&str` is given `.text()`.
"""
import importlib.util
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOCALES = os.path.join(ROOT, "crates", "cad-words", "locales", "en-GB")

spec = importlib.util.spec_from_file_location("inventory", os.path.join(ROOT, "scripts", "words-inventory.py"))
inv = importlib.util.module_from_spec(spec)
spec.loader.exec_module(inv)

# A crate's folder in the catalogue.
AREA = {
    "cad-ui": "ui", "cad-app": "app-main", "cad-commands": "commands-crate",
    "cad-tools": "tools", "cad-sketch": "sketch", "cad-drawing": "drawing",
    "cad-core": "core", "cad-model": "model", "cad-render": "render",
    "cad-theme": "theme", "cad-extension": "extension",
    "pdm-client": "pdm-client", "pdm-link": "pdm-link",
    "cad-kernel": "kernel", "cad-engine": "engine", "cad-features": "features",
    "cad-gcs": "gcs", "velarium": "velarium", "cad-topo": "topo",
    "cad-files": "files", "cad-protocol": "protocol", "cad-occt": "occt",
    "cad-algo": "algo", "pdm-server": "pdm-server",
    "pdm-cloud": "pdm-cloud", "pdm-protocol": "pdm-protocol",
}
MOVED_KINDS = {"text", "label-word", "error-attr"}
# Files whose text is not the app's to translate, by crate, and why: the
# Terminal's answers and help stay English, the
# harness is for agents, font names and the presets' products are names.
SKIP_FILES = {
    "cad-ui": [
        ("app_script.rs", "the Terminal's answers"),
        ("app_script/", "the Terminal's answers"),
        ("harness.rs", "the harness"),
        ("harness_pdm.rs", "the harness"),
        ("assets.rs", "font names"),
        ("key_presets.rs", "the presets' products' names"),
    ],
}
BRAND_CONSTS = {"APP": "-app", "APPS": "-apps", "PDM": "-pdm", "LINK": "-link"}
BRAND_MACROS = {"app": "-app", "apps": "-apps", "pdm": "-pdm", "link": "-link"}
FORMAT_MACROS = {"format": 0, "format_args": 0, "write": 1, "writeln": 1}
# a literal passed to these is a key or a comparison, never shown
KEY_CALLS = {
    "starts_with", "ends_with", "contains", "strip_prefix", "strip_suffix", "split",
    "split_once", "rsplit_once", "rsplit", "splitn", "replace", "replacen", "find", "rfind",
    "eq", "eq_ignore_ascii_case", "get", "get_mut", "insert", "remove",
    "contains_key", "matches", "trim_start_matches", "trim_end_matches", "parse",
    "from_str", "position", "pointer", "pointer_mut", "env", "var", "join", "with_extension",
    "set_extension", "file_name", "extension", "Path", "PathBuf", "ObjectName", "ElementName",
    "CommandId", "Key", "key", "id", "json", "cfg", "include_str", "include_bytes",
    "stringify", "matches", "assert", "assert_eq", "assert_ne", "debug_assert", "column",
    "select", "execute", "query", "query_row", "prepare", "arg", "args",
    "command", "Command", "new_command", "set_var", "remove_var",
    # a name the app gives something it keeps: names stay English
    "unique", "free_name", "unique_name", "next_name", "pdm_rename",
}
# a call by its path, whose arguments are keys: what an id is hashed from,
# what the naming of a shape's elements is seeded with
KEY_PATHS = {("IdHasher", "new"), ("cad_topo", "name"), ("named", "name")}
# a literal passed to these is a key unless it is words: a piece of a
# sentence pushed onto one (" so far"), a menu's entry, a table's header
# (`join` stays a key: a path's "Application Support" is a folder)
WEAK_KEY_CALLS = {"push_str", "entry", "header"}


def words_in(text):
    """Whether `text` reads as words: two of them, or one word that is not a
    unit: a menu's entry ("Open", "Rename…"), a table's header ("Item"), a
    piece pushed onto a sentence beside a value ("; {} found", " · {} left",
    " in {}")."""
    t = re.sub(r"\{[^{}]*\}", " ", text)
    if re.search(r"[A-Za-z][a-z’']* +[A-Za-z]", t):
        return True
    return any(w == "in" or w.lower() not in UNIT_WORDS
               for w in re.findall(r"[A-Za-z][a-z’']+", t))


UNIT_WORDS = {"mm", "cm", "m", "in", "deg", "kg", "g", "s", "ms", "gb", "mb", "kb", "px",
              "pt", "rad", "x", "fps", "kgm", "mm²", "mm³", "cm³", "g/cm³", "kg/m³", "%",
              "min", "h", "b", "tb", "µs", "ns", "hz", "n", "pa", "mpa", "gpa", "k", "°c"}
KEYWORDS = {"as", "async", "await", "box", "break", "const", "continue", "crate", "do", "dyn",
            "else", "enum", "extern", "false", "fn", "for", "gen", "if", "impl", "in", "let",
            "loop", "match", "mod", "move", "mut", "priv", "pub", "ref", "return", "static",
            "struct", "super", "trait", "true", "try", "type", "unsafe", "use", "where", "while",
            "yield", "self", "Self"}


# ------------------------------------------------------------------ lexing

class Tok:
    __slots__ = ("kind", "val", "start", "end", "line", "raw")

    def __init__(self, kind, val, start, end, line, raw=False):
        self.kind, self.val, self.start, self.end, self.line, self.raw = kind, val, start, end, line, raw

    def __repr__(self):
        return "%s(%r)" % (self.kind, self.val)


PUNCT2 = ("::", "=>", "==", "!=", "->", "<=", ">=", "&&", "||", "..", "+=", "-=", "*=", "/=")


def lex(src):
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
            out.append(Tok("bstr" if m.group(1) else "str", text, i, end + 1 + len(hashes), line, raw=True))
            line += text.count("\n")
            i = end + 1 + len(hashes)
            continue
        if c == '"' or (c in "bc" and i + 1 < n and src[i + 1] == '"'
                        and not (i > 0 and (src[i - 1].isalnum() or src[i - 1] == "_"))):
            kind = "bstr" if c != '"' else "str"
            begin = i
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
                        buf.append(chr(int(src[j + 3:k], 16)))
                        j = k + 1
                        continue
                    if e == "x":
                        buf.append(chr(int(src[j + 2:j + 4], 16)))
                        j += 4
                        continue
                    buf.append({"n": "\n", "t": "\t", "r": "\r", "0": "\0"}.get(e, e))
                    j += 2
                    continue
                if src[j] == "\n":
                    line += 1
                buf.append(src[j])
                j += 1
            out.append(Tok(kind, "".join(buf), begin, j + 1, start_line))
            i = j + 1
            continue
        if c == "'":
            if src.startswith("\\", i + 1):
                j = src.find("'", i + 3)
                out.append(Tok("char", src[i:j + 1], i, j + 1, line))
                i = j + 1
                continue
            if i + 2 < n and src[i + 2] == "'":
                out.append(Tok("char", src[i:i + 3], i, i + 3, line))
                i += 3
                continue
            m = re.match(r"'[A-Za-z_]\w*", src[i:i + 80])
            if m:
                out.append(Tok("life", m.group(0), i, i + m.end(), line))
                i += m.end()
                continue
            j = src.find("'", i + 1)
            out.append(Tok("char", src[i:j + 1], i, j + 1, line))
            i = j + 1
            continue
        if c.isalpha() or c == "_":
            m = re.match(r"[A-Za-z_]\w*", src[i:i + 200])
            out.append(Tok("id", m.group(0), i, i + m.end(), line))
            i += m.end()
            continue
        if c.isdigit():
            m = re.match(r"[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?[A-Za-z0-9_]*", src[i:i + 100])
            out.append(Tok("num", m.group(0), i, i + m.end(), line))
            i += m.end()
            continue
        two = src[i:i + 2]
        if two in PUNCT2:
            out.append(Tok("punct", two, i, i + 2, line))
            i += 2
            continue
        out.append(Tok("punct", c, i, i + 1, line))
        i += 1
    return out


# ------------------------------------------------------------- the frames

class Frame:
    def __init__(self, opener, at, caller, macro, attr, skip, mod, fn, impl=None):
        self.opener, self.at, self.caller, self.macro, self.attr = opener, at, caller, macro, attr
        self.skip, self.mod, self.fn, self.impl = skip, mod, fn, impl
        self.arg = 0
        self.close = None
        self.args = [[]]  # token indices of each top-level argument


def frames_of(toks):
    """For each token index, the stack of frames it is in; and for each
    frame, its tokens split into arguments. Returns (stack_at, frames)."""
    stack, stack_at, frames = [], [None] * len(toks), []
    pending_test = False
    pending_fn = None
    pending_impl = None
    # an impl of Debug: what it writes is for developers, never moved
    pending_debug = False
    for i, t in enumerate(toks):
        if t.kind == "id" and t.val == "impl" and (i == 0 or toks[i - 1].val in ("}", ";", "]", "{", "unsafe", "pub")):
            ids, angle, j = [], 0, i + 1
            while j < len(toks) and not (angle == 0 and toks[j].val in ("{", ";")):
                v = toks[j].val
                if v == "<":
                    angle += 1
                elif v == ">":
                    angle -= 1
                elif angle == 0 and toks[j].kind == "id":
                    ids.append(v)
                j += 1
            if "for" in ids and ids.index("for") + 1 < len(ids):
                pending_impl = ids[ids.index("for") + 1]
                pending_debug = ids.index("for") > 0 and ids[ids.index("for") - 1] == "Debug"
            elif ids:
                pending_impl = [x for x in ids if x not in ("dyn", "crate", "super", "self")][-1] if "::" in [toks[k].val for k in range(i, j)] else ids[0]
        prev = toks[i - 1] if i else None
        prev2 = toks[i - 2] if i > 1 else None
        if t.kind == "id" and t.val == "fn" and i + 1 < len(toks) and toks[i + 1].kind == "id":
            pending_fn = toks[i + 1].val
        if t.kind == "punct" and t.val in "([{":
            caller, macro, attr = "", False, False
            if t.val == "[" and prev is not None and (prev.val == "#" or (prev.val == "!" and prev2 is not None and prev2.val == "#")):
                attr = True
                j, depth, parts = i + 1, 1, []
                while j < len(toks) and depth:
                    if toks[j].kind == "punct" and toks[j].val in "([{":
                        depth += 1
                    elif toks[j].kind == "punct" and toks[j].val in ")]}":
                        depth -= 1
                    if depth:
                        parts.append(toks[j].val if toks[j].kind != "str" else '"%s"' % toks[j].val)
                    j += 1
                text = "".join(parts)
                if text in ("test", "cfg(test)", "tokio::test") or text.startswith("cfg(all(test"):
                    pending_test = True
            elif prev is not None and prev.kind == "id":
                caller = prev.val
            elif prev is not None and prev.val == "!" and prev2 is not None and prev2.kind == "id":
                caller, macro = prev2.val, True
            skip = bool(stack and stack[-1].skip)
            if t.val == "{" and pending_test and not attr:
                skip = True
                pending_test = False
            mod = bool(stack and stack[-1].mod)
            if t.val == "{" and prev2 is not None and prev2.val == "mod" and prev is not None and prev.kind == "id":
                mod = True
            if macro and caller == "macro_rules":
                skip = True
            fn = stack[-1].fn if stack else None
            impl = stack[-1].impl if stack else None
            if t.val == "{" and pending_impl and not pending_fn:
                impl, pending_impl = pending_impl, None
                skip = skip or pending_debug
                pending_debug = False
            if t.val == "{" and pending_fn:
                fn, pending_fn = pending_fn, None
            f = Frame(t.val, i, caller, macro, attr or bool(stack and stack[-1].attr), skip, mod, fn, impl)
            stack_at[i] = list(stack)
            if stack:
                stack[-1].args[-1].append(i)
            stack.append(f)
            frames.append(f)
            continue
        if t.kind == "punct" and t.val in ")]}":
            if stack:
                f = stack.pop()
                f.close = i
            stack_at[i] = list(stack)
            if stack:
                stack[-1].args[-1].append(i)
            continue
        if t.kind == "punct" and t.val == ";" and pending_test and prev is not None and prev.kind == "id" and prev2 is not None and prev2.val == "mod":
            pending_test = False
        stack_at[i] = list(stack)
        if stack:
            if t.kind == "punct" and t.val == ",":
                stack[-1].arg += 1
                stack[-1].args.append([])
            else:
                stack[-1].args[-1].append(i)
    return stack_at, frames


def chain_of(stack):
    chain = []
    for f in reversed(stack[-3:]):
        name = f.caller + ("!" if f.macro else "")
        if f.attr and f.caller:
            name = "#[" + f.caller + "]"
        chain.append("%s:%d" % (name or f.opener, f.arg))
    return chain


def const_items(toks):
    """Token index ranges [eq, semi) of const and static items' values."""
    out = []
    depth = 0
    i = 0
    while i < len(toks):
        t = toks[i]
        if t.kind == "punct" and t.val in "([{":
            depth += 1
        elif t.kind == "punct" and t.val in ")]}":
            depth -= 1
        elif t.kind == "id" and t.val in ("const", "static") and i + 2 < len(toks):
            j = i + 1
            if toks[j].val == "mut":
                j += 1
            if toks[j].kind == "id" and toks[j].val != "fn" and toks[j + 1].val == ":":
                # its value: from = to the ; at this depth
                d, k = 0, j
                eq = None
                while k < len(toks):
                    v = toks[k]
                    if v.kind == "punct" and v.val in "([{":
                        d += 1
                    elif v.kind == "punct" and v.val in ")]}":
                        d -= 1
                    elif d == 0 and v.val == "=" and eq is None:
                        eq = k
                    elif d == 0 and v.val == ";":
                        break
                    k += 1
                if eq is not None:
                    out.append((eq, k, toks[j].val))
                i = k
                continue
        i += 1
    return out


# --------------------------------------------------- format strings, Fluent

def parse_format(s):
    """Rust format string -> list of ('text', str) | ('hole', name_or_index_or_None, spec)."""
    out, buf, i, n = [], [], 0, len(s)
    while i < n:
        c = s[i]
        if c == "{":
            if s.startswith("{{", i):
                buf.append("{")
                i += 2
                continue
            j = s.find("}", i)
            if j < 0:
                raise ValueError("unclosed {")
            inner = s[i + 1:j]
            if buf:
                out.append(("text", "".join(buf)))
                buf = []
            name, _, fmt_spec = inner.partition(":")
            name = name.strip()
            out.append(("hole", name, fmt_spec))
            i = j + 1
            continue
        if c == "}":
            if s.startswith("}}", i):
                buf.append("}")
                i += 2
                continue
            raise ValueError("lone }")
        buf.append(c)
        i += 1
    if buf:
        out.append(("text", "".join(buf)))
    return out


def fluent_text(t):
    t = t.replace("{", '\0LB\0').replace("}", '\0RB\0')
    t = t.replace('\0LB\0', '{"{"}').replace('\0RB\0', '{"}"}')
    t = t.replace("\n", '{"\\u000A"}').replace("\t", '{"\\u0009"}').replace("\r", '{"\\u000D"}')
    # a product's name typed in the code is the brand's term in the catalogue
    for name, term in ((BRAND_VALUES["-link"], "-link"), (BRAND_VALUES["-apps"], "-apps"),
                       (BRAND_VALUES["-app"], "-app"), (BRAND_VALUES["-pdm"], "-pdm")):
        t = t.replace(name, "\0%s\0" % term)
    t = re.sub("\0(-[a-z]+)\0", r"{ \1 }", t)
    return t


def fluent_pattern(parts):
    """parts: ('text', s) | ('var', name) | ('term', name) -> one-line Fluent value."""
    out = []
    for k, v in parts:
        if k == "text":
            out.append(fluent_text(v))
        elif k == "var":
            out.append("{ $%s }" % v)
        else:
            out.append("{ %s }" % v)
    s = "".join(out)
    # leading and trailing blanks are dropped by Fluent: keep them as literals
    m = re.match(r"^[ ]+", s)
    if m:
        s = '{"%s"}' % m.group(0) + s[m.end():]
    m = re.search(r"[ ]+$", s)
    if m:
        s = s[:m.start()] + '{"%s"}' % m.group(0)
    if s[:1] in ("[", "*", "."):
        s = '{"%s"}' % s[0] + s[1:]
    return s


def english_of(parts, brand):
    out = []
    for k, v in parts:
        if k == "text":
            out.append(v)
        elif k == "var":
            out.append("⟨%s⟩" % v)
        else:
            out.append(brand[v])
    return "".join(out)


def slug(text, limit=6):
    t = re.sub(r"\{[^{}]*\}", " ", text)
    t = t.replace("’", "").replace("'", "")
    words = re.findall(r"[A-Za-z0-9]+", t)
    words = [w.lower() for w in words][:limit]
    s = "-".join(words)
    while len(s) > 48 and "-" in s:
        s = s.rsplit("-", 1)[0]
    return s or "text"


def var_name(expr, taken):
    e = expr.strip()
    e = re.sub(r"^[&*]+", "", e)
    for suffix in (".display()", ".to_string()", ".to_owned()", ".clone()", ".as_str()",
                   ".as_ref()", ".trim()", ".unwrap()", ".unwrap_or_default()", ".as_deref()",
                   ".to_lowercase()", ".to_uppercase()", ".len()"):
        if e.endswith(suffix) and suffix != ".len()":
            e = e[: -len(suffix)]
    count = expr.strip().endswith(".len()")
    ids = re.findall(r"[A-Za-z_][A-Za-z0-9_]*", e)
    # a path's crate, super and self name nothing: `crate::MOST` is most
    ids = [x for x in ids if x not in ("crate", "super", "self", "Self")] or ids
    ids = [x for x in ids if x not in ("self", "s", "d", "e", "t", "r", "it", "x", "v", "f")
           and not x[0].isupper()] or ids
    name = "count" if count else (ids[-1] if ids else "value")
    name = name.lstrip("_").lower() or "value"
    if name in ("len",):
        name = "count"
    if not re.match(r"[a-z]", name):
        name = "value"
    base, k = name, 2
    while name in taken:
        name = "%s%d" % (base, k)
        k += 1
    return name


def simple_expr(e):
    return re.fullmatch(r"[A-Za-z_][\w]*(\.[A-Za-z_][\w]*(\([^()]*\))?|\.\d+)*(\([^()]*\))?", e.strip()) is not None


# ------------------------------------------------------------ catalogue file

class Ftl:
    def __init__(self, area, stem, rel):
        self.path = os.path.join(LOCALES, area, stem + ".ftl")
        self.prefix = "%s-%s-" % (area, stem)
        self.rel = rel
        self.messages = {}  # id -> (value, comment)
        self.order = []
        self.by_value = {}
        if os.path.exists(self.path):
            comment = []
            last = None
            for line in open(self.path, encoding="utf-8").read().split("\n"):
                # a value of several lines (a plural's variants): its lines
                # after the first are indented, or close it with "}"
                if last is not None and (line.startswith(" ") or line.startswith("}")):
                    value, c = self.messages[last]
                    self.messages[last] = (value + "\n" + line, c)
                    continue
                last = None
                if line.startswith("# "):
                    comment.append(line[2:])
                elif re.match(r"^[a-zA-Z][\w-]* = ", line):
                    mid, value = line.split(" = ", 1)
                    self.messages[mid] = (value, " ".join(comment))
                    self.order.append(mid)
                    last = mid
                    comment = []
                elif not line.startswith("#"):
                    comment = []
            for mid in self.order:
                self.by_value.setdefault(self.messages[mid][0], mid)

    def add(self, text_slug, value, comment):
        if value in self.by_value:
            return self.by_value[value], False
        base = self.prefix + text_slug
        mid, k = base, 2
        while mid in self.messages:
            mid = "%s-%d" % (base, k)
            k += 1
        self.messages[mid] = (value, comment)
        self.order.append(mid)
        self.by_value[value] = mid
        return mid, True

    def write(self):
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        lines = ["### Text of %s, moved unchanged. Each message's" % self.rel,
                 "### comment names the function it is in and what it is passed to.", ""]
        for mid in self.order:
            value, comment = self.messages[mid]
            if comment:
                lines.append("# " + comment)
            lines.append("%s = %s" % (mid, value))
        open(self.path, "w", encoding="utf-8").write("\n".join(lines) + "\n")


def rust_const(mid, prefix):
    r = mid[len(prefix):].replace("-", "_")
    if r[:1].isdigit():
        r = "_" + r
    return r.upper()


def rust_fn(mid, prefix):
    r = mid[len(prefix):].replace("-", "_").lower()
    if r[:1].isdigit():
        r = "_" + r
    if r in KEYWORDS:
        r = "r#" + r
    return r


# ------------------------------------------------------------------ moving

def crate_of(path):
    rel = os.path.relpath(path, ROOT)
    parts = rel.split(os.sep)
    if parts[0] == "crates":
        return parts[1], os.sep.join(parts[3:]) if parts[2] == "src" else None
    return None, None


def stem_of(src_rel):
    p = src_rel[:-3] if src_rel.endswith(".rs") else src_rel
    parts = p.split("/")
    if parts[-1] == "mod" and len(parts) > 1:
        parts = parts[:-1]
    return "-".join(parts).replace("_", "-")


def value_with_unit(text):
    """A value and its unit ("{secs} s", "{} min {x} s", "{:.1}k", "{} MB"):
    each word a unit as its symbol is written, after a number or a
    placeholder, "in" never before one.
    "{kind} in {v}" and "In {n}" are words, and "{org}'s" and "{what}s" are
    English's possessive and plural, not seconds."""
    found = False
    hole = "\x00"
    t = re.sub(r"\{[^{}]*\}", hole, text)
    for m in re.finditer(r"[^\W\d_]+[²³]?|%", t):
        w = m.group(0)
        before = t[:m.start()].rstrip(" ")
        after = t[m.end():].lstrip(" ")
        # in lower case, or all capitals as a byte's are (KB, MB, GB)
        if w.lower() not in UNIT_WORDS or (w != w.lower() and not w.isupper() and w not in ("kB", "Hz", "Pa", "MPa", "GPa", "°C")):
            return False
        if not before or not (before[-1].isdigit() or before[-1] in hole + ".)"):
            return False
        # "{kind} in {v}": a preposition; "{} min {x} s": two values
        if t[m.start() - 1:m.start()] in ("'", "’") or (w == "in" and after.startswith(hole)):
            return False
        if w == "s" and t[m.start() - 1:m.start()] == hole:
            return False
        found = True
    return found


def skip_reason(text, toks, i, stack, kind):
    t = toks[i]
    nxt = toks[i + 1] if i + 1 < len(toks) else None
    prv = toks[i - 1] if i else None
    if kind not in MOVED_KINDS:
        return kind
    if t.kind != "str":
        return "bytes"
    if prv is not None and prv.val == "extern":
        return "an ABI's name"
    if nxt is not None and nxt.val in ("==", "!=", "=>", "|"):
        return "comparison or pattern"
    if prv is not None and prv.val in ("==", "!="):
        return "comparison"
    if prv is not None and prv.val == "|" and nxt is not None and nxt.val in ("if", "=>", "|"):
        return "pattern"
    # inside a tuple or a variant's pattern: `(_, "Radius") =>`, `Some("x") |`
    for f in reversed(stack[-3:]):
        if f.opener in "([" and f.close is not None and f.close + 1 < len(toks) and \
                toks[f.close + 1].val in ("=>", "|", "if"):
            return "pattern"
        if f.opener == "{":
            break
    if stack:
        top = stack[-1]
        if top.caller in KEY_CALLS:
            return "key (%s)" % top.caller
        if top.at >= 3 and toks[top.at - 2].val == "::" and \
                (toks[top.at - 3].val, top.caller) in KEY_PATHS:
            return "key (%s::%s)" % (toks[top.at - 3].val, top.caller)
        if top.caller in WEAK_KEY_CALLS and not words_in(text):
            return "key (%s)" % top.caller
        if top.macro and top.caller not in FORMAT_MACROS and top.caller not in ("vec", "concat"):
            return "macro %s!" % top.caller
        if top.attr and top.caller != "error":
            return "attribute"
    if re.search(r"(^|\s)--?[a-z][\w-]*(\s|$)", text) and not re.search(r"[A-Z][a-z]+ [a-z]+ [a-z]+", text):
        return "a command line"
    if value_with_unit(text):
        return "a value with its unit"
    if "{" in text and not re.search(r"\s", re.sub(r"\{[^{}]*\}", "", text)) and re.search(r"\{[^{}]*\}", text):
        if not re.search(r"\s", text):
            return "a name or key with a value in it"
    return None


class Mover:
    def __init__(self, dry):
        self.dry = dry
        self.manifest = []
        self.skipped = []
        self.files_changed = 0

    def move_file(self, path):
        crate, src_rel = crate_of(path)
        if crate not in AREA or src_rel is None:
            return
        for name, _why in SKIP_FILES.get(crate, []):
            if src_rel == name or (name.endswith("/") and src_rel.startswith(name)):
                return
        area = AREA[crate]
        stem = stem_of(src_rel)
        module = "cad_words::%s::%s" % (area.replace("-", "_"), stem.replace("-", "_"))
        src = open(path, encoding="utf-8").read()
        toks = lex(src)
        stack_at, frames = frames_of(toks)
        consts = const_items(toks)

        def in_const(i):
            return any(a < i < b for a, b, _ in consts)

        ftl = Ftl(area, stem, "crates/%s/src/%s" % (crate, src_rel))
        edits = []
        used_alias = False
        done_frames = set()
        rel = os.path.relpath(path, ROOT)

        def where(stack):
            fn = stack[-1].fn if stack else None
            chain = chain_of(stack)
            to = chain[0].split(":")[0] if chain else ""
            bits = []
            if fn:
                bits.append("in %s" % fn)
            if to and to not in ("(", "[", "{"):
                bits.append("passed to %s" % to)
            return ", ".join(bits)

        for i, t in enumerate(toks):
            if t.kind not in ("str", "bstr"):
                continue
            stack = stack_at[i] or []
            if any(f.skip for f in stack):
                continue
            cname = next((name for a, b, name in consts if a < i < b), None)
            why_kept = kept_by_rule(crate, src_rel, stack, cname)
            if why_kept:
                self.skip(rel, t, "kept: " + why_kept)
                continue
            top = stack[-1] if stack else None
            # a format string: the whole macro call
            if top is not None and top.macro and top.caller in FORMAT_MACROS and \
                    top.args and len(top.args) > FORMAT_MACROS[top.caller] and \
                    top.args[FORMAT_MACROS[top.caller]][:1] == [i] and len(top.args[FORMAT_MACROS[top.caller]]) == 1:
                kind = inv.kind_of(t.val, chain_of(stack), crate)
                why = skip_reason(t.val, toks, i, stack[:-1], kind) if kind in MOVED_KINDS else kind
                if forced(crate, src_rel, t.val):
                    why = None
                if kept_text(crate, src_rel, t.val):
                    why = "kept by its row"
                if why:
                    self.skip(rel, t, why)
                    continue
                r = self.format_call(src, toks, top, t, ftl, stack[:-1], where(stack[:-1]), rel)
                if r is None:
                    continue
                edits.append(r)
                used_alias = used_alias or not any(f.mod for f in stack)
                continue
            # an error's message
            if top is not None and top.attr and top.caller == "error":
                kind = "error-attr"
                if top.args[0] != [i]:
                    continue
                r = self.error_attr(src, toks, top, t, ftl, rel, stack)
                if r is not None:
                    edits.append(r)
                    used_alias = True
                continue
            # concat! of literals and the products' names
            if top is not None and top.macro and top.caller == "concat":
                if id(top) in done_frames:
                    continue
                done_frames.add(id(top))
                r = self.concat_call(src, toks, top, ftl, stack[:-1], in_const(i), rel)
                if r is not None:
                    edits.append(r)
                    used_alias = used_alias or not any(f.mod for f in stack)
                continue
            kind = inv.kind_of(t.val, chain_of(stack), crate)
            why = skip_reason(t.val, toks, i, stack, kind)
            if forced(crate, src_rel, t.val) or text_arg(stack, i, t.val, crate):
                why = None
            if kept_text(crate, src_rel, t.val):
                why = "kept by its row"
            if why:
                if kind in MOVED_KINDS:
                    self.skip(rel, t, why)
                elif self.dry:
                    self.skip(rel, t, "%s (in %s)" % (kind, stack[-1].caller if stack else ""))
                continue
            value = fluent_pattern([("text", t.val)])
            mid, _ = ftl.add(slug(t.val), value, where(stack))
            name = rust_const(mid, ftl.prefix)
            full = any(f.mod for f in stack)
            path_ = (module if full else "words") + "::" + name
            used_alias = used_alias or not full
            const = in_const(i)
            new = path_ if const or TEXT else path_ + ".text()"
            end = t.end
            # --text: `"x".to_owned()` is a Text of its own, never a copy rendered
            if TEXT and not const and i + 4 < len(toks) and toks[i + 1].val == "." and \
                    toks[i + 2].val in ("to_owned", "to_string") and toks[i + 3].val == "(" and \
                    toks[i + 4].val == ")":
                new, end = "cad_words::Text::from(%s)" % path_, toks[i + 4].end
            edits.append((t.start, end, new))
            self.manifest.append((rel, t.line, mid, "const" if const else "plain", t.val, t.val,
                                  stack[-1].fn if stack else ""))
        if not edits:
            return
        edits.sort()
        # drop edits inside another (a literal inside a format call already moved)
        kept = []
        for e in edits:
            if kept and e[0] < kept[-1][1]:
                continue
            kept.append(e)
        out = src
        for a, b, new in reversed(kept):
            out = out[:a] + new + out[b:]
        if used_alias and ("use %s as words;" % module) not in out:
            out = add_use(out, "use %s as words;" % module)
        if not self.dry:
            open(path, "w", encoding="utf-8").write(out)
            ftl.write()
        self.files_changed += 1

    def skip(self, rel, t, why):
        self.skipped.append((rel, t.line, why, t.val.replace("\n", "⏎")))

    def args_of(self, src, toks, frame, first):
        """The macro call's arguments after the format string: (positional, named)."""
        pos, named = [], {}
        for arg in frame.args[first + 1:]:
            if not arg:
                continue
            a, b = toks[arg[0]].start, toks[arg[-1]].end
            text = src[a:b]
            m = re.match(r"^([A-Za-z_]\w*)\s*=(?!=)\s*(.*)$", text, re.S)
            if m:
                named[m.group(1)] = m.group(2)
            else:
                pos.append(text)
        return pos, named

    def holes(self, fmt, pos, named, rel, t, field_refs=False):
        """Fluent parts and the Rust arguments for a format string."""
        parsed = parse_format(fmt)
        parts, rust_args, taken = [], [], {}
        k = 0
        for p in parsed:
            if p[0] == "text":
                parts.append(("text", p[1]))
                continue
            _, name, fspec = p
            if field_refs and name.isdigit():
                expr = "." + name
            elif name == "":
                if k >= len(pos):
                    raise ValueError("missing argument")
                expr = pos[k]
                k += 1
            elif name.isdigit():
                expr = pos[int(name)]
            elif name in named:
                expr = named[name]
            else:
                expr = ("." + name) if field_refs else name
            bare = expr.strip()
            bm = re.fullmatch(r"(?:cad_brand::)?(app|apps|pdm|link)!\(\)", bare)
            if bare in BRAND_CONSTS and not fspec:
                parts.append(("term", BRAND_CONSTS[bare]))
                continue
            if bm and not fspec:
                parts.append(("term", BRAND_MACROS[bm.group(1)]))
                continue
            pb = re.fullmatch(r"cad_brand::(APP|APPS|PDM|LINK)", bare)
            if pb and not fspec:
                parts.append(("term", BRAND_CONSTS[pb.group(1)]))
                continue
            key = (expr, fspec)
            if key in taken:
                parts.append(("var", taken[key]))
                continue
            vname = var_name(name if name and not name.isdigit() else expr, set(taken.values()))
            taken[key] = vname
            parts.append(("var", vname))
            if fspec:
                if field_refs:
                    raise ValueError("a format spec in an error's message")
                if name and not name.isdigit() and name not in named:
                    arg = '&format!("{%s:%s}")' % (name, fspec)
                else:
                    arg = '&format!("{:%s}", %s)' % (fspec, expr)
            elif field_refs:
                arg = expr
            elif simple_expr(expr):
                arg = "&" + expr.strip()
            else:
                arg = "&(" + expr.strip() + ")"
            rust_args.append((vname, arg))
        return parts, rust_args

    def call(self, mid, ftl, rust_args, full_module):
        prefix = full_module or "words"
        if not rust_args:
            return "%s::%s" % (prefix, rust_const(mid, ftl.prefix)), False
        fn = rust_fn(mid, ftl.prefix)
        # the generated function takes its arguments in name order
        args = ", ".join(a for _, a in sorted(rust_args))
        return "%s::%s(%s)" % (prefix, fn, args), True

    def format_call(self, src, toks, frame, t, ftl, outer, where_, rel):
        first = FORMAT_MACROS[frame.caller]
        pos, named = self.args_of(src, toks, frame, first)
        try:
            parts, rust_args = self.holes(t.val, pos, named, rel, t)
        except (ValueError, IndexError) as e:
            self.skip(rel, t, "format: %s" % e)
            return None
        if not any(k == "text" and re.search(r"[A-Za-z]", v) for k, v in parts):
            return None
        value = fluent_pattern(parts)
        text = english_of(parts, BRAND_VALUES)
        mid, _ = ftl.add(slug(text), value, where_)
        full = any(f.mod for f in outer)
        call, with_args = self.call(mid, ftl, rust_args, self.module_path(ftl) if full else None)
        macro_tok = toks[frame.at - 2]
        a, b = macro_tok.start, toks[frame.close].end
        if frame.caller == "format":
            new = call if TEXT else call + (".to_string()" if with_args else ".text().to_owned()")
        elif frame.caller == "format_args":
            new = call
        else:  # write!, writeln!
            target = src[toks[frame.args[0][0]].start:toks[frame.args[0][-1]].end]
            new = '%s!(%s, "{}", %s)' % (frame.caller, target, call)
        self.manifest.append((rel, t.line, mid, frame.caller, t.val, text))
        return (a, b, new)

    def module_path(self, ftl):
        area, stem = os.path.basename(os.path.dirname(ftl.path)), os.path.splitext(os.path.basename(ftl.path))[0]
        return "cad_words::%s::%s" % (area.replace("-", "_"), stem.replace("-", "_"))

    def error_attr(self, src, toks, frame, t, ftl, rel, stack):
        # the variant's fields are referred to as .name or .0
        pos, named = self.args_of(src, toks, frame, 0)
        if pos or named:
            self.skip(rel, t, "an error's message with arguments of its own")
            return None
        try:
            parts, rust_args = self.holes(t.val, [], {}, rel, t, field_refs=True)
        except (ValueError, IndexError) as e:
            self.skip(rel, t, "error: %s" % e)
            return None
        # positional {0} in an error is the field .0
        fixed = []
        for v, a in rust_args:
            fixed.append((v, a))
        if not any(k == "text" and re.search(r"[A-Za-z]", v) for k, v in parts):
            return None
        value = fluent_pattern(parts)
        text = english_of(parts, BRAND_VALUES)
        mid, _ = ftl.add(slug(text), value, "an error's message")
        call, _ = self.call(mid, ftl, fixed, self.module_path(ftl))
        self.manifest.append((rel, t.line, mid, "error", t.val, text))
        return (t.start, t.end, '"{}", %s' % call)

    def concat_call(self, src, toks, frame, ftl, outer, const, rel):
        parts = []
        idxs = [j for arg in frame.args for j in arg]
        k = 0
        while k < len(idxs):
            tok = toks[idxs[k]]
            if tok.kind == "str":
                parts.append(("text", tok.val))
                k += 1
                continue
            # a product's name: [cad_brand ::] app ! ( )
            seq = [toks[j].val for j in idxs[k:k + 6]]
            if seq[:2] == ["cad_brand", "::"]:
                seq = seq[2:]
                k += 2
            if len(seq) >= 4 and seq[0] in BRAND_MACROS and seq[1:4] == ["!", "(", ")"]:
                parts.append(("term", BRAND_MACROS[seq[0]]))
                k += 4
                continue
            return None
        text = "".join(v for kk, v in parts if kk == "text")
        if not re.search(r"[A-Za-z]", text):
            return None
        stack = outer
        if stack and (stack[-1].caller in KEY_CALLS or (stack[-1].attr and stack[-1].caller != "error")):
            return None
        value = fluent_pattern(parts)
        english = english_of(parts, BRAND_VALUES)
        mid, _ = ftl.add(slug(english), value, ("in %s" % stack[-1].fn) if stack and stack[-1].fn else "")
        full = any(f.mod for f in outer)
        path_ = (self.module_path(ftl) if full else "words") + "::" + rust_const(mid, ftl.prefix)
        macro_tok = toks[frame.at - 2]
        # with --text a sentence stays the catalogue's (a Msg), as plain() keeps it
        new = path_ if const or TEXT else path_ + ".text()"
        self.manifest.append((rel, toks[frame.at].line, mid, "concat", english, english))
        return (macro_tok.start - (len("cad_brand::") if src[macro_tok.start - 16:macro_tok.start] == "cad_brand::" else 0), toks[frame.close].end, new)


def read_keep():
    keep = {}
    for line in open(os.path.join(ROOT, "scripts", "words-keep.tsv"), encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        crate, file, what, why = line.rstrip("\n").split("\t")
        keep.setdefault((crate, file), []).append((what, why))
    return keep


KEEP = read_keep()


# Arguments that are words the user reads, whatever the inventory takes a
# single word for: a call's name and the argument's place.
TEXT_ARGS = {("key_does", 1), ("with_key", 0), ("child", 0), ("hint", 0), ("hint", 1),
             ("key_hint", 0), ("then", 1)}


# A crate's own calls whose arguments are always text, however short: the
# tool contracts' labels, prompts and tips ("X", "ΔX", "K-factor").
CRATE_TEXT_ARGS = {
    "cad-tools": {
        ("new", 1), ("length", 1), ("angle", 1), ("factor", 1), ("count", 1),
        ("one_of", 1), ("switch", 1), ("text", 1), ("arrow", 1), ("ends", 1),
        ("tip", 0), ("prompt", 0), ("click", 0), ("more", 0), ("none", 0),
        ("undecided", 0), ("retitled", 1), ("features", 0), ("bodies", 0),
        ("fill_edges", 0),
    },
}


def text_arg(stack, i, text, crate=None):
    """Whether the literal at token `i` is one of TEXT_ARGS, plain words, or
    one of its crate's CRATE_TEXT_ARGS."""
    if not stack or stack[-1].args is None or not text.strip():
        return False
    top = stack[-1]
    for k, arg in enumerate(top.args):
        if arg == [i]:
            if (top.caller, k) in CRATE_TEXT_ARGS.get(crate, ()):
                return not re.fullmatch(r"[a-z0-9_.]+", text)
            return (top.caller, k) in TEXT_ARGS and \
                re.fullmatch(r"[A-Za-z][a-z]*( [a-z]+)*", text) is not None
    return False


def kept_text(crate, src_rel, text):
    """A text the rules would move that a row says is a key: `keep <text>`."""
    return any(what == "keep " + text for what, _ in KEEP.get((crate, src_rel), []))


def forced(crate, src_rel, text):
    """A text the rules would leave that a row says is the user's: `move <text>`."""
    return any(what == "move " + text for what, _ in KEEP.get((crate, src_rel), []))


def kept_by_rule(crate, src_rel, stack, const_name=None):
    rules = KEEP.get((crate, src_rel))
    if not rules:
        return None
    if const_name is not None:
        for what, why in rules:
            if what == "const " + const_name:
                return why
    f = stack[-1] if stack else None
    fn = f.fn if f else None
    qual = "%s::%s" % (f.impl, fn) if f is not None and f.impl else fn
    for what, why in rules:
        if what == "*" or what == qual or (fn is not None and what == fn):
            return why
    return None


def read_brand():
    src = open(os.path.join(ROOT, "crates", "cad-brand", "src", "lib.rs"), encoding="utf-8").read()
    out = {}
    for mac in ("app", "pdm", "link"):
        m = re.search(r"macro_rules!\s+%s\s*\{\s*\(\)\s*=>\s*\{\s*\"([^\"]*)\"" % mac, src)
        out[BRAND_MACROS[mac]] = m.group(1)
    out["-apps"] = out["-app"] + "s"
    return out


BRAND_VALUES = read_brand()


def add_use(src, line):
    lines = src.split("\n")
    # after the module's inner docs and attributes, before its first item
    i = 0
    while i < len(lines) and (lines[i].startswith("//!") or lines[i].startswith("#![") or lines[i].strip() == ""):
        i += 1
    # beside the first `use` if it is near
    for j in range(i, min(i + 40, len(lines))):
        if lines[j].startswith("use "):
            i = j
            break
    lines.insert(i, line)
    return "\n".join(lines)


# --text: what is moved stays a Msg or a Text where it is written
TEXT = False


def main(argv):
    global TEXT
    dry = "--dry" in argv
    TEXT = "--text" in argv
    argv = [a for a in argv if a not in ("--dry", "--text")]
    manifest_out = skipped_out = None
    if "--manifest" in argv:
        k = argv.index("--manifest")
        manifest_out = argv[k + 1]
        del argv[k:k + 2]
    if "--skipped" in argv:
        k = argv.index("--skipped")
        skipped_out = argv[k + 1]
        del argv[k:k + 2]
    files = []
    test_files = set()
    for p in argv:
        p = os.path.abspath(p)
        if os.path.isdir(p):
            for d, _, fs in os.walk(os.path.join(p, "src") if os.path.isdir(os.path.join(p, "src")) else p):
                for f in sorted(fs):
                    if f.endswith(".rs"):
                        files.append(os.path.join(d, f))
        else:
            files.append(p)
    # test files the crates name with #[cfg(test)] mod x;
    for f in files:
        crate, src_rel = crate_of(f)
        if crate is None:
            continue
        rows = []
        inv.scan_rust(f, os.path.relpath(f, ROOT), crate, rows, test_files)
    mover = Mover(dry)
    for f in sorted(files):
        if os.path.normpath(f) in test_files or f.endswith(("_tests.rs", "/tests.rs")):
            continue
        mover.move_file(f)
    if manifest_out:
        with open(manifest_out, "a", encoding="utf-8") as out:
            for row in mover.manifest:
                out.write("\t".join(str(x).replace("\t", " ").replace("\n", "⏎") for x in row) + "\n")
    if skipped_out:
        with open(skipped_out, "a", encoding="utf-8") as out:
            for row in mover.skipped:
                out.write("\t".join(str(x).replace("\t", " ") for x in row) + "\n")
    print("files changed: %d, messages: %d, left: %d" % (mover.files_changed, len(mover.manifest), len(mover.skipped)))


if __name__ == "__main__":
    main(sys.argv[1:])
