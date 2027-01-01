# Imbrex

Imbrex keeps an organisation's parts, assemblies and drawings in one place, with every
version of each. It is optional. Volastra works with ordinary files without it.

## Connecting

Turn it on in **Settings › Imbrex**, then:

- **sign in** to your organisation's server, or paste the invitation you were sent
- **set one up**: on this computer, on DigitalOcean, or on a Linux server of your own. See
  [HOSTING.md](../imbrex/HOSTING.md)

On DigitalOcean, **Set Up in the Cloud** asks what the server should have, where it runs and
who you are, with what it costs a month. Last, it asks for an access token of yours, and lists
only the scopes your choices need. Any that the token you paste is missing turn red.

If DigitalOcean manages your domain's DNS, Volastra can add the DNS record too. Otherwise,
choose **I'll add it myself**, and it shows you the record to add.

If the setup stops, **Retry** tries the part that failed again and continues from there.

Volastra can delete the server again, with everything else it created in your DigitalOcean
account, and nothing it did not. Use **Delete Server…** in **Organisation Settings › Server**,
on the computer that set it up, or **Cancel and Delete** when a setup fails. This needs a token
with the delete scopes. Turn on **Let Volastra delete the server later** while you set up, and
the token is saved in the keychain for it. Otherwise, Volastra asks for one then, and forgets
it afterwards.

## Updating the server

**Settings › Imbrex** says how the server's version stands beside your Volastra:

- **Up to date**: nothing to do.
- **Update available**: the server is older, and everything still works.
- **Update required**: the server is too old for this Volastra. Sync is off until an admin
  updates it.

An admin clicks **Update Server…**, in Settings or on the **Server** page of Organisation
Settings. The database is copied first. If the new version does not start, the earlier one is
put back with everything as it was.

Everyone connected is told when an update begins and when it ends. They can keep working
meanwhile, and sync resumes on its own.

A server you set up on a Linux machine of your own needs the updater added once:
[Hosting Imbrex](../imbrex/HOSTING.md) says how. Until then, it is updated on the machine.

## Who can do what

An admin invites people, makes projects and sets who can do what in **Organisation
Settings**.

## Finding things

- **Find in Imbrex** (⇧⌘O) searches names, part numbers and properties in every project you
  are in. A search can be saved as a **smart bookmark**.
- The **Imbrex tab** shows projects, bookmarks, what you have locked, and each item's
  versions, where it is used and what it contains.
- **Browse**, in the right panel, inserts parts into the open assembly.
- ⌘K finds items as well as commands.

Bookmarks work like folders, but an item can be in several.

## Changing something

1. **Add to Imbrex** puts a file there for the first time. The file itself is moved out of
   its folder, so that nobody edits the old copy by mistake.
2. **Lock** it. Only you can change it until you unlock it. Other people can still open it,
   and can ask you to unlock it.
3. Work and save as usual.
4. **Commit…** (⌥⌘S) sends your changes as a new version, with a message saying what
   changed. **Commit All…** does the same for everything you have changed.

A committed version never changes, and you can open any of them again.

## Branches

A branch is a separate line of work on an item, such as trying a longer flange without
disturbing the original. **New Branch…** starts one from any version. The graph in **This
Part** shows them all. To bring one back, see
[Comparing and merging](imbrex-merge.md).

## What an assembly or drawing uses

Each component either **follows** its part, so you get new versions as they come, or is
**pinned** to one version. Click the mark on its row to choose. When a part has a newer
release, the row says so.

## Working offline

Anything already downloaded still opens, and you can carry on with what you have locked.
Commit when you are connected again.
