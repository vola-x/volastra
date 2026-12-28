# Making a release

Each installer is built on its own system. The script that builds it also starts what
it built, to check that it runs, and says at its top what goes inside.

## Before you build

1. Set `version` under `[workspace.package]` in the root `Cargo.toml` and commit it. A label
   goes there too, such as `0.0.6-preview`. Imbrex Link has a version of its own, in
   `crates/pdm-client/Cargo.toml`.
2. On each system, clone this repository into a folder outside your home folder, such as
   `/Users/Shared/release/volastra`. The programs would otherwise have your home folder's
   name in them, and a build that does stops.
3. In that clone, build Open CASCADE once with `make occt` (`occt/README.md`). It goes beside
   the clone.

## Build

| System | Run | Makes, in `target/release-dist/` |
|---|---|---|
| macOS, Apple Silicon | `make release` | `Volastra-<version>-macos-arm64.zip` |
| Linux x86-64 | `scripts/release/linux.sh` | `Volastra_<version>_Linux_x86-64.tar.gz` |
| Windows x86-64, in Git Bash with Inno Setup 6 | `scripts/release/windows.sh` | `Volastra_<version>_Win_x86-64.exe` |

A build stops if a library in it has no licence text, as the notices would be incomplete.

Then install each one on a desktop and look at the app. The scripts cannot open a window
over SSH.

## Upload

```sh
CAD_RELEASE_REPO=<owner>/<repo> make release UPLOAD=1
```

This builds the Mac's again and publishes it with `gh` as a pre-release. The commit must be
pushed, with nothing uncommitted. Add the other two to the release by hand. The source each
one was built from must be public by then.

## What people see at first launch

The installers are not signed, so the system warns about them:

- **macOS 15 or later**: System Settings › Privacy & Security › Open Anyway. On macOS 14,
  Control-click the app and choose Open.
- **Windows**: More info › Run anyway.
- **Linux**: no warning. Unpack it and run `Volastra/install.sh`.
