"""Finding OpenFOAM and running its programs, cancellably.

Responsibilities:

- ``Foam.locate``: find an ``openfoam`` launcher: ``CAD_OPENFOAM`` (the
  launcher, or the app it is in: Settings › Flow passes what the user
  picked there), then
  ``openfoam`` on PATH, then the places Homebrew puts it, then the newest
  ``/Applications/OpenFOAM-v*.app``. An app started from the Finder has
  PATH=/usr/bin:/bin:/usr/sbin:/sbin, so the explicit places matter.
- ``Foam.environment``: OpenFOAM's environment, captured once by running
  the launcher (which mounts the app's disk image and sources
  ``etc/bashrc``) and reused for every program after. Each launcher call
  costs ~1.3 s (35 s the first time after boot, to mount the image); a
  study runs eight or so programs, so one capture saves ~10 s a run.
- ``run_program``: one program in its own session (process group), its
  output teed to a log file and handed line by line to a callback, killed
  with all its descendants (``mpirun``'s ranks included) when ``cancel``
  is set.
- ``Cancelled`` and ``RunFailed``: how a run ends when it does not finish.
- ``case_folder``: where a case can run (OpenFOAM refuses some paths).

The messages here are the user's: they say OpenFOAM (the product the user
installs), never the names of its programs.
"""

from __future__ import annotations

import glob
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import Callable, Dict, List, Optional

MISSING_MESSAGE = (
    ("The wind tunnel needs OpenFOAM, a free program that is not included with Flow and "
     "is not installed on this computer.")
)

# How to get it, in plain words: an install card, not a
# banner of commands.
INSTALL_STEPS = (
    ("Download OpenFOAM for macOS from openfoam.com, or run \"brew install "
     "gerlero/openfoam/openfoam\" in Terminal. Run becomes available when it is "
     "installed. If it is not in Applications, set its location in Settings › Flow.")
)

_HOMEBREW = ("/opt/homebrew/bin/openfoam", "/usr/local/bin/openfoam")
_APPS = "/Applications/OpenFOAM-v*.app/Contents/Resources/etc/openfoam"


class Cancelled(Exception):
    """The run was cancelled; nothing is left running."""


class RunFailed(Exception):
    """The run failed. ``message`` is in plain words for the user;
    ``log_path`` is the log that says why, for whoever looks deeper."""

    def __init__(self, message: str, log_path: Optional[str] = None):
        super().__init__(message)
        self.message = message
        self.log_path = log_path

    def __str__(self) -> str:
        if self.log_path:
            return "%s (log: %s)" % (self.message, self.log_path)
        return self.message


def usable_folder(path: str) -> bool:
    """Whether OpenFOAM can run a case in ``path``: its programs stop at
    once in a folder whose real path has a space or a quote in it (its
    file names may not, and the debug level it ships with makes that
    fatal). macOS keeps an app's data in ``~/Library/Application
    Support``, so the studies' own folder never can."""
    return not any(c.isspace() or c in "\"'" for c in os.path.realpath(path))


def case_folder(preferred: str, key: str) -> str:
    """Where a study's case runs: ``preferred`` when OpenFOAM can use it,
    else a folder named after ``key`` in the system's temporary folder
    (on macOS a per-user folder under /var/folders). Only a run's results
    are kept, so the case can live anywhere; the study's folder holds
    them either way."""
    if usable_folder(preferred):
        return os.path.abspath(preferred)
    name = re.sub(r"[^A-Za-z0-9_.-]", "_", key) or "study"
    return os.path.join(tempfile.gettempdir(), "cad-flow", name)


def _version_key(path: str):
    m = re.search(r"OpenFOAM-v(\d+)", path)
    return int(m.group(1)) if m else -1


def _executable(path: Optional[str]) -> bool:
    return bool(path) and os.path.isfile(path) and os.access(path, os.X_OK)


def _app_launcher(path: str) -> str:
    """An OpenFOAM app (``OpenFOAM-v2606.app``, as Settings › Flow may
    have it) to the launcher in it; anything else as is."""
    if path.endswith(".app") and os.path.isdir(path):
        return os.path.join(path, "Contents", "Resources", "etc", "openfoam")
    return path


# How long ``Foam.located`` trusts what it last found, seconds.
LOCATE_AGAIN = 5.0


class Foam:
    """A located OpenFOAM: its launcher and its version (e.g. "v2606")."""

    # what ``located`` last found, and when (``time.monotonic``)
    _located: "Optional[tuple]" = None

    def __init__(self, launcher: str, version: str = ""):
        self.launcher = launcher
        self.version = version or self._guess_version(launcher)
        self._env: Optional[Dict[str, str]] = None
        self._lock = threading.Lock()

    def __repr__(self) -> str:
        return "Foam(%r, %r)" % (self.launcher, self.version)

    @staticmethod
    def _guess_version(launcher: str) -> str:
        # The app's name carries it ("OpenFOAM-v2606.app"): no need to run
        # anything (the first launcher call after boot takes 35 s).
        real = os.path.realpath(launcher)
        m = re.search(r"OpenFOAM-(v\d+)", real)
        return m.group(1) if m else ""

    @staticmethod
    def located() -> "Optional[Foam]":
        """``locate``, looked again at most every few seconds: the panels
        ask it each time they are drawn (Run greyed without it)."""
        now = time.monotonic()
        cached = Foam._located
        if cached is not None and now - cached[0] < LOCATE_AGAIN:
            return cached[1]
        found = Foam.locate()
        Foam._located = (now, found)
        return found

    @staticmethod
    def locate() -> "Optional[Foam]":
        """The OpenFOAM to use, or None (then show ``MISSING_MESSAGE``)."""
        override = os.environ.get("CAD_OPENFOAM")
        if override:
            # An override that is wrong is not silently replaced by another.
            override = _app_launcher(override)
            return Foam(override) if _executable(override) else None
        candidates: List[str] = []
        on_path = shutil.which("openfoam")
        if on_path:
            candidates.append(on_path)
        candidates.extend(_HOMEBREW)
        candidates.extend(sorted(glob.glob(_APPS), key=_version_key, reverse=True))
        for path in candidates:
            if _executable(path):
                return Foam(path)
        return None

    def environment(self, refresh: bool = False) -> Dict[str, str]:
        """OpenFOAM's environment, captured once (thread-safe).

        Captured by the interpreter running this code, started from the
        launcher's shell, as JSON: values may hold newlines, and ``env -0``
        is not on every macOS.
        """
        with self._lock:
            if self._env is not None and not refresh:
                project = self._env.get("WM_PROJECT_DIR", "")
                if project and os.path.isdir(project):
                    return self._env
            script = (
                'exec "$CAD_FLOW_PYTHON" -I -c '
                '"import os, json, sys; json.dump(dict(os.environ), sys.stdout)"'
            )
            env = dict(os.environ)
            env["CAD_FLOW_PYTHON"] = sys.executable
            proc = subprocess.run(
                [self.launcher, "-c", script],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=env,
                timeout=180,
            )
            if proc.returncode != 0:
                # what it said goes in a log, one click away (Show Log),
                # not into the panel
                log = tempfile.NamedTemporaryFile(
                    "wb", prefix="openfoam-start-", suffix=".log", delete=False)
                with log:
                    log.write(proc.stderr or b"OpenFOAM said nothing.\n")
                raise RunFailed(
                    "OpenFOAM is installed but could not be started. Click Show Log to see why.",
                    log.name,
                )
            captured = json.loads(proc.stdout.decode("utf-8"))
            captured.pop("CAD_FLOW_PYTHON", None)
            if not self.version:
                api = captured.get("WM_PROJECT_VERSION", "")
                self.version = api if api.startswith("v") or not api else "v" + api
            self._env = captured
            return captured

    def which(self, program: str) -> str:
        """The full path of an OpenFOAM program (or ``mpirun``)."""
        env = self.environment()
        found = shutil.which(program, path=env.get("PATH", ""))
        if not found:
            raise RunFailed("OpenFOAM is not complete. One of its programs is missing.")
        return found


def descendants(root: int) -> List[int]:
    """Every process below ``root``, from ``ps`` (no psutil)."""
    try:
        out = subprocess.run(
            ["/bin/ps", "-A", "-o", "pid=,ppid="],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=10,
        ).stdout.decode()
    except (OSError, subprocess.SubprocessError):
        return []
    children: Dict[int, List[int]] = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 2:
            pid, ppid = int(parts[0]), int(parts[1])
            children.setdefault(ppid, []).append(pid)
    found: List[int] = []
    todo = [root]
    while todo:
        p = todo.pop()
        for c in children.get(p, []):
            found.append(c)
            todo.append(c)
    return found


def kill_tree(proc: "subprocess.Popen", grace: float = 3.0) -> None:
    """Stop ``proc`` and everything it started.

    SIGTERM first, to the process group and to every descendant found by
    walking the process table (``mpirun`` may put its ranks in groups of
    their own, and a SIGKILLed ``mpirun`` would orphan them), then SIGKILL
    whatever is still there after ``grace`` seconds.
    """
    pids = [proc.pid] + descendants(proc.pid)
    groups = set()
    for pid in pids:
        try:
            groups.add(os.getpgid(pid))
        except OSError:
            pass
    for sig in (signal.SIGTERM, signal.SIGKILL):
        for pgid in groups:
            if pgid > 1 and pgid != os.getpgrp():
                try:
                    os.killpg(pgid, sig)
                except OSError:
                    pass
        for pid in pids:
            try:
                os.kill(pid, sig)
            except OSError:
                pass
        if sig == signal.SIGTERM:
            deadline = time.monotonic() + grace
            while time.monotonic() < deadline:
                if proc.poll() is not None and not _alive(pids):
                    return
                time.sleep(0.05)
            # anything started since the first look goes too
            pids = list(dict.fromkeys(pids + descendants(proc.pid)))
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass


def _alive(pids: List[int]) -> bool:
    for pid in pids:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            continue
        except OSError:
            return True
        # a zombie child of ours still answers; reap if we can
        try:
            done, _ = os.waitpid(pid, os.WNOHANG)
            if done == pid:
                continue
        except ChildProcessError:
            pass
        return True
    return False


def run_program(
    argv: List[str],
    cwd: str,
    env: Dict[str, str],
    log_path: str,
    cancel: threading.Event,
    on_line: Optional[Callable[[str], None]] = None,
) -> int:
    """Run one program to its end and return its exit status.

    Its stdout and stderr go, merged, to ``log_path`` and line by line to
    ``on_line``. It runs in a session of its own so that a cancel kills it
    and all it started; raises ``Cancelled`` when ``cancel`` is set, after
    nothing is left running.
    """
    if cancel.is_set():
        raise Cancelled()
    with open(log_path, "ab") as log:
        log.write(("$ %s\n" % " ".join(argv)).encode())
        log.flush()
        proc = subprocess.Popen(
            argv,
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
        watcher_done = threading.Event()

        def watch():
            # Cancel is checked here, not between lines: a program can be
            # silent for a long time.
            while not watcher_done.wait(0.1):
                if cancel.is_set():
                    kill_tree(proc)
                    return

        watcher = threading.Thread(target=watch, name="flow-cancel", daemon=True)
        watcher.start()
        try:
            assert proc.stdout is not None
            for raw in iter(proc.stdout.readline, b""):
                log.write(raw)
                if on_line is not None and not cancel.is_set():
                    try:
                        on_line(raw.decode("utf-8", "replace").rstrip("\n"))
                    except Exception:  # a bad callback must not hang the run
                        log.write(b"[flow] progress callback failed\n")
            status = proc.wait()
        finally:
            watcher_done.set()
            watcher.join()
            if proc.poll() is None:
                kill_tree(proc)
            if proc.stdout is not None:
                proc.stdout.close()
        if cancel.is_set():
            # the watcher may have raced the end of the program
            if proc.poll() is None or _alive(descendants(proc.pid)):
                kill_tree(proc)
            raise Cancelled()
        return status
