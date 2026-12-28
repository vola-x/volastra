#!/usr/bin/env python3
"""The build folders of every checkout of this repository.

    builds.py clean [--dry-run] [--days N]   delete what no build needs
    builds.py seed [WORKTREE]                start a worktree with the
                                             third-party crates already built
    builds.py limit                          one limit on compilers, for all

clean deletes, and nothing else in target/, where agents keep notes and code:
  - in every checkout, the copies of our own crates' build that are neither
    the newest of their crate nor written in the last N days (3). Cargo keeps
    one for each set of features, profile and version, and never deletes any.
  - in a worktree whose branch is merged, with nothing uncommitted and no
    process in it, everything Cargo built.
A folder being built in is left alone: Cargo's own locks are taken first.
"""

import argparse
import contextlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time

PROFILES = ("debug", "release")
CARGO_FOLDERS = ("deps", "build", ".fingerprint", "incremental", "examples")
LOCKS = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")
TRASH = ".clean-builds-"
# A merged worktree built in more recently than this may still be in use
IDLE = 3600
HASHED = re.compile(r"^(?:lib)?(.+?)-([0-9a-f]{16})(?:\.|$)")


def git(folder, *args):
    # A hook's GIT_DIR would answer for the checkout the hook runs in
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    return subprocess.run(
        ["git", "-C", str(folder), *args], env=env, capture_output=True, text=True
    )


def checkouts(folder):
    """Every checkout's folder and branch (None: detached), the main one first."""
    found = []
    for line in git(folder, "worktree", "list", "--porcelain").stdout.splitlines():
        if line.startswith("worktree "):
            found.append([pathlib.Path(line[9:]), None])
        elif line.startswith("branch refs/heads/"):
            found[-1][1] = line[18:]
    return [(path, branch) for path, branch in found if path.is_dir()]


def our_crates(checkout):
    """The names of the workspace's own packages, as Cargo writes them in files."""
    names = set()
    for manifest in git(checkout, "ls-files", "*Cargo.toml").stdout.splitlines():
        text = (checkout / manifest).read_text(encoding="utf-8")
        names.update(re.findall(r'^name\s*=\s*"([^"]+)"', text, re.M))
    return names | {name.replace("-", "_") for name in names}


def profile_folders(checkout):
    target = checkout / "target"
    for root in (target, target / "build-dir"):
        for profile in PROFILES:
            if (root / profile).is_dir():
                yield root / profile


@contextlib.contextmanager
def cargo_locks(folder):
    """Cargo's locks on a profile's folder: False when a build holds one."""
    import fcntl

    files, free = [], True
    try:
        for name in LOCKS:
            if (folder / name).exists():
                files.append(open(folder / name, "r+b"))
                fcntl.flock(files[-1], fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        free = False
    try:
        yield free
    finally:
        for file in files:
            file.close()


def size(paths):
    """The disk space of what is at paths, a file with two names counted once."""
    seen, total = set(), 0

    def add(entry):
        nonlocal total
        stat = os.lstat(entry)
        if stat.st_ino not in seen:
            seen.add(stat.st_ino)
            total += stat.st_blocks * 512

    for path in paths:
        with contextlib.suppress(OSError):
            add(path)
        for folder, _, files in os.walk(path):
            for file in files:
                with contextlib.suppress(OSError):
                    add(os.path.join(folder, file))
    return total


def old_copies(folder, ours, days):
    """Our crates' artifacts in a profile's folder that a later build replaced."""
    limit = time.time() - days * 86400
    old = []
    for name in ("incremental", "deps"):
        copies = {}
        with contextlib.suppress(FileNotFoundError):
            for entry in os.scandir(folder / name):
                if name == "incremental":
                    crate, _, copy = entry.name.rpartition("-")
                else:
                    match = HASHED.match(entry.name)
                    crate, copy = match.groups() if match else (None, None)
                    if crate not in ours:
                        continue
                written = entry.stat(follow_symlinks=False).st_mtime
                kept = copies.setdefault(crate, {}).setdefault(copy, [0, []])
                kept[0] = max(kept[0], written)
                kept[1].append(folder / name / entry.name)
        for of_crate in copies.values():
            newest = max(written for written, _ in of_crate.values())
            for written, paths in of_crate.values():
                if written < min(limit, newest):
                    old.extend(paths)
    return old


def everything(folder):
    """All Cargo built in a profile's folder: its own folders, and each program
    or library beside the .d file it writes for one."""
    built = [folder / name for name in CARGO_FOLDERS if (folder / name).exists()]
    for listing in folder.glob("*.d"):
        built.append(listing)
        for end in ("", ".rlib", ".dylib", ".so", ".exe"):
            if (path := listing.with_suffix(end)).is_file():
                built.append(path)
    return built


def used_folders():
    """Where processes run or were started from; None where it cannot be told."""
    try:
        listed = subprocess.run(
            ["lsof", "-n", "-P", "-d", "cwd,txt", "-Fn"], capture_output=True, text=True
        ).stdout
    except FileNotFoundError:
        return None
    return {line[1:] for line in listed.splitlines() if line.startswith("n/")} or None


def last_built(checkout):
    times = [0]
    for folder in profile_folders(checkout):
        for path in (folder, *(folder / name for name in (*CARGO_FOLDERS, *LOCKS))):
            with contextlib.suppress(OSError):
                times.append(path.stat().st_mtime)
    return max(times)


def finished(checkout, branch, used, mainline):
    """Whether a worktree's work is merged and nobody is in it."""
    if branch is None or used is None:
        return False
    tip = git(checkout, "rev-parse", "HEAD").stdout.strip()
    # On the main line itself: a worktree just made, with nothing of its own yet
    if not tip or tip in mainline:
        return False
    if git(checkout, "merge-base", "--is-ancestor", tip, "master").returncode != 0:
        return False
    status = git(checkout, "status", "--porcelain")
    if status.returncode != 0 or status.stdout.strip():
        return False
    inside = f"{checkout}/"
    if any(f"{path}/".startswith(inside) for path in used):
        return False
    return time.time() - last_built(checkout) > IDLE


def remove(folder, paths):
    """Moved aside under Cargo's locks, then deleted without holding them."""
    trash = folder / f"{TRASH}{os.getpid()}"
    trash.mkdir()
    for number, path in enumerate(paths):
        with contextlib.suppress(FileNotFoundError):
            path.rename(trash / str(number))
    return trash


def clean(here, dry_run, days):
    if sys.platform == "win32":
        sys.exit("clean-builds does not run on Windows")
    every = checkouts(here)
    used = used_folders()
    mainline = set(git(here, "rev-list", "--first-parent", "master").stdout.split())
    total = 0
    for index, (checkout, branch) in enumerate(every):
        folders = list(profile_folders(checkout))
        if not folders:
            continue
        done = index > 0 and finished(checkout, branch, used, mainline)
        ours = our_crates(checkout)
        freed, busy = 0, False
        for folder in folders:
            trashes = list(folder.glob(f"{TRASH}*"))  # a clean that was stopped
            with cargo_locks(folder) as free:
                if not free:
                    busy = True
                    continue
                paths = everything(folder) if done else old_copies(folder, ours, days)
                if dry_run:
                    freed += size(paths)
                    continue
                if paths:
                    trashes.append(remove(folder, paths))
            freed += size(trashes)
            for trash in trashes:
                shutil.rmtree(trash, ignore_errors=True)
        total += freed
        what = "merged, all of its build" if done else "old copies"
        note = "; a build is running, so part was left" if busy else ""
        print(f"{freed / 1e9:7.1f} GB  {checkout.name}: {what}{note}", flush=True)
    print(f"{total / 1e9:7.1f} GB  {'would be deleted' if dry_run else 'deleted'}")


def build_folder(checkout):
    """Where Cargo puts what it builds on the way (build.build-dir)."""
    for folder in (checkout, *checkout.parents):
        with contextlib.suppress(OSError):
            text = (folder / ".cargo" / "config.toml").read_text(encoding="utf-8")
            if match := re.search(r'^build-dir\s*=\s*"([^"]+)"', text, re.M):
                return pathlib.Path(match[1].replace("{workspace-root}", str(checkout)))
    return checkout / "target"


def third_party(folder, ours):
    """What Cargo needs to take a profile's third-party crates as built."""
    for name in ("deps", "build", ".fingerprint"):
        paths = []
        with contextlib.suppress(FileNotFoundError):
            for entry in os.scandir(folder / name):
                match = HASHED.match(entry.name)
                if not match or match[1] in ours:
                    continue
                if name == "deps" and not entry.name.startswith("lib"):
                    continue
                if name == "deps" and entry.name.endswith(".o"):
                    continue
                paths.append(entry.path)
        yield name, paths


def seed(worktree):
    """Clones, which take no space until changed. Our own crates are left out:
    Cargo would take another checkout's build of them for this one's."""
    if sys.platform == "darwin":
        copy = ["cp", "-cRp"]
    elif sys.platform.startswith("linux"):
        copy = ["cp", "-a", "--reflink=always"]
    else:
        return
    every = [path for path, _ in checkouts(worktree)]
    if worktree == every[0]:
        sys.exit("seed is for a worktree: this is the main checkout")
    ours = our_crates(worktree)
    into = build_folder(worktree)
    for profile in PROFILES:
        if (into / profile / "deps").exists():
            print(f"{profile}: already built in, left as it is")
            continue
        # The main checkout's, or the worktree's last built in where it has none
        others = sorted((p for p in every[1:] if p != worktree), key=last_built, reverse=True)
        for source in (every[0], *others):
            folder = build_folder(source) / profile
            if any((folder / "deps").glob("libgpui*.rlib")):
                break
        else:
            print(f"{profile}: no checkout has the third-party crates built")
            continue
        with cargo_locks(folder) as free:
            if not free:
                print(f"{profile}: {source.name} is building, so nothing was cloned")
                continue
            # Built up aside, so a clone that is stopped is never taken for whole
            part = into / f".seeding-{profile}"
            shutil.rmtree(part, ignore_errors=True)
            count = 0
            for name, paths in third_party(folder, ours):
                (part / name).mkdir(parents=True)
                for start in range(0, len(paths), 500):
                    done = subprocess.run([*copy, *paths[start : start + 500], part / name])
                    if done.returncode != 0:
                        shutil.rmtree(part, ignore_errors=True)
                        sys.exit(f"{profile}: could not clone from {source}")
                count += len(paths) if name == ".fingerprint" else 0
        (into / profile).mkdir(parents=True, exist_ok=True)
        for path in part.iterdir():
            path.rename(into / profile / path.name)
        part.rmdir()
        print(f"{profile}: {count} builds of third-party crates cloned from {source.name}")


def limit(here):
    """The wrapper named in this machine's own Cargo configs, not in git: on
    Windows, and in a server image, it cannot run."""
    main, *worktrees = [path for path, _ in checkouts(here)]
    line = f'rustc-wrapper = "{main / "scripts" / "rustc-slot.py"}"'
    configs = {main / ".cargo" / "config.toml"}
    for parent in {path.parent for path in worktrees}:
        # Only a folder set up for this project's worktrees, never one others share
        if (config := parent / ".cargo" / "config.toml").exists():
            configs.add(config)
    for config in sorted(configs):
        text = config.read_text(encoding="utf-8") if config.exists() else ""
        if re.search(r"^rustc-wrapper\s*=", text, re.M):
            print(f"{config}: has a rustc-wrapper already, left as it is")
            continue
        added = f"# One limit on compilers for every worktree\n{line}\n"
        if re.search(r"^\[build\]$", text, re.M):
            text = re.sub(r"^\[build\]\n", lambda m: m[0] + added, text, count=1, flags=re.M)
        else:
            text += f"[build]\n{added}"
        config.parent.mkdir(exist_ok=True)
        config.write_text(text, encoding="utf-8")
        print(f"{config}: limit on")


def main():
    parser = argparse.ArgumentParser(description="The build folders of every checkout")
    commands = parser.add_subparsers(dest="command", required=True)
    cleaning = commands.add_parser("clean")
    cleaning.add_argument("--dry-run", action="store_true")
    cleaning.add_argument("--days", type=float, default=3)
    commands.add_parser("seed").add_argument("worktree", nargs="?", default=".")
    commands.add_parser("limit")
    args = parser.parse_args()
    here = pathlib.Path.cwd()
    if args.command == "clean":
        clean(here, args.dry_run, args.days)
    elif args.command == "seed":
        seed(pathlib.Path(args.worktree).resolve())
    else:
        limit(here)


if __name__ == "__main__":
    main()
