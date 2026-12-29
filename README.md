# Volastra

> *Firmitas, utilitas, venustas*

Volastra is a CAD app for designing parts, assemblies and drawings. It uses its
own modelling engine, built on Open CASCADE. It has its own PDM server, Imbrex,
which manages versions, branches, reviews and releases of your designs.

This page is for people interested in the source. For the user-facing site, see
[volastra.app](https://volastra.app).

This software is in beta/preview. It's capable of real work, but expect faults.

![The Tramontana yacht assembly in the Rome theme](brand/screenshots/tramontana-rome.webp)

Features:

- Sketches with relations and dimensions
- Solid, surface and sheet metal modelling, all in the same timeline
- Configurations and variables
- Materials, finishes, and display states
- Assemblies with mates
- Section views
- Drawings with exact hidden lines, exported to PDF, SVG or DXF
- Parts written as Ruby scripts
- Wind tunnel and flight studies, using the Flow extension [ALPHA]
- FreeCAD import, STEP import and export
- A lot more.

It runs on macOS (Apple Silicon), Windows and Linux.

Volastra started as a UX experiment on top of FreeCAD, and has since become a CAD
app in its own right. Parts of its modelling engine and sketch solver are ported
from FreeCAD, and we're grateful for that work. The rest was written for Volastra,
including the interface, the file format, drawings and the PDM server.

It isn't a FreeCAD clone, and doesn't aim to match it feature for feature. It can
open FreeCAD parts and assemblies, but some features come in as plain geometry, and
it can't save FreeCAD files.

![A motorcycle helmet in the Rome Dark theme](brand/screenshots/helmet-rome-dark.webp)

## Building from source

You will need stable Rust (1.90 or later), CMake, a C++ compiler and Python 3.
On Windows, install Visual Studio with *Desktop development with C++* and run
these commands in Git Bash. There are more details in
[occt/README.md](occt/README.md).

```sh
make occt         # first time only: downloads, patches and builds Open CASCADE in ../OCCT
make app-release  # builds and starts the app
```

`make app-debug` builds faster, but the app runs a little slower. Run `make` for a
list of all the commands.

The Imbrex server is built separately. See
[imbrex/README.md](imbrex/README.md) to build it, or
[imbrex/HOSTING.md](imbrex/HOSTING.md) to host your own.

## Code layout

Volastra is called `cad` in the code, and Imbrex is called `pdm`. The names shown
to users are set in `crates/cad-brand`.

```
crates/cad-app, cad-ui         the app and its interface (GPUI)
crates/cad-render              3D rendering (wgpu)
crates/cad-sketch, cad-gcs     sketch tools and the sketch solver
crates/cad-drawing             drawing layout and export
crates/cad-commands, cad-tools commands, and the inputs each tool takes
crates/cad-engine              the modelling engine, which runs as a separate process
crates/cad-features, cad-topo  features, and keeping track of faces and edges
crates/cad-occt                Open CASCADE bindings
crates/velarium                the surface solver
crates/cad-algo                scripted parts
crates/pdm-*                   the Imbrex client and API
imbrex/                        the Imbrex server
extensions/                    Flow (wind tunnel and flight studies)
occt/                          the Open CASCADE version we use, and our patches
```

Most crates have a short introduction at the top of `src/lib.rs`.

## Contributing

Issues and discussions are welcome, but we are not accepting code at the moment.
Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening an issue.

## Licences

Copyright (C) 2026 The Volastra authors. There is no warranty.

| Part | Licence |
|---|---|
| Volastra, except for the parts below | GPL 3 or later ([LICENSE](LICENSE)) |
| The Imbrex server (`imbrex/`) | AGPL 3 or later ([imbrex/LICENSE](imbrex/LICENSE)) |
| The modelling engine and sketch solver (`crates/cad-{baselines,engine,features,files,gcs,model,occt,topo}`, `tools/geometry`) | LGPL 2.1 or later ([LICENSE-LGPL](LICENSE-LGPL)) |

You may use, change, share and sell this software. If you give someone a copy,
changed or not, you must offer them its source code under the same licence. If you
change Imbrex and let others use it over a network, you must offer those users your
source code too.

The licences do not cover the Volastra and Imbrex names.

### Third-party software

Volastra uses these open-source projects:

| Project | Licence | Copyright |
|---|---|---|
| Open CASCADE Technology, with our patches (`occt/patches`) | LGPL 2.1, with the Open CASCADE exception | Open CASCADE SAS |
| FreeCAD, parts of which we ported to the modelling engine | LGPL 2.1 or later | Juergen Riegel, Werner Mayer, Yorik van Havre and others |
| planegcs, FreeCAD's sketch solver, whose equations we ported to ours (`crates/cad-gcs`) | LGPL 2.1 or later | Konstantinos Poulios, Victor Titov |
| GPUI, from our fork of gpui-ce (`vola-x/gpui-ce`) | Apache 2.0 | Zed Industries, Inc. and the gpui-ce contributors |
| GPUI Kit, from our fork of gpui-component (`vola-x/gpui-component`), and its Lucide icons | Apache 2.0; ISC and MIT | Longbridge; Lucide Icons and Contributors, Cole Bemis |
| mruby and its Prism parser, with our patches (`crates/cad-algo`) | MIT, BSD 2-Clause | mruby developers; Shopify Inc. |
| IBM Plex | SIL Open Font License 1.1 | IBM Corp. |
| Cinzel | SIL Open Font License 1.1 | The Cinzel Project Authors |
| Base16 colour schemes (`themes`) | MIT | Tinted Theming and the author named in each file |
| Poly Haven environment images (`crates/cad-render/assets/environments`) | CC0 | Poly Haven |
| Other Rust crates | MIT, Apache 2.0, BSD and others | Their authors |

Every release includes a `NOTICES.txt` file, which lists the version, source and
full licence of everything we use. You can open it from Settings › About › Show
Licences. If you build from source, run `make notices` to create it in `target/`.
In the Imbrex server's image, it is at `/NOTICES.txt`.

**Open CASCADE** is included as shared libraries, so you can replace them with your
own compatible version and change Volastra to work with it. On macOS they are in
`Volastra.app/Contents/Frameworks`. To get the source code we build from, check out
the Open CASCADE tag in `occt/REF` and apply the patches in `occt/patches`.

**The modelling engine and sketch solver** are our own code, with some parts ported
from FreeCAD, so they use FreeCAD's licence, the LGPL. You can change them and build
Volastra again from this repository. `NOTICES.txt` lists the crates with ported code
and credits FreeCAD's authors.
