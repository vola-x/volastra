#!/usr/bin/env python3
"""Puts a published release in releases.json, the list every installed app
reads to find a newer version (cad-update).

    python3 -I scripts/release/list.py 0.1.2-beta             add it
    python3 -I scripts/release/list.py --withdraw 0.1.2-beta  offer it to nobody

Run it once the release is on GitHub with the files of all three systems: it
takes each file's size and SHA-256 from there, and the Imbrex API and the
geometry engine from the source at the release's tag. What is new in it comes from
its notes (notes.py), which must have been read. An app is offered the
release as soon as releases.json is pushed to main, so look at the change first.
"""

import argparse
import json
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parents[2]
# with -I, Python does not look beside the script itself
sys.path.append(str(HERE / "scripts/release"))
import notes  # noqa: E402

LIST = HERE / "releases.json"
FORMAT = 1
# what each installer's name ends in, by the system cad_update::system names
FILES = {
    "macos-arm64": "-macos-arm64.zip",
    "linux-x86_64": "_Linux_x86-64.tar.gz",
    "windows-x86_64": "_Win_x86-64.exe",
}


def fail(why):
    sys.exit(f"list.py: {why}")


def said(*command):
    r = subprocess.run(command, cwd=HERE, capture_output=True, text=True)
    if r.returncode:
        fail(f"{' '.join(command[:3])}: {r.stderr.strip()}")
    return r.stdout


def repository():
    """The repository of cad-brand's SOURCE, as gh names it."""
    text = (HERE / "crates/cad-brand/src/lib.rs").read_text()
    found = re.search(r'pub const SOURCE: &str = "https://github\.com/([^"]+)"', text)
    return found.group(1) if found else fail("no SOURCE in cad-brand")


def number(tag, path, name):
    """A constant as the release's own source has it."""
    found = re.search(rf"pub const {name}: u32 = (\d+);", said("git", "show", f"{tag}:{path}"))
    return int(found.group(1)) if found else fail(f"no {name} in {path} at {tag}")


def entry(version):
    new = notes.ready(version)[0]
    tag, repo = f"v{version}", repository()
    release = json.loads(
        said("gh", "release", "view", tag, "--repo", repo, "--json", "assets,publishedAt,isDraft")
    )
    if release["isDraft"]:
        fail(f"{tag} is a draft: nobody can download it yet")
    files = {}
    for system, end in FILES.items():
        found = [a for a in release["assets"] if a["name"].endswith(end)]
        if len(found) != 1:
            fail(f"{tag} has {len(found)} files ending in {end}")
        asset = found[0]
        kind, _, digest = (asset.get("digest") or "").partition(":")
        if kind != "sha256" or len(digest) != 64:
            fail(f"GitHub gives no SHA-256 for {asset['name']}")
        files[system] = {"url": asset["url"], "size": asset["size"], "sha256": digest}
    said("git", "fetch", "-q", "origin", "tag", tag)
    return {
        "version": version,
        "date": release["publishedAt"][:10],
        "api": number(tag, "crates/pdm-protocol/src/lib.rs", "PROTOCOL"),
        "engine": number(tag, "crates/cad-features/src/lib.rs", "GEOMETRY_ENGINE"),
        "withdrawn": False,
        "notes": new,
        "files": files,
    }


def main():
    parser = argparse.ArgumentParser(description="Puts a release in releases.json.")
    parser.add_argument("version", help="as in Cargo.toml, such as 0.1.2-beta")
    parser.add_argument("--withdraw", action="store_true", help="offer it to nobody")
    args = parser.parse_args()
    version = args.version.removeprefix("v")
    listed = json.loads(LIST.read_text()) if LIST.exists() else {"serial": 0, "releases": []}
    releases = listed["releases"]
    there = [r for r in releases if r["version"] == version]
    if args.withdraw:
        if not there:
            fail(f"{version} is not in the list")
        there[0]["withdrawn"] = True
    elif there:
        fail(f"{version} is in the list already; its files never change")
    else:
        releases.append(entry(version))
    # an app takes no list whose serial is below the last it read
    out = {"format": FORMAT, "serial": listed["serial"] + 1, "releases": releases}
    LIST.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n")
    print(f"{LIST.name}: {version} {'withdrawn' if args.withdraw else 'added'}, serial {out['serial']}")


if __name__ == "__main__":
    main()
