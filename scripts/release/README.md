# Making a release

Each installer is built on its own system. The script that builds it also starts what
it built, to check that it runs, and says at its top what goes inside.

## Before you build

1. Set `version` under `[workspace.package]` in the root `Cargo.toml`. A label
   goes there too, such as `0.0.6-preview`. Imbrex Link has a version of its own, in
   `crates/pdm-client/Cargo.toml`.
2. Write what is new since the last release's tag in `notes/<version>.md`, have it read, and
   mark it (`notes/README.md`). Commit it with the version: this is the commit that is released.
3. On each system, clone this repository into a folder outside your home folder, such as
   `/Users/Shared/release/volastra`. The programs would otherwise have your home folder's
   name in them, and a build that does stops.
4. In that clone, build Open CASCADE once with `make occt` (`occt/README.md`). It goes beside
   the clone.

## Build

| System | Run | Makes, in `target/release-dist/` |
|---|---|---|
| macOS, Apple Silicon | `make release` | `Volastra-<version>-macos-arm64.zip` |
| Linux x86-64, in Ubuntu 22.04 (below) | `scripts/release/linux.sh` | `Volastra_<version>_Linux_x86-64.tar.gz` |
| Windows x86-64, in Git Bash with Inno Setup 6 | `scripts/release/windows.sh` | `Volastra_<version>_Win_x86-64.exe` |

A build stops if a library in it has no licence text, as the notices would be incomplete.

A Linux program runs only on systems as new as the one it was built on, so build it in Ubuntu
22.04, whatever the computer runs. With Docker, in the clone:

```sh
docker build -t linux-release - < scripts/release/linux.Dockerfile
mkdir -p ../home
in_ubuntu() {
  docker run --rm --init -u "$(id -u):$(id -g)" -v "$(dirname "$PWD")":/build \
    -w "/build/$(basename "$PWD")" linux-release "$@"
}
in_ubuntu make occt        # once
in_ubuntu env CC=clang CXX=clang++ scripts/release/linux.sh
```

It needs Clang there: Ubuntu 22.04's own GCC is too old for the code that calls Open CASCADE.

Then install each one on a desktop and look at the app. The scripts cannot open a window
over SSH.

## Publish

Once all three are built and tried, put them in one folder and push the commit to main. In a clone
at that commit:

```sh
python3 -I scripts/release/publish.py <folder>             # checks them, and prints the page
python3 -I scripts/release/publish.py <folder> --publish   # tags the commit and uploads them
```

The tag is made last, once GitHub has every file, so a build that fails leaves no version behind.

## Offer it to installed apps

Installed apps read `releases.json` at the root of this repository's main branch to find a newer
version. Once the release is published:

```sh
python3 -I scripts/release/list.py <version>
```

It takes each file's size and SHA-256 from GitHub, and what is new from the notes. Commit `releases.json` and push it to main:
from then on, apps download the release. Never change a file of a release that is in the list, as
apps refuse a file that is not the one listed.

If a release turns out to be bad, `list.py --withdraw <version>` stops it being offered. Apps that
have it already keep it until a newer one is listed.

`releases.json` never moves: every installed app asks for it at that address. Whoever can push to
main can give every installed app a new version, as the list is not signed.

A version from before updates were added (0.1.1-beta and older) does not check. Its users install the
next one by hand.

## What people see at first launch

The installers are not signed, so the system warns about them:

- **macOS 15 or later**: System Settings › Privacy & Security › Open Anyway. On macOS 14,
  Control-click the app and choose Open.
- **Windows**: More info › Run anyway.
- **Linux**: no warning. Unpack it and run `Volastra/install.sh`.
