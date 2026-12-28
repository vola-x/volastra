# Imbrex's server

Imbrex is the PDM server that Volastra works with. This folder is the server,
a program apart from the app, with a version of its own:

- `server/`: the server (`imbrex-server`, the crate `pdm-server`).
- `testing/`: a server on a throwaway Postgres, for tests and the app's
  script harness. Never in a release.

The server uses two crates from outside this folder: `cad-brand` (the
products' names) and `pdm-protocol` (the API). Volastra never contains
the server: it talks to it over HTTP through Imbrex Link
(`crates/pdm-client`, `crates/pdm-link`). `scripts/check-boundary.sh`
checks both.

How to run a server: `HOSTING.md`. The API: `crates/pdm-protocol`.

Licence: the GNU Affero General Public License, version 3 or later
(`LICENSE`). The two crates from outside this folder are under the GPL,
version 3 or later (`../LICENSE`), which allows the two to be combined.
