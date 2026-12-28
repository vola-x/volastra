# Releases and reviews

A release marks a version as final and gives it a revision, such as B. It can never change
after that. To carry on, start a new branch from it.

There are two levels: **Prototype**, for trying out, and **Production**. The same version
can go from one to the other.

## Releasing

1. Commit your changes.
2. Choose **Release…** and the level.
3. Read the list. It shows everything the item uses and the revision each will get. Fix
   what it says must be fixed, such as a part that is not released yet. You can release that
   part along with this one.
4. Press **Release**, or **Submit for Review** if your organisation requires approval.

If the part has configurations, each one is built first. If one fails, nothing is released
and Imbrex says why.

## Reviewing

**Waiting for My Review** lists what needs your approval. A review shows the new version
beside the last release, with what changed. **Approve** it, or **Reject…** it with a comment.

## Files made for you

Each release gets a STEP file for a part or an assembly, a PDF and a DXF for a drawing, and
pictures. They are made in the background. **Release Queue** shows how far they are, and
**Save Output…** saves them.

## Afterwards

- **Compare with Previous Revision** shows what changed.
- **Make Obsolete…** marks a release as no longer to be used, and asks why.

An admin sets the revision scheme, and how many people must approve, in **Organisation
Settings** or for one project.
