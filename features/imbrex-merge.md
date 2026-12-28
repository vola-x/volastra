# Comparing and merging

## Comparing two versions

Select a version in the item's graph and choose **Compare…**. The older is on the left and
the newer on the right.

- **Simple** lists the features, bodies, variables and properties that differ.
- **Detailed** shows every feature with its settings, and each sketch as it was and as it is.

⌥-click another version to compare with that one instead.

An assembly also shows which version of each part it used. A drawing compares only its
properties. An algorithmic part compares its script line by line.

## Merging a branch

Merging brings the work on one branch into another. It works for parts, assemblies,
drawings and algorithmic parts.

1. Commit your changes on both branches. Anything not committed is left out.
2. Choose **Merge Branch…** and the two branches. The branch you merge into is locked to
   you.
3. Volastra shows the branch you merge into, the merged result and the other branch. Changes made
   on only one branch are already in.
4. Where both branches changed the same thing, there is a **conflict**. Select the side to
   keep, or **Use Both** where that is offered. The model rebuilds as you choose.
5. Press **Finish Merge**. The merged model opens for you to check, and nothing is sent yet.
6. Fix anything that does not build, then **Commit**. **Back to Merge** returns to your
   choices.

**Cancel Merge** leaves both branches as they were.

Display states, groups, folders, saved sections and reference images are not merged. They
stay as they are on the branch you merge into.
