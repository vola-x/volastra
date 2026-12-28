# Flow's visual scripts

Flow's own scripts: they open Flow on the showcase, replay its
recorded runs and capture what the app draws of it, written as the app's in
`tests/visual/` are (read `tests/visual/README.md`). Nothing holds a capture to an
accepted picture.

```sh
make app-script SCRIPT=extensions/flow/visual/flow-setup.json   # play one and look
cargo run -q -p cad-visual -- --suite flow run             # play them all, captures in target/visual-flow/actual
```

The second needs the app built with the harness
(`cargo build -p cad-app --features harness`). Files a script opens are in
`files/`.

Some sleeps (`wait_ms`) stay after Flow's commands: Flow answers a
command and goes on working on its own threads (weighing the part,
cutting and balancing the wing, adding an analysis), which the harness
does not see as busy, so a script without them acts before Flow is done.
For the same reason the suite plays 3 at a time, not the app's two
thirds of the cores: at 8 the sleeps were too short.
