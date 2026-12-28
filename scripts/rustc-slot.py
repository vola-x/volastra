#!/usr/bin/env python3
"""Cargo's rustc-wrapper: one limit on the compilers running, whichever
worktree's cargo started them.

Each cargo limits only itself, so builds in several worktrees at once start
several times as many compilers as the machine has memory for, and it swaps.
A compiler waits here for one of a fixed number of slots, then becomes rustc.

A slot is a file locked for as long as the compiler runs. The system drops the
lock when the process ends, however it ends, so none is ever left taken.
CAD_BUILD_SLOTS sets the number; `make build-limit` turns this on.
"""

import os
import sys
import time

GIB = 2**30
# What a large crate of ours takes to compile, about
MEMORY_EACH = 4 * GIB


def slots():
    try:
        return max(1, int(os.environ["CAD_BUILD_SLOTS"]))
    except (KeyError, ValueError):
        memory = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
        return max(2, min(os.cpu_count() or 2, memory // MEMORY_EACH))


def compiles(args):
    """Whether rustc is asked to build a crate, not only about itself (its
    version, what a target has), which cargo asks before anything else."""
    if "--crate-name" not in args:
        return False
    return args[args.index("--crate-name") + 1 :][:1] != ["___"]


def take_slot():
    import fcntl

    # One folder for every worktree: the config names this file in the main checkout
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    folder = os.path.join(root, "target", "build-slots")
    os.makedirs(folder, exist_ok=True)
    files = [
        os.open(os.path.join(folder, str(n)), os.O_RDWR | os.O_CREAT, 0o644)
        for n in range(slots())
    ]
    while True:
        for file in files:
            try:
                fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                continue
            # Kept open through exec, and with it the lock
            os.set_inheritable(file, True)
            return
        time.sleep(0.05)


def main():
    command = sys.argv[1:]
    if not command:
        sys.exit("rustc-slot.py is run by cargo, as its rustc-wrapper")
    if compiles(command):
        try:
            take_slot()
        except (ImportError, OSError):
            pass  # a build without the limit is better than none
    os.execvp(command[0], command)


main()
