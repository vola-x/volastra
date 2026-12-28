#!/bin/sh
# Every file and folder panel shows hidden folders. gpui-ce's
# prompt_for_paths and prompt_for_new_path cannot, so a part, a store or a
# cache under a folder whose name starts with a dot (a worktree's
# .worktrees, ~/.local) could not be reached. path_pick.rs opens the
# system's panels with them shown; fails on gpui's panels anywhere else.
set -eu
cd "$(dirname "$0")/.."

hits=$(grep -rnE 'prompt_for_paths|prompt_for_new_path' crates extensions tools --include='*.rs' \
    | grep -v '^crates/cad-ui/src/path_pick.rs:' || true)

if [ -n "$hits" ]; then
    echo "check-panels: a panel that hides folders whose names start with a dot:"
    echo "$hits"
    echo "Use path_pick's choose_files, choose_folder or choose_new_path."
    exit 1
fi
echo "check-panels: ok"
