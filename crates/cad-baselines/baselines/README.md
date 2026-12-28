# The engine's answers, kept

What the engine gives for the cases in `../cases`: a file to a suite, a line to a
case. `make baselines` compares. When a change moves an answer on purpose, `make
baselines-record` prints every difference and keeps the new answers: read them, and
say in the commit message why they are right.

`speed.json` holds how long some operations took on one Mac (`make
baselines-speed`).

The cases are made up for these tests, but for one file: `../cases/joints.json` holds
the example assemblies of OndselSolver
(https://github.com/Ondsel-Development/OndselSolver), under the GNU LGPL, version
2.1, copyright (c) 2023 Ondsel, Inc.
