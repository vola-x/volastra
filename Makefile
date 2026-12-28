# Common tasks. `make` alone lists them; the cargo commands in them
# can be run directly too.
.PHONY: translations velarium velarium-wanted sheet-proof sketch-matrix fillet-matrix fillet-matrix-accept fillet-review tool-shots render render-accept geometry geometry-all geometry-flows geometry-record geometry-accept engine engine-test engine-clippy baselines baselines-record baselines-speed check words-check words-leaks test fmt clippy lint app app-release app-engine app-debug run install-desktop release server-image server-dev notices app-shot app-script app-flow occt ext-test flight-recording big-part perf-part perf kernel-bench clean-builds seed-build build-limit ci

# The engine's crates that link OCCT: not in `make check`,
# `test` or `clippy`, which need no OCCT; `make engine-test` and
# `engine-clippy` run them.
# Windows: its programs end in .exe (the engine CAD_ENGINE_BIN names),
# and Python is `python` there (`python3` is often the Store's stub); the
# recipes run in Git Bash's sh, which make finds on the path
ifeq ($(OS),Windows_NT)
EXE := .exe
PYTHON ?= python
else
EXE :=
PYTHON ?= python3
endif

OCCT_CRATES = cad-occt cad-topo cad-features cad-engine cad-baselines cad-geometry
NOT_OCCT = $(foreach c,$(OCCT_CRATES),--exclude $(c))
# Imbrex Link's program, as cad-brand names it
LINK_EXE := $(shell eval "$$(scripts/brand.sh)"; echo "$$PDM_ID-link")

check:            ## type-check the framework-independent crates (fast; cad-tools among them), the engine boundary, tools taking what their contracts name, one-line text, panels that show hidden folders, no text typed where a user reads it, no message's arguments swapped, no message a user would not understand or that nobody has read by itself, no other product named
	scripts/check-boundary.sh
	python3 -I scripts/check-names.py
	python3 -I scripts/words-typed.py .
	python3 -I scripts/words-args.py .
	python3 -I scripts/words-plain.py
	scripts/check-tools.sh
	scripts/check-text-fit.sh
	scripts/check-panels.sh
	cargo check --workspace --exclude cad-ui --exclude cad-app $(NOT_OCCT)

words-check:      ## every crate compiled with a Text or a Msg passed by reference refused: drawn once, it no longer follows the language (cad-words' NotWords)
	CAD_WORDS_CHECK=1 RUSTC_BOOTSTRAP=1 cargo check --workspace --all-targets

words-leaks:      ## the app's scripts played in English and in another language: the same asked of the engine and the same saved, every document opened again in both [IN=accented|de|fr|it] [ONLY="script ..."]
	cargo build -p cad-app --features harness
	cargo build --release -p cad-engine
	scripts/words-leaks.py --language $(or $(IN),accented) $(ONLY)

engine:           ## the app's engine, release: target/release/cad-engine, which the app runs
	cargo build --release -p cad-engine

engine-test:      ## the engine's crates' tests (they link the app's OCCT, make occt), and the slice through the protocol [FILTER=name]
	cargo build -p cad-engine
	cargo test --no-fail-fast -p cad-occt -p cad-topo -p cad-gcs -p cad-model -p cad-features -p cad-files -p cad-engine $(if $(FILTER),$(FILTER))
	cargo test -p cad-kernel --test engine_slice

engine-clippy:    ## clippy on the engine's crates that link OCCT, which `make clippy` leaves out (it needs no OCCT), -D warnings
	cargo clippy $(foreach c,$(OCCT_CRATES),-p $(c)) --all-targets -- -D warnings

baselines:        ## the engine's answers for some thousands of cases against the ones kept (crates/cad-baselines), and what must be true whatever was kept, release, under a minute [SUITE=features: one suite, every difference printed]
	$(if $(SUITE),cargo run --release -q -p cad-baselines -- $(SUITE) >/dev/null,cargo test --release --no-fail-fast -p cad-baselines)

baselines-record: ## the same, every difference printed and the answers of now kept: read them before you commit [SUITE=features]
	cargo run --release -q -p cad-baselines -- record $(SUITE) >/dev/null

baselines-speed:  ## how long the engine takes against the times kept, one Mac's, on a computer doing nothing else [RECORD=1: keep these]
	cargo run --release -q -p cad-baselines -- speed $(if $(RECORD),record) >/dev/null

translations:     ## how much of the English each translation has, and how many messages are new or have changed since
	python3 -I scripts/words-translate.py

test:             ## unit tests for the framework-independent crates, cad-tools' conformance suite among them
	cargo test

fillet-matrix:    ## generated parts filleted, simple to freeform, solids and sheets, each checked and timed (tests/fillet_matrix.rs), held to its baseline; target/fillet-matrix.md [FILTER=part[,part...]] [JOBS=n] [TIMEOUT=s a case]
	FILLET_FILTER='$(FILTER)' FILLET_JOBS=$(or $(JOBS),1) FILLET_TIMEOUT=$(or $(TIMEOUT),180) cargo test --release -p cad-features --test fillet_matrix -- --ignored --exact fillet_matrix --nocapture

fillet-matrix-accept: ## the same, its results recorded as the baseline
	FILLET_ACCEPT=1 FILLET_FILTER='$(FILTER)' FILLET_JOBS=$(or $(JOBS),1) FILLET_TIMEOUT=$(or $(TIMEOUT),180) cargo test --release -p cad-features --test fillet_matrix -- --ignored --exact fillet_matrix --nocapture

fillet-review:    ## the same, with each case's part before, the edges picked and what was built (or what OCCT built and was refused) to turn in a browser: open target/fillet-review/index.html
	FILLET_REVIEW=1 FILLET_FILTER='$(FILTER)' FILLET_JOBS=$(or $(JOBS),4) FILLET_TIMEOUT=$(or $(TIMEOUT),180) cargo test --release -p cad-features --test fillet_matrix -- --ignored --exact fillet_matrix --nocapture

sketch-matrix:    ## every kind of sketch curve with every relation and tool, measured (tests/sketch_matrix.rs); the whole of it in target/sketch-matrix.md, every pick with every pick and relation in target/sketch-relations.md, about a minute, release
	cargo test --release -p cad-kernel --test sketch_matrix -- --include-ignored every_curve

opens:            ## what a double-click on a face opens, every kind of feature and every situation checked face by face (crates/cad-engine/tests/opens); the table in target/opens.md, about 6 s, release
	cargo test --release -p cad-engine --test opens

fmt:
	cargo fmt --all

# chunks_exact reads as well as as_chunks, which Rust 1.99 asks for; an older
# clippy does not know that lint's name.
ALLOWED = -A unknown_lints -A clippy::chunks_exact_to_as_chunks
clippy:
	cargo clippy --workspace --exclude cad-ui --exclude cad-app $(NOT_OCCT) --all-targets -- -D warnings $(ALLOWED)

lint: fmt clippy

app:              ## the application on the app's engine: the engine built (release), then the app (dev build)
	cargo build --release -p cad-engine
	cargo build -p pdm-link
	CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE) CAD_LINK=$(CURDIR)/target/debug/$(LINK_EXE)$(EXE) cargo run -p cad-app

app-release:      ## the application optimised, for trying it at full speed, on the engine built in release
	cargo build --release -p cad-engine -p pdm-link
	CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE) CAD_LINK=$(CURDIR)/target/release/$(LINK_EXE)$(EXE) cargo run --release -p cad-app

app-engine: app-release ## the same as app-release (its name from when two engines ran)

app-debug:        ## the application and its engine as dev builds: much quicker to build, a little slower to run (the dev profile is optimised, opt-level 1 and 2 for dependencies)
	cargo build -p cad-engine -p pdm-link
	CAD_ENGINE_BIN=$(CURDIR)/target/debug/cad-engine$(EXE) CAD_LINK=$(CURDIR)/target/debug/$(LINK_EXE)$(EXE) cargo run -p cad-app

run:              ## the app as it was last built in this checkout, nothing built: the newest of its release and dev builds, which finds the newest engine and link itself [ARGS="--size 1400x900"]
	@app=$$(ls -t target/release/cad$(EXE) target/debug/cad$(EXE) 2>/dev/null | head -n 1); \
	if [ -z "$$app" ]; then echo "Nothing is built in this checkout yet. Run make app or make app-release first."; exit 1; fi; \
	echo "Running $$app, built $$(date -r "$$app" '+%d %b %H:%M')"; \
	exec "$$app" $(ARGS)

install-desktop:  ## Linux: the app's name and icon in the launcher and dock, and its volastra:// links, for this user (the release build; a release installs itself, scripts/release/linux.sh)
	cargo build --release -p cad-app
	scripts/install-linux-desktop.sh target/release/cad

release:          ## the releases this Mac builds (macOS now), to target/release-dist, at Cargo.toml's version: make release [UPLOAD=1]
	scripts/release.sh $(VERSION) $(if $(UPLOAD),--upload)

server-image:     ## the PDM server's image, built in Docker from its crates alone: make server-image [PLATFORMS=linux/amd64] [IMAGE=ghcr.io/<account>/<name> VERSION=0.1.0 PUSH=1] (imbrex/HOSTING.md)
	VERSION="$(VERSION)" IMAGE="$(IMAGE)" PLATFORMS="$(PLATFORMS)" PUSH="$(PUSH)" scripts/server-image.sh

server-dev:       ## the PDM server's install on this computer, from the image built here, a local S3, its own ports: make server-dev [DEV=up|setup|logs|down|reset] (imbrex/HOSTING.md)
	IMAGE="$(IMAGE)" scripts/server-dev.sh $(or $(DEV),up)

notices:          ## the open-source software a release carries and its licences, to target/NOTICES.txt, which Show Licences opens in a build from source (scripts/release/notices.py)
	$(PYTHON) -I scripts/release/notices.py target/NOTICES.txt

app-shot:         ## the shell with the mock kernel, off-screen, 1920x1080, to target/app.png (look at it)
	cargo run -p cad-app --features harness -- --mock-kernel --offscreen --size 1920x1080 --delay-ms 1200 --screenshot target/app.png

app-script:       ## play a harness script at 1920x1080: make app-script SCRIPT=tests/app/smoke.json [THEME=everforest] [ENGINE=1: on the app's engine, not the mock]
	$(if $(ENGINE),cargo build --release -p cad-engine &&) $(if $(ENGINE),CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE)) cargo run -p cad-app --features harness -- $(if $(ENGINE),,--mock-kernel) --offscreen --size 1920x1080 --delay-ms 1200 $(if $(THEME),--theme $(THEME)) --script $(SCRIPT)

app-flow:         ## the blank part -> sketch flow and the sketch tools, PNGs in target/flow*/
	$(MAKE) app-script SCRIPT=tests/app/new-sketch.json
	$(MAKE) app-script SCRIPT=tests/app/new-sketch-extras.json THEME=everforest
	$(MAKE) app-script SCRIPT=tests/app/sketch-tools.json

sheet-proof:      ## the sheet metal part to cut and bend, on the app's engine: the part to open and its flat as a DXF, in target/sheet-proof
	cargo build --release -p cad-engine
	CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE) cargo run -q -p cad-kernel --example sheet_proof -- $(CURDIR)/target/sheet-proof

geometry:         ## the part's geometry against what was accepted, replayed with no app (tests/geometry) [FILTER=name[,name...]] [JOBS=n]
	cargo run --release -q -p cad-geometry -- run $(if $(FILTER),--filter $(FILTER)) $(if $(JOBS),--jobs $(JOBS))

velarium:         ## Velarium's tests and its scenarios: every surface a fix was made for, held together (crates/velarium/tests/scenarios); run on every change to Velarium, no asking
	cargo test --release -q -p velarium

velarium-wanted:  ## the scenarios of faults still open, each failing until it is fixed (the ignored ones)
	cargo test --release -q -p velarium --test scenarios -- --ignored

geometry-all:     ## the same with the scripts tests/geometry/slow.txt lists, which build a showcase each or a shell that takes long (shell-kept-*): about a minute and a half
	cargo run --release -q -p cad-geometry -- run --all $(if $(FILTER),--filter $(FILTER)) $(if $(JOBS),--jobs $(JOBS))

geometry-flows:   ## the same scripts through the app on its own engine, the same numbers compared [FILTER=name[,name...]] [JOBS=n]
	cargo build -p cad-app --features harness
	cargo build --release -p cad-engine
	cargo run -q -p cad-visual -- geometry $(if $(FILTER),--filter $(FILTER)) $(if $(JOBS),--jobs $(JOBS))

geometry-record:  ## play scripts through the app on its own engine and keep what they ask of it, for make geometry: FILTER=name[,name...], exact names
	cargo build -p cad-app --features harness
	cargo build --release -p cad-engine
	cargo run -q -p cad-visual -- geometry --record --filter $(FILTER) $(if $(JOBS),--jobs $(JOBS))

geometry-accept:  ## accept make geometry's last answers: CHECK=<script>, else every one that changed
	cargo run --release -q -p cad-geometry -- accept $(if $(CHECK),$(CHECK),--changed)

tool-shots:       ## a visual test per tool written from its contract: each tool's panel waiting, filled, an entry refused, one lost, one changed, on the app's engine, to target/visual-tools (looked at when a tool or the panel changes; no picture held) [FILTER=tool-fillet,...]
	cargo build -p cad-app --features harness
	cargo build --release -p cad-engine
	cargo run -q -p cad-visual -- --suite tools run --engine all $(if $(FILTER),--filter $(FILTER))

render:           ## the renderer's pictures against the accepted ones: a generated part in every look, no window, nothing but the renderer can change them (crates/cad-render/tests/pictures.rs)
	cargo test -p cad-render --test pictures

render-accept:    ## take this run's pictures as accepted, once they look right: SHOT=name[,name...], else all
	CAD_RENDER_ACCEPT=$(if $(SHOT),$(SHOT),all) cargo test -p cad-render --test pictures

ext-test:         ## the extensions' own tests (extensions/*/tests; Flow runs OpenFOAM when it is installed)
	@for d in extensions/*/tests; do $(PYTHON) -I -m unittest discover -s $$d -p 'test_*.py' -v || exit 1; done

FLIGHT_RECORDING = extensions/flow/recordings/flying-wing-analysis
flight-recording: ## record Flow's Flight Analysis of the surface showcase anew: the app on its own engine, the real programs (flow5, AVL), into $(FLIGHT_RECORDING)
	rm -rf $(FLIGHT_RECORDING).new
	cargo build --release -p cad-engine
	CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE) CAD_EXTENSION_REPLAY=0 CAD_FLOW_RECORD="$(CURDIR)/$(FLIGHT_RECORDING).new" \
	  cargo run -p cad-app --features harness -- --offscreen --size 1920x1080 --delay-ms 1200 \
	  --script tests/app/flight-recording.json
	@test -f $(FLIGHT_RECORDING).new/meta.json || { echo "no recording was made: target/flight-recording.png shows why"; exit 1; }
	rm -rf $(FLIGHT_RECORDING) && mv $(FLIGHT_RECORDING).new $(FLIGHT_RECORDING)
	@cat $(FLIGHT_RECORDING)/meta.json

occt:             ## build the app's OCCT, which its own engine links: occt/REF + occt/patches, in ../OCCT (occt/README.md)
	./scripts/build-occt.sh

kernel-bench:     ## how fast the engine builds and rebuilds the showcases and a big part (a measurement)
	cargo build --release -p cad-engine
	cargo test -q -p cad-kernel --test bench -- --ignored --nocapture

perf:             ## the performance suite on a generated big part, release build: every step within its budget [FILTER=name]
	$(PYTHON) scripts/perf.py

big-part:         ## a generated big part, an aircraft of ~290 bodies, to target/big-part.step (BIG_PART_SCALE=2 for more)
	cargo run --release -q -p cad-occt --example big_part -- $(CURDIR)/target/big-part.step

perf-part:        ## a generated part of 92 features and 82 sketches, a plate of 3,000 edges, to target/perf-part.volapart
	cargo build --release -p cad-engine
	CAD_ENGINE_BIN=$(CURDIR)/target/release/cad-engine$(EXE) cargo run --release -q -p cad-kernel --example perf_part -- $(CURDIR)/target/perf-part.volapart

clean-builds:     ## delete old copies from every checkout's build folder, and all that was built in merged worktrees nobody is in [DRY=1 to list, DAYS=3]
	$(PYTHON) -I scripts/builds.py clean $(if $(DRY),--dry-run) $(if $(DAYS),--days $(DAYS))

seed-build:       ## start this worktree with the third-party crates another checkout has built (a new worktree does it itself)
	$(PYTHON) -I scripts/builds.py seed

build-limit:      ## once a machine: one limit on the compilers running, across every worktree (CAD_BUILD_SLOTS sets it)
	$(PYTHON) -I scripts/builds.py limit

ci: check test clippy
