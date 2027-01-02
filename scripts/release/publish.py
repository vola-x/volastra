#!/usr/bin/env python3
"""Publishes a release: checks the three systems' installers and the notes, then
tags this commit and puts them on GitHub.

    python3 -I scripts/release/publish.py FOLDER            check, and print its page
    python3 -I scripts/release/publish.py FOLDER --publish  the same, then publish it

FOLDER holds the installers of Cargo.toml's version, each built on its own system
from this commit (README.md). Nothing is public, and there is no tag, until
every file is on GitHub and its SHA-256 there is the one here: a release that
fails on the way is a draft, which only its makers see.

Installed apps are not offered it yet: that is list.py.

Imbrex Link's signed build, where FOLDER has one (macos.sh), goes up as a release
of its own, link-v<its version>, which devices fetch from
(pdm_client::link::url). One already there is left as it is: devices may keep it.
"""

import argparse
import hashlib
import json
import pathlib
import re
import shlex
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parents[2]
# with -I, Python does not look beside the script itself
sys.path.append(str(HERE / "scripts/release"))
import list as releases  # noqa: E402
import notes  # noqa: E402

PAGE = """{notes}

## Install

The installers are not signed, so Windows and macOS warn about them the first time.

**Windows** (64-bit Intel or AMD): run `{windows}`. When Windows warns you, click More info, then Run anyway. It installs for your account alone.

**macOS** (Apple Silicon, macOS 11 or later): unzip `{macos}`, move {APP_NAME} to Applications and open it. macOS refuses the first time: open System Settings › Privacy & Security, scroll down and click Open Anyway. On macOS 14 or older, Control-click {APP_NAME} and choose Open instead.

**Linux** (64-bit Intel or AMD: Ubuntu 22.04, Debian 12, Fedora 36 or newer, or another system with glibc 2.35 or newer): `tar xf {linux}`, then `{APP_NAME}/install.sh`. It installs for your account alone, without sudo. To remove it: `{APP_NAME}/install.sh --uninstall`.

Everything {APP_NAME} needs to model is in the app. Setting up {PDM_NAME} on your own computer needs Docker Desktop or Rancher Desktop, and Flow needs Python 3 and OpenFOAM.

{APP_NAME} is built on open-source software, each piece used under its own licence: Settings › About › Show Licences lists them, with where their source is.
"""

said = releases.said


def fail(why):
    sys.exit(f"publish.py: {why}")


def brand():
    lines = said("scripts/brand.sh").splitlines()
    return dict(shlex.split(line)[0].split("=", 1) for line in lines if "=" in line)


def sha256(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def installers(folder, version):
    """Each system's installer of `version`, the only one there."""
    found = {}
    for system, end in releases.FILES.items():
        named = [p for p in folder.iterdir() if p.name.endswith(f"{version}{end}")]
        if len(named) != 1:
            fail(f"{folder} holds {len(named)} files ending in {version}{end}, and it takes one")
        found[system] = named[0]
    return found


def commit(repo, tag, version):
    """This commit, when it can be released: public, unchanged and new."""
    if said("git", "status", "--porcelain", "--untracked-files=no"):
        fail("there are uncommitted changes")
    if f'version = "{version}"' not in said("git", "show", "HEAD:Cargo.toml"):
        fail(f"Cargo.toml is not at {version} in this commit")
    head = said("git", "rev-parse", "HEAD").strip()
    said("git", "fetch", "-q", "--tags", "origin")
    if tag in said("git", "tag").split():
        fail(f"{tag} exists already")
    if "origin/main" not in said("git", "branch", "-r", "--contains", head).split():
        fail(f"{head[:7]} is not on GitHub's main: push it first")
    there = json.loads(said("gh", "release", "list", "--repo", repo, "--json", "tagName,isDraft"))
    if any(r["tagName"] == tag for r in there):
        fail(f"{repo} has a release, or a draft of one, called {tag}")
    login = said("gh", "api", "user", "--jq", ".login").strip()
    if login != repo.split("/")[0]:
        fail(f"gh is signed in as {login}: gh auth switch --user {repo.split('/')[0]}")
    return head


def put(repo, tag, head, title, page, files):
    """A draft with all of it, then public once GitHub has what is here."""
    with tempfile.NamedTemporaryFile("w", suffix=".md") as f:
        f.write(page)
        f.flush()
        said("gh", "release", "create", tag, *map(str, files), "--repo", repo, "--draft",
             "--prerelease", "--target", head, "--title", title, "--notes-file", f.name)
    view = ("gh", "release", "view", tag, "--repo", repo, "--json")
    there = {a["name"]: a.get("digest") for a in json.loads(said(*view, "assets"))["assets"]}
    for path in files:
        if there.get(path.name) != f"sha256:{sha256(path)}":
            fail(f"{path.name} did not arrive whole. {tag} is still a draft: delete it, then try again")
    said("gh", "release", "edit", tag, "--repo", repo, "--draft=false")
    said("git", "fetch", "-q", "origin", "tag", tag)
    if said("git", "rev-parse", f"{tag}^{{commit}}").strip() != head:
        fail(f"{tag} is not at {head[:7]}")
    print(json.loads(said(*view, "url"))["url"])


def main():
    parser = argparse.ArgumentParser(description="Publishes a release on GitHub.")
    parser.add_argument("folder", type=pathlib.Path, help="the three installers")
    parser.add_argument("--publish", action="store_true", help="and not only check")
    args = parser.parse_args()
    names, repo = brand(), releases.repository()
    version = names["APP_VERSION"]
    tag, title = f"v{version}", f"{names['APP_NAME']} {version}"
    text = notes.ready(version)[1]
    found = installers(args.folder, version)
    head = commit(repo, tag, version)
    page = PAGE.format(
        notes=text, **names, **{system.split("-")[0]: path.name for system, path in found.items()}
    )
    sums = args.folder / f"{names['APP_NAME']}-{version}-SHA256SUMS.txt"
    sums.write_text("".join(f"{sha256(p)}  {p.name}\n" for p in found.values()))
    print(f"{page}\n{tag} at {head[:7]}, to {repo}:\n{sums.read_text()}")
    links = sorted(args.folder.glob(f"{names['PDM_ID']}-link-*-macos-arm64.*"))
    if not args.publish:
        print("Nothing was published.")
        return
    put(repo, tag, head, title, page, [*found.values(), sums])
    if links:
        link = re.search(r"-link-(.+)-macos-arm64", links[0].name).group(1)
        there = json.loads(said("gh", "release", "list", "--repo", repo, "--json", "tagName"))
        if any(r["tagName"] == f"link-v{link}" for r in there):
            print(f"link-v{link} is there already: left as it is")
        else:
            name = f"{names['LINK_NAME']} {link}"
            put(repo, f"link-v{link}", head, name,
                f"{name} for {names['APP_NAME']} on macOS (Apple Silicon), signed with the release key.",
                links)


if __name__ == "__main__":
    main()
