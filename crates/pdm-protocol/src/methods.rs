//! The methods the app calls, over the WebSocket or `POST /v1/call/<name>`:
//! each a type naming its wire name (`area.verb`, as the kernel's), its
//! params and its result, so a client calls `call::<TakeLock>(...)` and gets
//! a [`Lock`] back. The names are spelled here and nowhere else.

use crate::*;

/// A method: its name on the wire, what it takes and what it answers.
pub trait Method {
    const NAME: &'static str;
    type Params: Serialize + serde::de::DeserializeOwned + Send + 'static;
    type Result: Serialize + serde::de::DeserializeOwned + Send + 'static;
}

/// The params of a method that takes none: `{}`, or nothing at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoParams {}

/// The result of a method that answers nothing but that it was done: `{}`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnDevice {
    pub device: DeviceId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnProject {
    pub project: ProjectId,
}

/// A project, or none: the org's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaybeProject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnItem {
    pub item: ItemId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnVersion {
    pub version: VersionId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBranch {
    pub branch: BranchId,
}

/// Asking a branch's holder something, with a word of one's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub branch: BranchId,
    #[serde(default)]
    pub message: String,
}

/// Versions found in the store, asked about by id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions {
    pub versions: Vec<VersionId>,
}

/// A project's items: all, or those matching `q` (words in a title, a part
/// number or a property's value), of one kind or any; [`LIST_PAGE`] at a
/// time from `offset`, so a list of any size is read whole a page after
/// another (a page shorter than that is the last).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemQuery {
    pub project: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ItemKind>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: u32,
}

/// How many items [`ListItems`] answers at most.
pub const LIST_PAGE: usize = 500;

/// Items by id ([`ItemSummaries`]), [`LIST_PAGE`] at most.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemIds {
    pub items: Vec<ItemId>,
}

/// Documents' uids ([`ItemsByUid`]), [`LIST_PAGE`] at most.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Uids {
    pub uids: Vec<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Every bookmark the caller may see, or (`only`) just that one: none when
/// it is gone, which is how a client hears of a delete
/// ([`crate::Event::BookmarksChanged`] names it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BookmarkQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<crate::BookmarkId>,
}

/// How many versions [`UnknownVersions`] takes in one call.
pub const UNKNOWN_MAX: usize = 1000;

/// What an open needs, asked for at once ([`GetClosure`]): versions, and main's
/// or branches' heads, with everything
/// they reach.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClosureAsk {
    #[serde(default)]
    pub versions: Vec<VersionId>,
    /// Heads to start from, as `follow` opens them.
    #[serde(default)]
    pub lines: Vec<LineOf>,
    /// Lines this computer holds at a version of its own (a working copy
    /// locked here, whose head the server does not move): a reference
    /// following one reaches that version, not the line's latest.
    #[serde(default)]
    pub pinned: Vec<LineHead>,
}

/// Main or a branch of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineOf {
    pub item: ItemId,
    pub line: Follow,
}

/// Main's or a branch's head as it is now; none: main has no release yet,
/// or the branch is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineHead {
    pub item: ItemId,
    pub line: Follow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionId>,
}

/// Everything an open reaches ([`GetClosure`]): each version once, with
/// its file and manifest, and the head each followed line came to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Closure {
    pub versions: Vec<Version>,
    pub heads: Vec<LineHead>,
}

/// The most versions one [`GetClosure`] answers: past it, an open is
/// refused as too big rather than left to run on.
pub const CLOSURE_MAX: usize = 20_000;

/// A file of a version in the store: its own (`item.vola`), what was kept
/// beside it (`thumbnail.png`, `features.json`) or an output.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileAt {
    pub version: VersionId,
    pub name: String,
}

/// Files to fetch from a served store ([`StoreUrls`]), at most [`URLS_MAX`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UrlsAsk {
    pub files: Vec<FileAt>,
}

/// How many files one [`StoreUrls`] answers.
pub const URLS_MAX: usize = 1000;

/// Where to GET a file from, any byte range of it, for a few minutes;
/// asked again once past them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileUrl {
    pub version: VersionId,
    pub name: String,
    pub url: String,
    /// How long it is good for, in seconds.
    pub expires_in: u64,
    /// Each piece's hash, where it was committed with them: each range
    /// checked as it lands, before the file is whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunks: Option<crate::Chunks>,
}

/// Why files go into a served store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadPurpose {
    /// A version's files, before `versions.commit` or `items.add`.
    #[default]
    Commit,
    /// A released version's output, before `outputs.set` says it is done.
    Output,
    /// A good copy of a file found bad, from this computer's cache.
    PutBack,
}

/// Files to put in a served store ([`StoreUpload`]): the project names who
/// may (an editor), since a new item and its version are not known yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadAsk {
    pub project: ProjectId,
    pub item: ItemId,
    pub version: VersionId,
    #[serde(default)]
    pub purpose: UploadPurpose,
    pub files: Vec<UploadFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadFile {
    pub name: String,
    pub file: FileRef,
    /// Its pieces' hashes, for whoever fetches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunks: Option<crate::Chunks>,
}

/// Where each file of an upload goes: one PUT, or one per part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    pub id: crate::UploadId,
    pub files: Vec<UploadTarget>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadTarget {
    pub name: String,
    /// In order; a file sent whole has one, `number` 0.
    pub parts: Vec<PartUrl>,
    /// Sent whole already, or every part (a stopped upload asked again):
    /// nothing to send.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
}

/// Bytes `from` to `from + len` of a file, PUT to `url`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartUrl {
    pub number: u32,
    pub from: u64,
    pub len: u64,
    pub url: String,
}

/// An upload's files sent ([`StoreUploaded`]): each part's ETag, as the
/// store answered its PUT, for a file sent in parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Uploaded {
    pub upload: crate::UploadId,
    pub files: Vec<UploadedFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadedFile {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub etags: Vec<String>,
}

/// `part_numbers.held`: the numbers a document gives (its own, its
/// configurations', its bodies'), and the item it is (none: one being added).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeldNumbers {
    pub numbers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
}

/// `interfaces.committed`: items a part has copies of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommittedItems {
    pub items: Vec<CopiedItem>,
}

/// An item a part has a copy of, and the part it is from: by its item where
/// the app knows it, else by its document's uid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopiedItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// Which of the part's configurations; none: its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<u64>,
    pub of: crate::InterfaceItem,
}

/// Where a [`CopiedItem`] is in Imbrex: no `item`, the part it is from is
/// not in it; no `version`, no version of that part has it as the copy is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommittedItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// The newest version that has it, and its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<(VersionId, u32)>,
}

macro_rules! method {
    ($(#[$doc:meta])* $name:ident, $wire:literal, $params:ty => $result:ty) => {
        $(#[$doc])*
        pub struct $name;

        impl Method for $name {
            const NAME: &'static str = $wire;
            type Params = $params;
            type Result = $result;
        }
    };
}

method!(
    /// Who and where the caller is.
    GetMe, "me.get", NoParams => Me
);
method!(
    /// This computer signs out: its token stops working, its connection ends.
    SignOut, "me.sign_out", NoParams => Done
);
method!(
    /// The caller's signed-in computers, newest first.
    ListDevices, "devices.list", NoParams => Vec<Device>
);
method!(
    /// Signs a computer out: the caller's own, or (org admins) anyone's.
    RevokeDevice, "devices.revoke", OnDevice => Done
);
method!(
    /// The org's users.
    ListUsers, "users.list", NoParams => Vec<User>
);
method!(
    /// A new user (org admins).
    AddUser, "users.add", NewUser => User
);
method!(
    /// A new user invited by a one-time code (org admins); for someone invited
    /// who has not joined, a new code.
    InviteUser, "users.invite", NewInvite => Invite
);
method!(
    /// The projects the caller is in; an org admin, all.
    ListProjects, "projects.list", NoParams => Vec<Project>
);
method!(
    /// A new project (org admins).
    AddProject, "projects.add", NewProject => Project
);
method!(
    /// For each project the caller is an admin of (an org admin, every
    /// one) whose items use items of other projects, those projects.
    ListProjectUses, "projects.uses", NoParams => Vec<crate::ProjectUses>
);
method!(
    /// Who is in a project, and as what.
    ListMembers, "members.list", OnProject => Vec<Member>
);
method!(
    /// Gives a user a role in a project (its admins).
    SetRole, "members.set", crate::SetRole => Member
);
method!(
    /// Takes a user out of a project (its admins).
    RemoveMember, "members.remove", crate::RemoveMember => Done
);
method!(
    /// Every member of the org, where they work and as what, and when they
    /// were last seen (org admins).
    OrgMembers, "org.members", NoParams => Vec<crate::OrgMember>
);
method!(
    /// Sets a member's role across their projects, the projects they are
    /// in, or both (org admins).
    SetOrgMember, "org.set_member", crate::SetOrgMember => crate::OrgMember
);
method!(
    /// Says where the org's store is (org admins): the org as it is now.
    SetStoreLocation, "org.set_store_location", crate::StoreLocation => crate::Org
);
method!(
    /// Asks the updater for another version of the server (org admins): the
    /// update, begun.
    StartUpdate, "update.start", crate::UpdateTo => crate::ServerUpdate
);
method!(
    /// Tells everyone connected that the server is about to be updated from a
    /// computer (org admins).
    AnnounceUpdate, "update.announce", crate::UpdateTo => Done
);
method!(
    /// A project's items, as their mains say.
    ListItems, "items.list", ItemQuery => Vec<ItemSummary>
);
method!(
    /// These items' summaries, of any project the caller may see (those it
    /// may not are left out): what a bookmark or a bill of materials shows,
    /// without every project's list.
    ItemSummaries, "items.summaries", ItemIds => Vec<ItemSummary>
);
method!(
    /// A new item: its first branch and first version. One whose document
    /// (`NewItem::uid`) is an item already is refused, naming it.
    AddItem, "items.add", NewItem => Item
);
method!(
    /// The items these documents' uids are, of any project the caller may
    /// see (those it may not are left out), each with the version its file
    /// became: where an assembly or a drawing finds a
    /// part whose file went to Imbrex.
    ItemsByUid, "items.by_uid", Uids => Vec<crate::ByUid>
);
method!(
    /// An item, its branches and their locks.
    GetItem, "items.get", OnItem => Item
);
method!(
    /// Every version of an item, all branches, by number.
    ListVersions, "items.versions", OnItem => Vec<Version>
);
method!(
    /// Items across every project the caller is in, found by words and
    /// filters, with each filter's counts.
    SearchItems, "items.search", crate::Search => crate::Found
);
method!(
    /// An assembly's version's bill of materials, indented.
    GetBom, "items.bom", crate::BomQuery => crate::Bom
);
method!(
    /// The bookmarks of every project the caller is in, Smart Bookmarks
    /// among them, each with the items it links that the caller may see.
    ListBookmarks, "bookmarks.list", BookmarkQuery => Vec<crate::Bookmark>
);
method!(
    /// A new bookmark, or a Smart Bookmark with its search (editors of its
    /// project).
    AddBookmark, "bookmarks.add", crate::NewBookmark => crate::Bookmark
);
method!(
    RenameBookmark, "bookmarks.rename", crate::RenameBookmark => crate::Bookmark
);
method!(
    /// Puts a bookmark in another of its project, or at its top.
    MoveBookmark, "bookmarks.move", crate::MoveBookmark => crate::Bookmark
);
method!(
    /// Deletes a bookmark and the bookmarks in it; the items they linked
    /// stay as they are.
    DeleteBookmark, "bookmarks.delete", crate::OnBookmark => Done
);
method!(
    /// Links items into a bookmark (any project's the caller may see); one
    /// linked already stays once.
    LinkItems, "bookmarks.link", crate::Links => crate::Bookmark
);
method!(
    /// Takes items' links out of a bookmark.
    UnlinkItems, "bookmarks.unlink", crate::Links => crate::Bookmark
);
method!(
    /// A Smart Bookmark's search, changed.
    SetBookmarkSearch, "bookmarks.set_search", crate::SetSearch => crate::Bookmark
);
method!(
    /// The branches whose heads use an item.
    WhereUsed, "items.where_used", OnItem => Vec<Use>
);
method!(
    GetVersion, "versions.get", OnVersion => Version
);
method!(
    /// Where to fetch versions' files from a served store: a viewer of each item's project.
    StoreUrls, "store.urls", UrlsAsk => Vec<FileUrl>
);
method!(
    /// Where to put a version's files in a served store before its commit,
    /// an output's before it is done, or a good copy of a bad file: always
    /// a staging place the server copies from (decision 3). Asked again for
    /// the same version, the same upload with fresh URLs, what is sent
    /// already said done.
    StoreUpload, "store.upload", UploadAsk => Upload
);
method!(
    /// An upload's files are sent: the server joins the parts and checks
    /// each file's size.
    StoreUploaded, "store.uploaded", Uploaded => Done
);
method!(
    /// Everything an open reaches in one ask: the
    /// versions asked, those their references name, and the heads of the
    /// lines they follow as they are now, each checked against the
    /// caller's role in its project, at most [`CLOSURE_MAX`].
    GetClosure, "versions.closure", ClosureAsk => Closure
);
method!(
    /// A new version on the branch whose lock this computer holds, and only
    /// there: it never conflicts.
    CommitVersion, "versions.commit", CommitTo => Version
);
method!(
    /// A branch started from a version, locked to the caller here: locking
    /// a version.
    StartBranch, "branches.start", NewBranch => Branch
);
method!(
    /// Deletes a branch nothing was started from, its versions with it: kept as deleted, never listed again. Refused
    /// while it is the item's only branch, one of its versions was
    /// released, waits for review or is used by another item, or someone
    /// else holds its lock; the caller's lock here goes with it.
    DeleteBranch, "branches.delete", OnBranch => Done
);
method!(
    /// The revisions an item was released as, oldest first.
    ListRevisions, "items.revisions", OnItem => Vec<Revision>
);
method!(
    /// The org's lifecycle settings, and a project's when asked.
    GetSettings, "settings.get", MaybeProject => SettingsView
);
method!(
    /// The org's lifecycle settings (org admins).
    SetOrgSettings, "settings.set_org", Lifecycle => SettingsView
);
method!(
    /// What a project sets differently (its admins).
    SetProjectSettings, "settings.set_project", ProjectSettings => SettingsView
);
method!(
    /// The organisation's bend tables, each at its latest revision (anyone in it).
    ListBendTables, "bend_tables.list", NoParams => Vec<SharedBendTable>
);
method!(
    /// A new bend table, or a new revision of one (org admins).
    SaveBendTableMethod, "bend_tables.save", SaveBendTable => SharedBendTable
);
method!(
    /// A bend table gone from the list; its revisions are kept (org admins).
    DeleteBendTable, "bend_tables.delete", OnBendTable => Done
);
method!(
    /// The organisation's materials and finishes, each at its latest revision
    /// (anyone in it).
    ListMaterials, "materials.list", NoParams => Vec<SharedMaterial>
);
method!(
    /// A new material or finish, or a new revision of one (org admins).
    SaveMaterialMethod, "materials.save", SaveMaterial => SharedMaterial
);
method!(
    /// A material or finish gone from the list; its revisions are kept (org
    /// admins).
    DeleteMaterial, "materials.delete", OnMaterial => Done
);
method!(
    /// The organisation's property templates, each at its latest revision
    /// (anyone in it).
    ListPropertyTemplates, "property_templates.list", NoParams => Vec<SharedPropertyTemplate>
);
method!(
    /// A new property template, or a new revision of one (org admins).
    SavePropertyTemplateMethod, "property_templates.save", SavePropertyTemplate => SharedPropertyTemplate
);
method!(
    /// A property template gone from the list; its revisions are kept (org
    /// admins).
    DeletePropertyTemplate, "property_templates.delete", OnPropertyTemplate => Done
);
method!(
    /// The organisation's sheet templates, each at its latest
    /// revision (anyone in it).
    ListSheetLibrary, "sheet_library.list", NoParams => Vec<SharedSheetLibraryEntry>
);
method!(
    /// A new format or template, or a new revision of one (org admins).
    SaveSheetLibraryMethod, "sheet_library.save", SaveSheetLibraryEntry => SharedSheetLibraryEntry
);
method!(
    /// A format or template gone from the list; its revisions are kept (org admins).
    DeleteSheetLibraryEntry, "sheet_library.delete", OnSheetLibraryEntry => Done
);
method!(
    /// The organisation's sketch entity templates, each at its latest
    /// version (anyone in it).
    ListEntityTemplates, "entity_templates.list", NoParams => Vec<SharedEntityTemplate>
);
method!(
    /// A new sketch entity template, or a new version of one (org admins).
    SaveEntityTemplateMethod, "entity_templates.save", SaveEntityTemplate => SharedEntityTemplate
);
method!(
    /// A sketch entity template gone from the list; its versions are kept,
    /// as sketches name them (org admins).
    DeleteEntityTemplate, "entity_templates.delete", OnEntityTemplate => Done
);
method!(
    /// Every version of a sketch entity template, newest first, without
    /// their files (anyone in the org).
    EntityTemplateVersions, "entity_templates.versions", OnEntityTemplate => Vec<EntityTemplateVersion>
);
method!(
    /// One version of a sketch entity template, its file with it, deleted
    /// or not (anyone in the org).
    EntityTemplateAt, "entity_templates.version", OnEntityTemplateVersion => SharedEntityTemplate
);
method!(
    /// The branches whose newest versions keep copies of a sketch entity
    /// template, in the projects the caller sees, each with the version
    /// kept (anyone in the org).
    EntityTemplateUsedIn, "entity_templates.used_in", OnEntityTemplate => Vec<EntityTemplateUser>
);
method!(
    /// The other items in the organisation that hold these part numbers, the item asking left out: what a commit says and
    /// what refuses a release. Anyone in the org; holders by title alone.
    NumbersHeld, "part_numbers.held", HeldNumbers => Vec<NumberHolder>
);
method!(
    /// Which version of each part has the items a part has copies of, in the order asked: what a commit names, and what
    /// it is refused without. Anyone in the org.
    InterfacesCommitted, "interfaces.committed", CommittedItems => Vec<CommittedItem>
);
method!(
    /// Every part number more than one item in the organisation holds, each with its holders (org admins).
    DuplicateNumbers, "part_numbers.duplicates", NoParams => Vec<DuplicateNumber>
);
method!(
    /// What releasing these would hold, each item's next revision and what
    /// stands in the way; changes nothing.
    PlanRelease, "releases.plan", crate::lifecycle::PlanRelease => Plan
);
method!(
    /// Releases at once, or sends for review where the level asks for
    /// approval.
    SubmitRelease, "releases.submit", crate::lifecycle::SubmitRelease => Release
);
method!(
    /// An approver approves one exact set of versions; the last needed makes
    /// it final.
    ApproveRelease, "releases.approve", OnRelease => Release
);
method!(
    /// An approver rejects it, saying why: what it held is Draft again.
    RejectRelease, "releases.reject", Reject => Release
);
method!(
    GetRelease, "releases.get", OnRelease => Release
);
method!(
    /// Releases the caller may see, newest first.
    ListReleases, "releases.list", ReleaseQuery => Vec<Release>
);
method!(
    /// A release's outputs, or those of releases submitted from this
    /// computer.
    ListOutputs, "outputs.list", crate::OutputQuery => Vec<crate::Output>
);
method!(
    /// An output moved on: claimed (making), uploading, done with its file,
    /// failed, or pending again to be retried.
    SetOutput, "outputs.set", crate::SetOutput => crate::Output
);
method!(
    /// A revision made Obsolete; never undone.
    MakeObsolete, "revisions.obsolete", Obsolete => Revision
);
method!(
    /// Which of these versions the server has no record of in the org: the
    /// store's folders written but never committed, swept once old (at most
    /// [`UNKNOWN_MAX`] at a time).
    UnknownVersions, "store.unknown", Versions => Vec<VersionId>
);
method!(
    /// This computer found a version's file in the store differing from its
    /// hash: the computers that may hold a good copy are told
    /// ([`Event::FileBad`]).
    ReportBadFile, "store.bad", OnVersion => Done
);
method!(
    /// This computer put a version's file back in the store from its cache
    /// ([`Event::FilePutBack`]).
    ReportPutBack, "store.put_back", OnVersion => Done
);
method!(
    /// Locks an unlocked branch for this computer, to carry on its work.
    TakeLock, "locks.take", OnBranch => Lock
);
method!(
    /// Unlocks the caller's branch, from any of their computers.
    ReleaseLock, "locks.release", OnBranch => Done
);
method!(
    /// Asks the branch's holder to unlock it ([`Event::UnlockAsked`], theirs
    /// only); the caller waits for it too, as [`WaitUnlock`].
    AskUnlock, "locks.ask_unlock", Ask => Done
);
method!(
    /// Asks the branch's holder to commit what they have
    /// ([`Event::CommitAsked`], theirs only).
    AskCommit, "locks.ask_commit", Ask => Done
);
method!(
    /// Tells the caller when the branch is unlocked ([`Event::WaitOver`],
    /// theirs only; at once when it is not locked).
    WaitUnlock, "locks.wait", OnBranch => Done
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn params_flatten_a_commit_beside_its_branch() {
        let branch = BranchId::new();
        let p = CommitTo {
            branch,
            commit: crate::Commit {
                version: VersionId::new(),
                parent: None,
                merged: None,
                file: FileRef {
                    sha256: "0".repeat(64),
                    size: 1,
                },
                manifest: Manifest {
                    title: "Bracket".into(),
                    ..Default::default()
                },
                message: String::new(),
                keep_lock: true,
            },
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["branch"], json!(branch));
        assert_eq!(v["manifest"]["title"], "Bracket");
        assert_eq!(serde_json::from_value::<CommitTo>(v).unwrap(), p);
    }

    #[test]
    fn no_params_reads_from_an_empty_object() {
        let _: NoParams = serde_json::from_value(json!({})).unwrap();
        assert_eq!(serde_json::to_value(Done {}).unwrap(), json!({}));
    }

    #[test]
    fn names_are_area_dot_verb() {
        for name in [
            GetMe::NAME,
            CommitVersion::NAME,
            TakeLock::NAME,
            StartBranch::NAME,
        ] {
            let (area, verb) = name.split_once('.').unwrap();
            assert!(!area.is_empty() && !verb.is_empty() && !verb.contains('.'));
        }
    }
}
