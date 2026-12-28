"""Finding OpenFOAM, and running programs that a cancel really stops (with
stand-in programs: no OpenFOAM needed)."""

from __future__ import annotations

import os
import stat
import sys
import tempfile
import threading
import time
import unittest

import helpers  # noqa: F401

from flow.foam import INSTALL_STEPS, MISSING_MESSAGE, Cancelled, Foam, case_folder, run_program, usable_folder


def alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    try:
        done, _ = os.waitpid(pid, os.WNOHANG)
        return done != pid
    except ChildProcessError:
        return True


class Locate(unittest.TestCase):
    def setUp(self):
        self.saved = os.environ.get("CAD_OPENFOAM")
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def tearDown(self):
        if self.saved is None:
            os.environ.pop("CAD_OPENFOAM", None)
        else:
            os.environ["CAD_OPENFOAM"] = self.saved

    def test_override(self):
        path = os.path.join(self.tmp.name, "OpenFOAM-v2512.app", "openfoam")
        os.makedirs(os.path.dirname(path))
        with open(path, "w") as f:
            f.write("#!/bin/sh\n")
        os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
        os.environ["CAD_OPENFOAM"] = path
        foam = Foam.locate()
        self.assertIsNotNone(foam)
        self.assertEqual(foam.launcher, path)
        self.assertEqual(foam.version, "v2512")

    def test_an_app_picked_in_settings_is_its_launcher(self):
        # Settings › Flow's Browse… picks the app
        app = os.path.join(self.tmp.name, "OpenFOAM-v2606.app")
        path = os.path.join(app, "Contents", "Resources", "etc", "openfoam")
        os.makedirs(os.path.dirname(path))
        with open(path, "w") as f:
            f.write("#!/bin/sh\n")
        os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
        os.environ["CAD_OPENFOAM"] = app
        foam = Foam.locate()
        self.assertIsNotNone(foam)
        self.assertEqual(foam.launcher, path)
        self.assertEqual(foam.version, "v2606")

    def test_a_wrong_override_is_not_replaced(self):
        os.environ["CAD_OPENFOAM"] = os.path.join(self.tmp.name, "nothing-here")
        self.assertIsNone(Foam.locate())

    def test_missing_message_says_how(self):
        # what is missing in plain words, then how to get it (an install
        # card)
        self.assertIn("OpenFOAM", MISSING_MESSAGE)
        self.assertNotIn("brew", MISSING_MESSAGE)
        self.assertIn("brew install gerlero/openfoam/openfoam", INSTALL_STEPS)


# A stand-in for mpirun: it starts a "rank" in a session of its own (as
# Open MPI may), prints, and waits.
LAUNCHER = r"""
import os, subprocess, sys, time
rank = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"], start_new_session=True)
print("rank", rank.pid, flush=True)
for i in range(600):
    print("Time = %d" % i, flush=True)
    time.sleep(0.1)
"""


class RunProgram(unittest.TestCase):
    def test_lines_log_and_status(self):
        with tempfile.TemporaryDirectory() as d:
            log = os.path.join(d, "log.test")
            lines = []
            status = run_program(
                [sys.executable, "-c", "import sys; print('one'); print('two'); sys.exit(3)"],
                d, dict(os.environ), log, threading.Event(), lines.append,
            )
            self.assertEqual(status, 3)
            self.assertEqual(lines, ["one", "two"])
            with open(log) as f:
                text = f.read()
            self.assertIn("one\ntwo\n", text)

    def test_cancel_kills_the_program_and_what_it_started(self):
        with tempfile.TemporaryDirectory() as d:
            cancel = threading.Event()
            pids = []
            seen = []

            def on_line(line):
                seen.append(line)
                if line.startswith("rank "):
                    pids.append(int(line.split()[1]))
                if len(seen) == 5:
                    cancel.set()

            t = time.monotonic()
            with self.assertRaises(Cancelled):
                run_program([sys.executable, "-c", LAUNCHER], d, dict(os.environ),
                            os.path.join(d, "log"), cancel, on_line)
            took = time.monotonic() - t
            self.assertLess(took, 8.0)
            self.assertEqual(len(pids), 1)
            deadline = time.monotonic() + 5
            while alive(pids[0]) and time.monotonic() < deadline:
                time.sleep(0.05)
            self.assertFalse(alive(pids[0]), "the program's own child outlived the cancel")

    def test_cancelled_before_start(self):
        cancel = threading.Event()
        cancel.set()
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(Cancelled):
                run_program([sys.executable, "-c", "print(1)"], d, dict(os.environ), os.path.join(d, "log"), cancel)


class CaseFolder(unittest.TestCase):
    """OpenFOAM stops at once in a folder with a space in its path, and
    the studies live in ~/Library/Application Support."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def test_a_folder_without_a_space_is_used_as_it_is(self):
        d = os.path.join(self.tmp.name, "studies", "abc", "case")
        self.assertTrue(usable_folder(d))
        self.assertEqual(case_folder(d, "abc"), d)

    def test_a_folder_with_a_space_runs_in_the_temporary_folder(self):
        d = os.path.join(self.tmp.name, "Application Support", "studies", "abc", "case")
        self.assertFalse(usable_folder(d))
        got = case_folder(d, "abc")
        self.assertTrue(usable_folder(got), got)
        self.assertEqual(got, os.path.join(tempfile.gettempdir(), "cad-flow", "abc"))

    def test_quotes_count_too_and_the_key_is_made_a_name(self):
        self.assertFalse(usable_folder(os.path.join(self.tmp.name, "The developer's parts")))
        got = case_folder(os.path.join(self.tmp.name, "a b"), "../x y")
        self.assertEqual(os.path.basename(got), ".._x_y")
        self.assertEqual(os.path.dirname(got), os.path.join(tempfile.gettempdir(), "cad-flow"))

    def test_a_link_is_judged_by_where_it_leads(self):
        real = os.path.join(self.tmp.name, "Application Support")
        os.makedirs(real)
        link = os.path.join(self.tmp.name, "plain")
        os.symlink(real, link)
        self.assertFalse(usable_folder(os.path.join(link, "case")))


if __name__ == "__main__":
    unittest.main()
