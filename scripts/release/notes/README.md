# Release notes

One file for each version, such as `0.1.2-beta.md`. The app shows it in What's New, and the
release's page on GitHub starts with it. Keep only the lists that have something in them:

```md
## New Features
- **Hole callouts**: Click a hole in a drawing to add its size, depth and thread

## Minor Updates
- Press F2 to rename a sketch

## Bug Fixes & Misc
- No more dark stripes in section views where bodies touch
```

- **New Features** are what someone would install the version for. Three at most, and many
  versions have none.
- **Minor Updates** are smaller things someone can now do, or that now work better.
- **Bug Fixes & Misc** is the rest, and starts folded in the app.

## Writing them

The reader uses the app, has a minute, and has never seen the code. Write what you would say to
them across a table.

- **One line each, one thing each.** If it needs a second sentence, it says too much.
- **Say what they can do now, or what no longer goes wrong.** Not how, and not why.
- **Leave out what nobody would notice.** Ten changes to one tool are one line. A fix to
  something that was never released is none.
- **Use the names on screen**, and everyday words for the rest.
- **Don't sell it.** No "powerful", "seamless", "improved experience" or "various fixes".
- No full stop at the end.

| not | but |
|---|---|
| Enhanced the robustness of Combine operations that reference patterned bodies when the instance count is reduced | Combine no longer fails when you lower a pattern's count |
| Added support for automatic in-app updates, allowing users to seamlessly stay up to date | New versions download by themselves and install when you click Restart to Update |
| Various performance improvements | (say what is faster, or leave it out) |

## Checking them

```sh
python3 -I scripts/release/notes.py <version>               # refuses what breaks the rules, prints the rest
python3 -I scripts/release/notes.py <version> --mark <code>
```

The writer knows too much to see what is unclear. Before the notes are marked, someone who did
not write them, or an agent started for this alone, reads what the first command prints and
nothing else, and rewrites whatever does not sound like a person talking to a person. Then check
that each line is still true.

`--mark` takes the code the first command ends with. It is made from the text, so a line changed
afterwards has to be read again. A version whose notes are not marked can be neither uploaded nor
listed.
