# Algorithmic parts

A part written as a script instead of drawn. The same script and arguments always make the
same part.

Choose **New Algorithmic Part** on the start page. It opens with a script that already
works. The file is plain text (`.volascript`), written in Ruby.

## Working on it

- **Run Script** (⌘R) builds the part. Esc stops it.
- If a line fails, it is marked with the reason, and the view shows the part up to there.
- **Build to Here** builds only as far as the line the cursor is on.
- Click something in the view while typing to put it in the script. Double-click a face to
  go to the line that made it.
- You can edit the file in any other editor. The part rebuilds when you save.

The script lists its arguments, and the **Arguments** panel has a control for each. Change
them to see another version of the part.

Type `volastra help algorithmic` in the [Terminal](terminal-and-agents.md) for every function a
script can use.

## Using it elsewhere

- **In an assembly**, each copy has its own arguments. Click the label on its row to change
  them.
- **In another part**, use [Import](files.md) and set the arguments there.

Sheet metal and freehand sketching cannot be scripted.
