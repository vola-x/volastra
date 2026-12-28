#!/usr/bin/env python3
"""Two builds of the engine held to each other to the byte, part by part.

Each folder holds what the engine's example `rebuilt_copy` wrote for a part
(`geometry.json`, `recompute.json`, `rebuilt.vola`), or folders of them, one
a part. For each part found in both, says whether its geometry, the
rebuild's answer (its tree, the body numbers' checks) and every entry of its
saved copy (each feature's shape as OCCT's binary BRep, its names, the tree)
are the same to the byte, and where not, which.

usage: compare-rebuilt.py <before> <after>
"""

import json
import pathlib
import sys
import zipfile


def parts(root: pathlib.Path) -> dict:
    if (root / "rebuilt.vola").exists():
        return {root.name: root}
    return {d.name: d for d in sorted(root.iterdir()) if (d / "rebuilt.vola").exists()}


def differences(a, b, path="", out=None, room=8):
    """Where two JSON values differ, up to `room` places."""
    out = [] if out is None else out
    if len(out) >= room:
        return out
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append(f"{path}.{k}: only {'after' if k not in a else 'before'}")
            else:
                differences(a[k], b[k], f"{path}.{k}", out, room)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{path}: {len(a)} before, {len(b)} after")
        for i, (x, y) in enumerate(zip(a, b)):
            differences(x, y, f"{path}[{i}]", out, room)
    elif a != b:
        out.append(f"{path}: {a!r} before, {b!r} after")
    return out


def main() -> int:
    before, after = (pathlib.Path(p) for p in sys.argv[1:3])
    was, now = parts(before), parts(after)
    alike = 0
    for name in sorted(set(was) | set(now)):
        if name not in was or name not in now:
            print(f"{name}: only {'after' if name not in was else 'before'}")
            continue
        said = []
        ga = json.loads((was[name] / "geometry.json").read_text())
        gb = json.loads((now[name] / "geometry.json").read_text())
        if ga != gb:
            said.append("geometry: " + "; ".join(differences(ga, gb)))
        # the rebuild's answer, where both runs wrote one
        ra, rb = was[name] / "recompute.json", now[name] / "recompute.json"
        if ra.exists() and rb.exists():
            a, b = json.loads(ra.read_text()), json.loads(rb.read_text())
            if a != b:
                said.append("recompute: " + "; ".join(differences(a, b)))
        with zipfile.ZipFile(was[name] / "rebuilt.vola") as za, zipfile.ZipFile(
            now[name] / "rebuilt.vola"
        ) as zb:
            ea, eb = set(za.namelist()), set(zb.namelist())
            for entry in sorted(ea ^ eb):
                said.append(f"{entry}: only {'after' if entry in eb else 'before'}")
            # what is in the packs, each by its name and its checksum in the
            # manifest: the packs themselves are zstd, read only to name them
            packs = set()
            for entry in sorted(ea & eb, key=lambda e: (e != "manifest.json", e)):
                if entry in packs:
                    continue
                a, b = za.read(entry), zb.read(entry)
                if entry == "manifest.json":
                    # (each save's own stamp, new every time)
                    a, b = json.loads(a), json.loads(b)
                    a.pop("stamp", None)
                    b.pop("stamp", None)
                    sa, sb = a.pop("entries", None) or {}, b.pop("entries", None) or {}
                    packs = set(a.pop("packs", {})) | set(b.pop("packs", {}))
                    for e in sorted(set(sa) | set(sb)):
                        if e not in ea | eb and sa.get(e) != sb.get(e):
                            said.append(f"{e}: differs")
                if a != b:
                    said.append(f"{entry}: differs")
        if said:
            print(f"{name}: DIFFERS")
            for s in said[:12]:
                print(f"  {s}")
        else:
            alike += 1
            print(f"{name}: the same")
    print(f"{alike} of {len(set(was) & set(now))} the same to the byte")
    return 0 if alike == len(set(was) | set(now)) else 1


if __name__ == "__main__":
    sys.exit(main())
