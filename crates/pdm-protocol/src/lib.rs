//! # pdm-protocol
//!
//! The PDM's API as data:
//! JSON under `/v1`, over HTTP and the WebSocket, shared by
//! `pdm-server` and the client so the two cannot drift. The server
//! speaks plain HTTP: TLS is a proxy's in front of it until it is built.
//! Plain types, no I/O; nothing here knows FreeCAD
//! or GPUI.
//!
//! - Ids are UUIDs (v7). Whoever creates a thing names it: the client makes
//!   an item's, a branch's and a version's id before it writes the file into
//!   the store, which comes before the server records it.
//! - Times are milliseconds since the Unix epoch.
//! - A failed request answers an [`ApiError`] with the HTTP status its
//!   [`ErrorCode`] names.
//!
//! The app speaks over one WebSocket (`GET /v1/ws`, [`wire`]): it calls
//! [`methods`] by name and hears [`events`] on the same connection. The
//! same methods answer over HTTP (`POST /v1/call/<method>`) for scripts and
//! tests; only `hello`, `setup` and signing in are plain HTTP, before there
//! is a token.

pub mod events;
pub mod link;
pub mod methods;
pub mod wire;

pub use events::{Event, Happened};
pub use methods::Method;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use uuid::Uuid;

/// The API's version, what [`Hello`] and the WebSocket's welcome answer. Raised with every change
/// the other side cannot read (a method gone or renamed, a field it needs, a meaning changed): an
/// app and a server whose numbers differ do not work together, and the app says so instead of
/// failing call by call. 2: bookmarks in place of folders, the search, the bill of materials, lists
/// by page. 3: the organisation's bend tables. 4: configurations: a release that bakes every
/// configuration before it is made, outputs per configuration, what uses which configuration. 5:
/// the organisation's sheet formats and drawing templates. 6: a model's properties: what is
/// required and not set at a commit, a release of such a version refused, and the organisation's
/// property templates. 7: a sheet template's content names its kind under `"kind"`, no longer the
/// app's name, which a server before refuses. 8: FreeCAD's engine retired: a version's file is
/// `item.vola` alone, so `item.FCStd…` is no longer a version's own name an output may not take. 9:
/// everything an open reaches in one ask, `versions.closure`; `too_many` tries refused, a setup
/// secret, the oldest event kept said in the welcome. 10: a lock is the person's, not a computer's:
/// its holder commits from any of their computers, and takes it again from another to move it
/// there. 11: a level's approval says who approves (`Approval::by`: approvers, or admins only) and
/// a release keeps it (`Release::approved_by`); an app before would set an admins-only rule back to
/// approvers. 12: the organisation's sketch entity templates (`entity_templates.*`,
/// `Event::EntityTemplatesChanged`), each version kept and read back by number. 13: a commit's
/// manifest lists the templates its sketches keep (`Manifest::entity_templates`) and
/// `entity_templates.used_in` says which branches' newest versions keep each. 14: a commit's
/// manifest lists the part numbers given to bodies of different shapes (`Manifest::clashes`), and a
/// release holding such a version has a blocking `Problem::BodyNumbersClash`; an app before cannot
/// read it. 15: an algorithmic part's manifest says what its script declares and whether it builds
/// (`Manifest::algo`), a reference the sets of arguments it uses (`Reference::sets`), a release
/// holding such a reference bakes each set (`Output::set`), and a version whose script does not
/// build has a blocking `Problem::ScriptRefused`; an app before cannot read them. 16: a part number
/// belongs to one item in an organisation: a commit's manifest lists each body's number per
/// configuration (`Manifest::body_numbers`), `part_numbers.held` says which other items hold
/// numbers and `part_numbers.duplicates` lists those several hold, and a release has a blocking
/// `Problem::NumberHeld` and `Problem::ConfigurationsShareNumber`; an app before cannot read them.
/// 17: a commit's manifest lists the files its document uses that are not items
/// (`Manifest::outside`), and a version using any is refused; a reference is refused where its kind
/// does not fit the two items, where it would make one item use itself through others, or where its
/// item is in a project the committer is not in; a release plan's line says which of its lines it
/// uses (`PlanLine::uses`). An app before would commit an assembly whose parts were left on its own
/// computer. 18: `projects.uses` says which other projects each project's items use, for the app to
/// warn when someone is given a project without them; an app before cannot ask it. 19: an Add says
/// the uid of the document it adds (`NewItem::uid`), one item per document in an organisation, and
/// `items.by_uid` finds the items of uids: an app before sends none, so the copy of an item could
/// be added as another. 20: an Add and every commit are refused where the item or one of its
/// configurations has no part number, where its configurations share one, or where bodies of
/// different shapes are given one (`Manifest::numbers_refused`): an app before would send them and
/// be refused partway. 21: a configuration made to show something is marked
/// (`ItemConfiguration::display_only`) and gives no part number, so none is checked, held or
/// searched for it: a server before would refuse its part as configurations sharing one. 22: a
/// commit's manifest lists the sketches, planes, axes and points the part offers to other parts
/// (`Manifest::offers`) and the copies it has of other parts' (`Manifest::interface_uses`), each at
/// the version of the other part that has it so. A commit is refused where no version does, and a
/// release holds the other part too, or finds it released with the same (`Problem::InterfaceMoved`,
/// which stops it). `interfaces.committed` says which version has an item, and where-used lists the
/// parts that copy one (`RefKind::Interface`): an app before cannot read them. 23: the
/// organisation's materials and finishes (`materials.*`, `Event::MaterialsChanged`), each save a
/// revision. 24: a commit says which version of another branch it merges (`Commit::merged`,
/// `Version::merged`), and a branch goes on from both: an app before would find the wrong common
/// version and ask again what a merge had answered. 25: an algorithmic part's part number is its
/// script's base number, the same whatever its arguments, where it was the number of the set
/// showing as it was committed, and its description its script's base description: an app before
/// would give it a set's again. A bill of materials has a line for each set of its arguments an
/// assembly uses (`BomLine::set`), and a reference says how many of each the assembly's default
/// configuration uses (`UsedSet::in_default`). The URL stays `/v1`.
pub const PROTOCOL: u32 = 25;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// A new id, ordered by when it was made (UUIDv7).
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(
    /// An organisation: its users, projects and store.
    OrgId
);
id!(
    /// A person who signs in.
    UserId
);
id!(
    /// One computer a user signed in on; its token is its own.
    DeviceId
);
id!(
    /// A project: items and who may do what with them.
    ProjectId
);
id!(
    /// An item: one CAD file (a part, an assembly or a drawing),
    /// whatever it is called.
    ItemId
);
id!(
    /// A line of an item's versions, off any version; nobody's. An item's
    /// main is not a branch but its Production releases.
    BranchId
);
id!(
    /// An item's file as committed, never changed after.
    VersionId
);
id!(
    /// The store the org's files are in; its marker file names it.
    StoreId
);
id!(
    /// Files on their way into a served store, staged until the server
    /// copies them into place.
    UploadId
);

// after the ids: they name their own with `id!`
pub mod bend_tables;
pub mod browse;
pub mod entity_templates;
pub mod lifecycle;
pub mod materials;
pub mod property_templates;
pub mod sheet_library;
pub mod updates;
pub use bend_tables::*;
pub use browse::*;
pub use entity_templates::{
    ENTITY_TEMPLATE_BYTES_MAX, ENTITY_TEMPLATE_DESCRIPTION_MAX, ENTITY_TEMPLATE_KIND,
    ENTITY_TEMPLATE_NAME_MAX, EntityTemplateBody, EntityTemplateId, EntityTemplateMadeIn,
    EntityTemplateUse, EntityTemplateUser, EntityTemplateVersion, OnEntityTemplate,
    OnEntityTemplateVersion, SaveEntityTemplate, SharedEntityTemplate,
};
pub use lifecycle::*;
pub use materials::*;
pub use property_templates::*;
pub use sheet_library::*;
pub use updates::*;

/// What `GET /v1/hello` answers, before signing in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub server_version: String,
    /// Whether the server has its first user. Until it has, only
    /// `POST /v1/setup` works.
    pub set_up: bool,
    /// The organisation this server is, once set up: what Settings' Check
    /// says it found and where it says the store is, before signing in.
    /// None on a server of several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<HelloOrg>,
    /// Which build it is: a computer's own server is run by the newest
    /// the app there, and an older one's restarted from it (a server days
    /// older than the app, of the same `protocol`, all green while it
    /// dropped what it did not know). None from an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<ServerBuild>,
    /// Setting it up takes its setup secret ([`Setup::secret`]): a server
    /// on the internet, which anyone could otherwise claim.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_secret: bool,
    /// Its store is served (an S3 bucket the server holds the key of): no
    /// computer chooses a folder, and files move
    /// by the URLs `store.urls` and `store.upload` answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
    /// The Imbrex Link its devices use: the one it was built with. A device whose own is older fetches it, once
    /// builds are published. None from a server before it said; an app
    /// before it ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_version: Option<String>,
    /// It has the updater: an Admin can ask for another version of it
    /// ([`methods::StartUpdate`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updates: bool,
}

/// A server's build, as `hello` says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerBuild {
    /// When its program was built (its file's time, read as it started),
    /// in milliseconds since the Unix epoch.
    pub built_ms: u64,
    /// The schema it brings a database to: a server of a lower one
    /// refuses a database this one has migrated.
    pub schema: i32,
}

/// The organisation as `hello` names it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HelloOrg {
    pub name: String,
    /// Where its store is, as its admin wrote it (`/Volumes/eng/pdm`,
    /// a folder on the server's computer); empty when never said.
    #[serde(default)]
    pub store_location: String,
    /// Which organisation it is: a computer told its token is no good
    /// forgets it only when the organisation that gave it says so, not
    /// another server answering at the same address. None from an
    /// older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<OrgId>,
}

/// `POST /v1/setup`: the org and its first user, an admin. Only on a server
/// with no users.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub org_name: String,
    pub email: String,
    pub name: String,
    pub password: String,
    pub device_name: String,
    /// Where the org's store is ([`Org::store_location`]); a server set up
    /// on one computer says its own folder.
    #[serde(default)]
    pub store_location: String,
    /// The server's one-time setup secret, where it has one
    /// ([`Hello::needs_secret`]): made by whoever installed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

/// `POST /v1/sessions`: signing in on a computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignIn {
    pub email: String,
    pub password: String,
    /// What the user's device list calls this computer.
    pub device_name: String,
}

/// A signed-in computer: its token goes in every request as
/// `Authorization: Bearer <token>`. The server keeps only its hash, so it
/// is shown once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub me: Me,
}

/// Who and where the caller is ([`methods::GetMe`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Me {
    pub user: User,
    pub org: Org,
    pub device: Device,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Org {
    pub id: OrgId,
    pub name: String,
    pub store: StoreId,
    /// Where the store is, as its admin wrote it: what a computer's
    /// Settings fills the store with when that folder is there. Empty when
    /// never said.
    #[serde(default)]
    pub store_location: String,
    /// Its store is served by the server ([`Hello::served`]): no folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub served: bool,
}

/// `org.set_store_location`'s params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoreLocation {
    pub location: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub email: String,
    pub name: String,
    /// An org admin: admin of every project.
    pub admin: bool,
}

/// A user as other records name them (a lock's holder, a version's author).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserRef {
    pub id: UserId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: DeviceId,
    pub name: String,
}

/// A new user ([`methods::AddUser`], org admins).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewUser {
    pub email: String,
    pub name: String,
    pub password: String,
    #[serde(default)]
    pub admin: bool,
}

/// An invitation into the org ([`methods::InviteUser`]): the account made as
/// [`NewUser`] makes it, with a
/// one-time code in place of a password the admin would type. Asked again
/// for someone invited who has not joined, it answers a new code, the old
/// one void.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewInvite {
    pub email: String,
    pub name: String,
    #[serde(default)]
    pub admin: bool,
    /// The projects they are in from the start, and as what.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<ProjectRole>,
}

/// What an invitation answers: the account, and what to send its person
/// however the admin likes (the server sends no mail).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub user: User,
    /// The one-time code, what Join takes.
    pub code: String,
    /// `https://<the server>/join#<code>`, where the server knows its
    /// address (`IMBREX_ADDRESS`); else empty, and the app makes it from
    /// the address it reaches the server at.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link: String,
    /// When the code stops being good, in milliseconds since 1970.
    pub expires_ms: i64,
}

/// `POST /v1/join`: an invited person's first sign-in, choosing their
/// password with the code they were sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Join {
    pub code: String,
    pub password: String,
    /// What the user's device list calls this computer.
    pub device_name: String,
}

/// An invitation's code, asked about before it is taken
/// (`POST /v1/join/peek`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinCode {
    pub code: String,
}

/// Who an invitation is for, so Join can say it before a password is
/// chosen: the organisation and the account, and what they are invited to
/// be ("Editor in Pumps").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitedAs {
    pub org: String,
    pub name: String,
    pub email: String,
    /// Their role in the first of their projects, by name; none before a
    /// server said it or when they are in none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// How many projects they are in.
    #[serde(default)]
    pub projects: u32,
}

/// What a user may do in a project, each including the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Sees and opens everything.
    Viewer,
    /// Makes items, takes locks, commits, branches and promotes, and
    /// releases where no approval is asked.
    Editor,
    /// Also approves releases where a level asks for approval.
    Approver,
    /// Sets who may do what.
    Admin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Editor => "editor",
            Role::Approver => "approver",
            Role::Admin => "admin",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Some(match s {
            "viewer" => Role::Viewer,
            "editor" => Role::Editor,
            "approver" => Role::Approver,
            "admin" => Role::Admin,
            _ => return None,
        })
    }
}

/// A new project ([`methods::AddProject`], org admins).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewProject {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    /// The caller's role in it.
    pub role: Role,
}

/// A project by its id and name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    pub id: ProjectId,
    pub name: String,
}

/// The other projects whose items a project's items use
/// ([`methods::ProjectUses`]), read from the newest version
/// on each of its items' branches: someone given the project and not these
/// opens its assemblies and drawings with those parts missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectUses {
    pub project: ProjectId,
    /// By name.
    pub uses: Vec<ProjectRef>,
}

/// Gives a user of the org a role in a project ([`methods::SetRole`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetRole {
    pub project: ProjectId,
    pub user: UserId,
    pub role: Role,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub user: UserRef,
    pub role: Role,
}

/// A role in one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRole {
    pub project: ProjectId,
    pub role: Role,
}

/// A member of the org as its admins see them ([`methods::OrgMembers`]):
/// where they work and as what, and when they were last heard from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrgMember {
    pub user: User,
    /// Their role in each project they are in (an org admin is admin of
    /// every project, in it or not).
    #[serde(default)]
    pub projects: Vec<ProjectRole>,
    /// When one of their computers was last heard from; `None` when they
    /// never signed in (invited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<i64>,
    /// Each computer they are signed in on and what it runs, as it last
    /// connected: who an update of the server waits
    /// for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub computers: Vec<Computer>,
}

/// One signed-in computer and what it runs, as it last connected
/// ([`OrgMember::computers`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    pub device: DeviceRef,
    /// Its app's version; none from an app before it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    /// When its app was built, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_built_ms: Option<i64>,
    /// Its Imbrex Link's version; none from an app before it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_version: Option<String>,
    /// The server protocols ([`PROTOCOL`]) its app speaks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speaks: Vec<u32>,
    pub last_seen: i64,
}

/// What an app says of itself as it connects, in the WebSocket's request:
/// its version, its Imbrex Link's, when it was
/// built, and the server protocols it speaks, comma-separated. A server
/// before ignores them.
pub mod running {
    pub const VERSION: &str = "x-app-version";
    pub const LINK: &str = "x-link-version";
    pub const BUILT: &str = "x-app-built";
    pub const SPEAKS: &str = "x-app-speaks";
}

/// An org admin sets a member's role in every project they are in, which
/// projects those are, or both ([`methods::SetOrgMember`]). `Admin` makes
/// them an org admin (admin of every project); another role takes that
/// away. Projects added take the role given, else the one they have most.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetOrgMember {
    pub user: UserId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<ProjectId>>,
}

/// Takes a user out of a project ([`methods::RemoveMember`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveMember {
    pub project: ProjectId,
    pub user: UserId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Part,
    Assembly,
    Drawing,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Part => "part",
            ItemKind::Assembly => "assembly",
            ItemKind::Drawing => "drawing",
        }
    }

    pub fn parse(s: &str) -> Option<ItemKind> {
        Some(match s {
            "part" => ItemKind::Part,
            "assembly" => ItemKind::Assembly,
            "drawing" => ItemKind::Drawing,
            _ => return None,
        })
    }
}

/// A file's pieces, each with its hash: a fetch in
/// ranges checks each as it lands, and resumes from those it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chunks {
    /// Bytes in each piece but the last.
    pub size: u64,
    /// SHA-256 of each, 64 lowercase hex digits, in order.
    pub sha256: Vec<String>,
}

/// A file in the store, as the server knows it: its hash and size. Every
/// client checks a file it fetches against them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    /// SHA-256, 64 lowercase hex digits.
    pub sha256: String,
    pub size: u64,
}

/// What the app tells the server about a version's file, so the server can
/// search, list where things are used and count BOMs without reading a file.
///
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// The item's title, its own property (not a file's name).
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    #[serde(default)]
    pub references: Vec<Reference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<f64>,
    /// The configuration `mass_kg` is of, the one showing at the commit. None: it has one, or a store written before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<FileRef>,
    /// The large picture beside the thumbnail (1024 px), for the item's
    /// page; none from an older app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
    /// A part's features as the engine read them at the commit, kept beside
    /// the file so comparing two versions reads these rather than the files. A store written before has none, and a change to
    /// what it holds is a migration of the stores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<FileRef>,
    /// The part's or assembly's configurations at the commit, in its order: one item, one revision and one lock hold them
    /// all, and each is listed under the item by its name and part number.
    /// Empty: it has one. A server from before keeps none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<ItemConfiguration>,
    /// The model's required properties with no value at the commit: a version holding any is not released, whoever
    /// asks. A store written before has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unset: Vec<UnsetProperty>,
    /// The part numbers its bodies are given that clash at the commit: bodies of different shapes under one number. The
    /// app works them out; an Add or a commit listing any is refused since
    /// PROTOCOL 20 (`numbers_refused`), and a version holding any is not
    /// released, whoever asks. A version committed before has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clashes: Vec<BodyNumberClash>,
    /// The organisation's sketch entity templates its sketches keep copies
    /// of at the commit, each at its version, for where
    /// each is used. A version committed before has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_templates: Vec<EntityTemplateUse>,
    /// Each solid body's part number in each configuration at the commit, for the server to know which item holds a number.
    /// Empty: one body, or none given a number. A version committed before
    /// has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body_numbers: Vec<BodyNumberUse>,
    /// An algorithmic part's script at the commit: a
    /// part its script makes, from arguments. A release of it locks the
    /// script alone and bakes nothing; what uses it bakes each set it uses.
    /// None: a part or assembly of features.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algo: Option<AlgoManifest>,
    /// The files its document uses that are not items of the server's at
    /// the commit: a component's part or a drawing's model
    /// on the committing computer's own disk, or not found there. The server
    /// never reads a file, so the app says what its
    /// file uses, and a version using any is refused: nobody else could open
    /// what it uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<OutsideFile>,
    /// The parts and sub-assemblies an assembly keeps in its own file. A version committed before has none, and a server
    /// from before lists none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub virtual_parts: Vec<VirtualPart>,
    /// Every main and branch followed by what the version uses, to any
    /// depth, with the version it was at at the commit: how the version opens
    /// once they move on. `references` say it of what it uses
    /// itself; a part in a sub-assembly not committed since is only here. A
    /// version from before has none, and its sub-assemblies open as their own
    /// commits had them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followed: Vec<crate::methods::LineHead>,
    /// The sketches, planes, axes and points the part offers to other parts
    /// at the commit, in each of its configurations: the
    /// server compares copies of them by these, never reading a file. Empty:
    /// it offers none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<InterfaceOffer>,
    /// The copies the part has of other parts' items, each at the version it
    /// is a copy of. Not among `references`: a part opens
    /// without the parts its copies are from, so nothing is fetched for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interface_uses: Vec<InterfaceUse>,
    /// What a drawing's next revision changes, as written on it: the Release dialog fills it in as the drawing's
    /// message. A server from before keeps none, and the message is typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_revision: Option<String>,
}

/// What a part offers to other parts, as one of its configurations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceOffer {
    /// The configuration's lasting id.
    pub configuration: u64,
    /// The part's default, which a use naming none is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    pub items: Vec<InterfaceItem>,
}

/// One sketch, plane, axis or point a part offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceItem {
    /// Its lasting id in the part.
    pub id: u64,
    pub label: String,
    /// A hash of what it is and where in the part: the same key is the same
    /// item, unmoved.
    pub key: String,
}

/// A copy a part has of another part's item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceUse {
    /// The other part.
    pub item: ItemId,
    /// The version of it that has the item as the copy is.
    pub version: VersionId,
    /// Which of its configurations; none: its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<u64>,
    /// The item, as the copy has it.
    pub of: InterfaceItem,
}

/// What `offers` has as `configuration`: one it no longer has, or none
/// named, is the default, as a component's is.
pub fn offered(offers: &[InterfaceOffer], configuration: Option<u64>) -> &[InterfaceItem] {
    offers
        .iter()
        .find(|o| Some(o.configuration) == configuration)
        .or_else(|| offers.iter().find(|o| o.default))
        .or(offers.first())
        .map_or(&[], |o| &o.items)
}

/// How an item a copy is of stands in a version of the part offering it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceState {
    Same,
    /// Changed, or moved in the part.
    Changed,
    /// Not offered.
    Gone,
}

/// How the item `of` (by its id and key), as `configuration`, stands in
/// `offers`.
pub fn interface_state(
    offers: &[InterfaceOffer],
    configuration: Option<u64>,
    of: &InterfaceItem,
) -> InterfaceState {
    match offered(offers, configuration)
        .iter()
        .find(|i| i.id == of.id)
    {
        Some(i) if i.key == of.key => InterfaceState::Same,
        Some(_) => InterfaceState::Changed,
        None => InterfaceState::Gone,
    }
}

/// A file a version's document uses that is not an item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideFile {
    /// Its name, as the document shows it; never its path, which carries
    /// the computer's folders.
    pub label: String,
    pub kind: RefKind,
    /// Not found on the computer that committed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

/// A part number as two are compared: trimmed and whatever
/// its case, as the sheet library compares names.
pub fn number_key(number: &str) -> String {
    number.trim().to_lowercase()
}

/// A part number a version gives, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GivenNumber {
    pub number: String,
    /// A configuration's, by name; none: the item has one.
    pub configuration: Option<String>,
    /// A body's, by name; none: the item's or the configuration's own.
    pub body: Option<String>,
}

impl Manifest {
    /// What each configuration's part number comes to, by its name, in the
    /// document's order: what it shows (`properties`), else its own, else
    /// the item's. One with no configurations listed: the item's, no name.
    /// Those with no number are left out, and those whose number is still a
    /// rule (`{{names}}` not filled in: the engine fills them in for the
    /// first configurations only), since what it comes to is not known.
    pub fn configuration_numbers(&self) -> Vec<(Option<&str>, &str)> {
        fn given(n: Option<&str>) -> Option<&str> {
            n.map(str::trim).filter(|n| !n.is_empty())
        }
        fn known(n: &str) -> Option<&str> {
            (!n.contains("{{")).then_some(n)
        }
        let item = self.part_number.as_deref();
        if self.configurations.is_empty() {
            return given(item)
                .and_then(known)
                .map(|n| (None, n))
                .into_iter()
                .collect();
        }
        // one made to show something gives none
        self.configurations
            .iter()
            .filter(|c| !c.display_only)
            .filter_map(|c| {
                let n = given(c.properties.get("part_number").map(String::as_str))
                    .or_else(|| given(c.part_number.as_deref()))
                    .or_else(|| given(item))?;
                Some((Some(c.name.as_str()), known(n)?))
            })
            .collect()
    }

    /// Every part number the version gives: each
    /// configuration's, then each body's in each configuration, each once.
    pub fn numbers(&self) -> Vec<GivenNumber> {
        let mut out: Vec<GivenNumber> = Vec::new();
        let mut put = |g: GivenNumber| {
            let k = number_key(&g.number);
            if !k.is_empty()
                && !out.iter().any(|o| {
                    number_key(&o.number) == k
                        && o.configuration == g.configuration
                        && o.body == g.body
                })
            {
                out.push(g);
            }
        };
        for (configuration, number) in self.configuration_numbers() {
            put(GivenNumber {
                number: number.to_owned(),
                configuration: configuration.map(str::to_owned),
                body: None,
            });
        }
        // a body's still a rule (`{{names}}` not filled in) comes to
        // nothing known; one made to show something gives none
        let display = |name: &Option<String>| {
            self.configurations
                .iter()
                .any(|c| c.display_only && Some(&c.name) == name.as_ref())
        };
        for b in self
            .body_numbers
            .iter()
            .filter(|b| !b.number.contains("{{") && !display(&b.configuration))
        {
            put(GivenNumber {
                number: b.number.trim().to_owned(),
                configuration: b.configuration.clone(),
                body: Some(b.body.clone()),
            });
        }
        out
    }

    /// The part numbers two or more of its configurations come to
    /// (each configuration needs its own), each with those
    /// configurations in the document's order.
    pub fn shared_numbers(&self) -> Vec<SharedNumber> {
        shared_numbers_of(
            self.configuration_numbers()
                .into_iter()
                .filter_map(|(name, number)| Some((name?, number))),
        )
    }

    /// What each configuration's part number comes to, as
    /// [`Manifest::configuration_numbers`] reads it, with none left out:
    /// one with no number is "", and one still a rule (`{{names}}`) is as
    /// it is, since a rule is not none. With fewer than two configurations,
    /// the item's alone, no name.
    pub fn numbers_each(&self) -> Vec<(Option<&str>, &str)> {
        fn given(n: Option<&str>) -> Option<&str> {
            n.map(str::trim).filter(|n| !n.is_empty())
        }
        fn of<'a>(c: &'a ItemConfiguration, item: Option<&'a str>) -> &'a str {
            given(c.properties.get("part_number").map(String::as_str))
                .or_else(|| given(c.part_number.as_deref()))
                .or_else(|| given(item))
                .unwrap_or_default()
        }
        let item = self.part_number.as_deref();
        // one made to show something needs none of its own: a part whose others are one is numbered as a
        // part of one configuration is, by that one's number
        let real: Vec<&ItemConfiguration> = self
            .configurations
            .iter()
            .filter(|c| !c.display_only)
            .collect();
        match real.as_slice() {
            [] => vec![(None, given(item).unwrap_or_default())],
            [one] if self.configurations.len() > 1 => vec![(None, of(one, item))],
            [_] => vec![(None, given(item).unwrap_or_default())],
            many => many
                .iter()
                .map(|c| (Some(c.name.as_str()), of(c, item)))
                .collect(),
        }
    }

    /// Why a version is not added or committed for its part numbers (an item,
    /// and each of its configurations, has a part number of its own, checked
    /// before anything is sent, at an Add and at every commit), in the words
    /// the app and the server both say, `title` naming the item: one with
    /// none, configurations sharing one, or bodies of different shapes given
    /// one. None: none of these. A number another item holds is the server's
    /// to know (`part_numbers.held`).
    pub fn numbers_refused(&self, title: &str) -> Option<String> {
        self.numbers_refusal().map(|r| r.said(title))
    }

    /// [`Manifest::numbers_refused`] as data, for the app to say in its own
    /// words, in the user's language.
    pub fn numbers_refusal(&self) -> Option<NumbersRefusal> {
        let each = self.numbers_each();
        let blank: Vec<Option<String>> = each
            .iter()
            .filter(|(_, n)| n.is_empty())
            .map(|(c, _)| c.map(str::to_owned))
            .collect();
        if !blank.is_empty() {
            return Some(NumbersRefusal::Needed(blank));
        }
        let shared = shared_numbers_of(
            each.iter()
                .filter(|(_, n)| !n.contains("{{"))
                .filter_map(|(c, n)| Some(((*c)?, *n))),
        );
        if let Some(sh) = shared.into_iter().next() {
            return Some(NumbersRefusal::Shared(sh));
        }
        if self.clashes.is_empty() {
            return None;
        }
        Some(NumbersRefusal::Clashes(
            self.clashes.iter().map(|c| c.number.clone()).collect(),
        ))
    }
}

/// Why a version is not added or committed for its part numbers
/// ([`Manifest::numbers_refusal`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumbersRefusal {
    /// What has no part number: the item (none), or each configuration by
    /// name.
    Needed(Vec<Option<String>>),
    /// Configurations that share a part number.
    Shared(SharedNumber),
    /// The part numbers given to bodies of different shapes.
    Clashes(Vec<String>),
}

impl NumbersRefusal {
    /// The server's words for it, `title` naming the item.
    pub fn said(&self, title: &str) -> String {
        match self {
            NumbersRefusal::Needed(blank) => {
                let names: Vec<String> = blank
                    .iter()
                    .map(|c| match c {
                        Some(c) => format!("{title} › {c}"),
                        None => title.to_owned(),
                    })
                    .collect();
                numbers_needed_said(&names).unwrap_or_default()
            }
            NumbersRefusal::Shared(sh) => {
                configurations_share_said(title, &sh.configurations, &sh.number)
            }
            NumbersRefusal::Clashes(numbers) => {
                let why = match numbers.as_slice() {
                    [one] => format!("{one} is used for bodies with different shapes"),
                    many => format!(
                        "{} part numbers are used for bodies with different shapes",
                        many.len()
                    ),
                };
                bodies_share_said(title, &why)
            }
        }
    }
}

/// Names in a sentence, three at most: "A", "A and B", "A, B and C",
/// "A, B, C and 2 more".
pub fn names_said(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
    let more = names.len().saturating_sub(3);
    if more > 0 {
        return format!("{} and {more} more", shown.join(", "));
    }
    match shown.as_slice() {
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// What is said of items or configurations with no part number, each named: none where every one has one.
pub fn numbers_needed_said(names: &[String]) -> Option<String> {
    let first = names.first()?;
    let who = match names.len() {
        1 => format!("{first} needs"),
        2 => format!("{first} and {} need", names[1]),
        n => format!("{first} and {} more need", n - 1),
    };
    Some(format!(
        "{who} a part number. Each must be unique within {}.",
        cad_brand::PDM
    ))
}

/// What is said of an item's configurations that share a part number.
pub fn configurations_share_said(item: &str, configurations: &[String], number: &str) -> String {
    format!(
        "Give each configuration of {item} its own part number. {} share '{number}'.",
        names_said(configurations)
    )
}

/// What is said of an item's bodies of different shapes given one part
/// number, `why` saying which.
pub fn bodies_share_said(item: &str, why: &str) -> String {
    format!("Give each body of {item} its own part number. {why}.")
}

/// The part numbers two or more configurations come to, from each
/// configuration's name and number in the document's order:
/// `Manifest::shared_numbers`, and the app's before it commits.
pub fn shared_numbers_of<'a>(
    numbers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<SharedNumber> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<SharedNumber> = Vec::new();
    for (name, number) in numbers {
        match at.entry(number_key(number)) {
            std::collections::hash_map::Entry::Occupied(e) => {
                out[*e.get()].configurations.push(name.to_owned())
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(out.len());
                out.push(SharedNumber {
                    number: number.trim().to_owned(),
                    configurations: vec![name.to_owned()],
                });
            }
        }
    }
    out.retain(|s| s.configurations.len() > 1);
    out
}

/// What an algorithmic part's manifest says of its script,
/// worked out by the app at the commit, so the server reads a stored field
/// and runs no script.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlgoManifest {
    /// The script's text hashed (xxh3, 16 hex digits): what a release locks.
    pub script: String,
    /// The version of the functions it calls (`cad_algo::API`).
    pub api: u32,
    /// Each argument it declares, as the engine says it: name, label, kind,
    /// default, range, what it is one of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<serde_json::Value>,
    /// Why it cannot be released: it does not build at its defaults, or its
    /// part number does not change with every argument; with its line where
    /// one is to blame. None: it builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// A required property with no value at a commit: the
/// configurations where it has none, by name, of how many it has; none
/// named, the item has one configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsetProperty {
    pub key: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<String>,
    #[serde(default)]
    pub of: u32,
}

impl UnsetProperty {
    /// How many values it lacks: one a configuration, or the item's.
    pub fn count(&self) -> usize {
        self.configurations.len().max(1)
    }
}

/// A part number given to bodies of different shapes at a commit: several bodies in one configuration, or one body whose
/// shape differs between configurations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyNumberClash {
    pub number: String,
    /// The bodies given it, by name.
    pub bodies: Vec<String>,
    /// The configurations it is given in, by name; none: the item has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<String>,
}

/// A part number a body is given at a commit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyNumberUse {
    pub number: String,
    /// The body, by name.
    pub body: String,
    /// The configuration, by name; none: the item has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<String>,
}

/// Another item in the organisation that holds a part number:
/// the version it is shown as gives it (main's, else its newest), a revision
/// of it released it, or a release of it not yet decided holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberHolder {
    /// The number, as the holder gives it.
    pub number: String,
    /// The holder; nil, and no title, configuration or body, where it is in
    /// a project the caller is not in: the number alone.
    pub item: ItemId,
    pub title: String,
    /// Where the holder gives it: a configuration, a body, by name; none:
    /// the item's own number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// A revision of it released it (or a release not yet decided holds it):
    /// else only the version it is shown as gives it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub released: bool,
}

/// A part number several items in the organisation hold, for
/// an Admin to see: each holder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateNumber {
    pub number: String,
    pub holders: Vec<NumberHolder>,
}

/// Configurations of one item that come to one part number (each configuration needs its own), by
/// name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedNumber {
    pub number: String,
    pub configurations: Vec<String>,
}

/// One configuration of an item's version, as its manifest lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemConfiguration {
    /// Its lasting id in the document.
    pub id: u64,
    pub name: String,
    /// The one a new use shows, and thumbnails are drawn from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// Its own part number and description; none: the item's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What each of the model's properties comes to in it, by key, those
    /// with a value: what search finds it by and a BOM
    /// line of it says. A store written before has none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    /// Made to show something, not a product (PROTOCOL
    /// 21): it gives no part number, so none is checked or held for it, and
    /// search does not find the item by it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display_only: bool,
}

/// One item a version uses: an assembly's component, a drawing's model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub item: ItemId,
    /// The version used when this one was committed.
    pub version: VersionId,
    /// What it follows; none: it stays pinned to `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<Follow>,
    pub kind: RefKind,
    /// How many: a component's instances, suppressed ones with them.
    #[serde(default = "one")]
    pub count: u32,
    /// How many of them the assembly's default configuration uses, those
    /// suppressed there left out: what a bill of materials lists. None: `count`. A store written before has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_default: Option<u32>,
    /// Which of the item's configurations are used, and how many times
    /// each: an assembly's components by the
    /// configuration of their part each is, a drawing's models by the one
    /// their views show; the part's default where none is named. Empty:
    /// the item has one configuration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<UsedConfiguration>,
    /// Which sets of an algorithmic part's arguments are used, and how many
    /// times each: an assembly's components by the set
    /// each is. Empty: the item is not an algorithmic part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<UsedSet>,
}

impl Reference {
    /// How many of it a bill of materials lists.
    pub fn listed(&self) -> u32 {
        self.in_default.unwrap_or(self.count)
    }
}

/// One set of an algorithmic part's arguments a reference uses: what the
/// server needs to list it, find it and bake it without running the script.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsedSet {
    /// Its key (`cad_core::algo::key`), the same whoever works it out.
    pub key: String,
    /// Every argument's value by its name, defaults filled in.
    #[serde(default)]
    pub values: BTreeMap<String, serde_json::Value>,
    /// What the script makes its part number for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    /// The values not their defaults, as a person reads them ("M4, 20 mm");
    /// empty: the defaults.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// How many of it: the most any one configuration of the assembly uses.
    #[serde(default = "one")]
    pub count: u32,
    /// How many the assembly's default configuration uses, those suppressed
    /// there left out, which a bill of materials lists.
    /// None: `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_default: Option<u32>,
}

impl UsedSet {
    /// How many of it a bill of materials lists.
    pub fn listed(&self) -> u32 {
        self.in_default.unwrap_or(self.count)
    }
}

/// One configuration of an item a reference uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsedConfiguration {
    /// Its lasting id in the item's document.
    pub id: u64,
    /// How many: the most any one configuration of the assembly uses.
    #[serde(default = "one")]
    pub count: u32,
    /// As [`Reference::in_default`], of this configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_default: Option<u32>,
}

impl UsedConfiguration {
    /// How many of it a bill of materials lists.
    pub fn listed(&self) -> u32 {
        self.in_default.unwrap_or(self.count)
    }
}

fn one() -> u32 {
    1
}

/// A part or sub-assembly an assembly keeps in its own file, no item of the
/// server's (virtual): what a bill of materials lists of it.
/// The items one uses are among its assembly's `references` too, counted
/// there with the rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VirtualPart {
    /// Its own among those of its assembly's file, whatever it is called.
    pub key: String,
    pub title: String,
    pub kind: ItemKind,
    /// How many the assembly's default configuration uses, those suppressed
    /// left out; in a virtual sub-assembly, how many one of it holds.
    pub qty: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    /// Its properties and material, as an item's manifest has them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<f64>,
    /// A sub-assembly's: the items in one of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<VirtualUse>,
    /// A sub-assembly's: the virtual parts in one of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub virtual_parts: Vec<VirtualPart>,
}

/// An item in a virtual sub-assembly, as its assembly's reference to the item
/// counts it: a set of an algorithmic part's arguments, a configuration, or
/// the item itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualUse {
    pub item: ItemId,
    /// [`UsedSet::key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    /// [`UsedConfiguration::id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<u64>,
    pub qty: u32,
}

/// What a reference follows, rather than stay on one version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    /// The item's latest Production release: `"main"`.
    Main,
    /// A branch's latest commit, in Draft: `{"branch": id}`.
    Branch(BranchId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    /// An assembly's component.
    Component,
    /// A part or assembly a drawing shows.
    Model,
    /// A part whose sketches, planes, axes or points another part has copies
    /// of (`Manifest::interface_uses`): in where-used and in what a release
    /// holds, never in a manifest's `references`.
    Interface,
}

impl RefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RefKind::Component => "component",
            RefKind::Model => "model",
            RefKind::Interface => "interface",
        }
    }

    pub fn parse(s: &str) -> Option<RefKind> {
        Some(match s {
            "component" => RefKind::Component,
            "model" => RefKind::Model,
            "interface" => RefKind::Interface,
            _ => return None,
        })
    }
}

/// [`methods::CommitVersion`]'s params: a [`Commit`] to `branch`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommitTo {
    pub branch: BranchId,
    #[serde(flatten)]
    pub commit: Commit,
}

/// A new version on a branch: its file is in the store already.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub version: VersionId,
    /// The branch's head the work started from; none for an item's first
    /// version. A head that moved on refuses the commit.
    #[serde(default)]
    pub parent: Option<VersionId>,
    /// The version of another branch of the item merged into this one: the version's second parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<VersionId>,
    pub file: FileRef,
    pub manifest: Manifest,
    #[serde(default)]
    pub message: String,
    /// Keep the branch's lock after it; otherwise it is let go.
    #[serde(default)]
    pub keep_lock: bool,
}

/// A new item, its first branch and that branch's first version
/// ([`methods::AddItem`]); with `first.keep_lock` the branch stays locked to
/// the caller.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewItem {
    pub id: ItemId,
    pub project: ProjectId,
    pub kind: ItemKind,
    /// Its first branch's id and name.
    pub branch: BranchId,
    pub branch_name: String,
    /// The version it was copied from (Copy as New Item).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_from: Option<VersionId>,
    /// The uid of the document its file is, made with it
    /// and kept by every version: one item per document in an organisation,
    /// so a copy of an item's file (made in a file browser, or put back from
    /// where its Add moved it) is refused, and an assembly whose part's file
    /// went finds the item by it ([`methods::ItemsByUid`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    pub first: Commit,
}

/// The item a document's uid is ([`methods::ItemsByUid`]), and the version
/// its file became when it was added: what an assembly that used the file
/// was built against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ByUid {
    pub uid: String,
    pub item: ItemSummary,
    pub version: VersionId,
}

/// An item as listed: its title and part number as main says (its latest
/// Production release), or its latest version before it has one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemSummary {
    pub id: ItemId,
    pub project: ProjectId,
    pub kind: ItemKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    /// Its newest version, on any branch.
    pub latest: VersionId,
    /// Main: its latest Production release, what following main opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<Revision>,
    /// Its latest revision at the highest level it has reached (main, once
    /// it has one); none: never released.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    /// Who is editing it: its branches' locks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<Lock>,
    /// A release waiting for review holds one of its versions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_review: bool,
    /// Who added it to the PDM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<UserRef>,
    /// When its newest version was committed.
    #[serde(default)]
    pub changed_at: i64,
    /// The configurations of the version it shows, in
    /// its order; empty: it has one. Each is found by its name and its
    /// part number, with the item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<ItemConfiguration>,
}

impl ItemSummary {
    /// The part number it is shown by ([`number_shown`]).
    pub fn number_shown(&self) -> Option<&str> {
        number_shown(self.part_number.as_deref(), &self.configurations)
    }

    /// The configuration `query` (lower case) finds by its part number or
    /// its name, where it does not find the item by its own title or part
    /// number: what a search lists as `Angle Bracket › 80 mm`.
    pub fn configuration_found(&self, query: &str) -> Option<&ItemConfiguration> {
        let q = query.trim();
        if q.is_empty()
            || self.title.to_lowercase().contains(q)
            || self
                .part_number
                .as_deref()
                .is_some_and(|n| n.to_lowercase().contains(q))
        {
            return None;
        }
        let has = |text: Option<&str>| text.is_some_and(|t| t.to_lowercase().contains(q));
        self.configurations
            .iter()
            .find(|c| has(c.part_number.as_deref()))
            .or_else(|| self.configurations.iter().find(|c| has(Some(&c.name))))
    }
}

/// The one part number a list shows for an item: its `own`, else its default
/// configuration's, where each has one of its own and the item none: the one its picture is drawn from. What is checked and held is each
/// one's ([`Manifest::numbers_each`]).
pub fn number_shown<'a>(
    own: Option<&'a str>,
    configurations: &'a [ItemConfiguration],
) -> Option<&'a str> {
    let given = |n: &'a str| Some(n.trim()).filter(|n| !n.is_empty());
    own.and_then(given).or_else(|| {
        let c = (configurations.iter().find(|c| c.default)).or(configurations.first())?;
        (c.properties.get("part_number").map(String::as_str))
            .and_then(given)
            .or_else(|| c.part_number.as_deref().and_then(given))
    })
}

/// An item, its branches and who made it ([`methods::GetItem`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub summary: ItemSummary,
    pub branches: Vec<Branch>,
    pub created_by: UserRef,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub id: BranchId,
    pub item: ItemId,
    pub name: String,
    /// The version it was started from; none for the item's first branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<VersionId>,
    pub head: VersionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Lock>,
}

/// A branch started from one of an item's versions, locked to the caller on
/// this computer ([`methods::StartBranch`]): locking a version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewBranch {
    pub item: ItemId,
    pub id: BranchId,
    pub name: String,
    pub from: VersionId,
}

/// The one editor of a branch, on one computer, where their work not yet
/// committed is. Never broken.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub branch: BranchId,
    pub user: UserRef,
    pub device: DeviceRef,
    pub taken_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub id: VersionId,
    pub item: ItemId,
    pub branch: BranchId,
    /// 1, 2, 3 … across the item's branches, in the order committed.
    pub number: u32,
    /// The version before it on its branch, or the one its branch was
    /// started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<VersionId>,
    /// The version of another branch merged into its branch by this one: its second parent. Its branch may be deleted since,
    /// and then no list holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<VersionId>,
    pub file: FileRef,
    pub manifest: Manifest,
    pub message: String,
    /// Another item's version this item was copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_from: Option<VersionId>,
    pub created_by: UserRef,
    pub created_at: i64,
    /// What it was released as; none: Draft (or In Review).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<Revision>,
    /// The release waiting for review that holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_review: Option<ReleaseId>,
}

/// One use of an item ([`methods::WhereUsed`]): a branch whose head uses it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Use {
    pub item: ItemId,
    pub kind: ItemKind,
    pub title: String,
    pub branch: BranchId,
    pub version: VersionId,
    pub reference: Reference,
    /// The items it has copies of, where `reference` is
    /// [`RefKind::Interface`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interface: Vec<UsedInterfaceItem>,
}

/// An item of a part another part has a copy of, as where-used lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsedInterfaceItem {
    pub label: String,
    /// The version of the part the copy is of, by number.
    pub number: u32,
    /// The part's newest version has it changed or no longer offers it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

/// A failed request's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    /// In plain words, for the status bar.
    pub message: String,
    /// The lock in the way, with [`ErrorCode::Locked`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Lock>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The request makes no sense (a missing title, a bad hash). 400.
    Invalid,
    /// No token, a revoked one, or a wrong password. 401.
    Unauthorised,
    /// Signed in, but the role does not allow it. 403.
    Forbidden,
    /// 404.
    NotFound,
    /// Someone else holds the lock. 409, with the lock.
    Locked,
    /// The caller must hold the branch's lock on this computer first. 409.
    LockRequired,
    /// A name or an id is taken, or what was planned changed. 409.
    Conflict,
    /// Something committed is never changed. 409.
    WriteOnce,
    /// The server has no users yet: `POST /v1/setup` first. 409.
    NotSetUp,
    /// The server has its first user already. 409.
    AlreadySetUp,
    /// The server has no method by that name: it speaks another version of
    /// the API than the caller ([`PROTOCOL`]). 404.
    NoMethod,
    /// Too many tries (a wrong password, a wrong setup secret) from this
    /// address or for this account: the message says how long to wait. 429.
    TooMany,
    /// 500.
    Internal,
}

impl ErrorCode {
    /// The HTTP status it answers with.
    pub fn status(self) -> u16 {
        match self {
            ErrorCode::Invalid => 400,
            ErrorCode::Unauthorised => 401,
            ErrorCode::Forbidden => 403,
            ErrorCode::NotFound | ErrorCode::NoMethod => 404,
            ErrorCode::TooMany => 429,
            ErrorCode::Locked
            | ErrorCode::LockRequired
            | ErrorCode::Conflict
            | ErrorCode::WriteOnce
            | ErrorCode::NotSetUp
            | ErrorCode::AlreadySetUp => 409,
            ErrorCode::Internal => 500,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_are_plain_uuids_on_the_wire() {
        let id = ItemId::new();
        let v = serde_json::to_value(id).unwrap();
        assert_eq!(v, json!(id.0.to_string()));
        assert_eq!(id.0.get_version_num(), 7);
    }

    #[test]
    fn a_manifest_reads_with_only_a_title() {
        let m: Manifest = serde_json::from_value(json!({"title": "Bracket"})).unwrap();
        assert_eq!(m.title, "Bracket");
        assert!(m.references.is_empty() && m.properties.is_empty());
    }

    #[test]
    fn a_reference_follows_main_or_a_branch() {
        let b = BranchId::new();
        assert_eq!(serde_json::to_value(Follow::Main).unwrap(), json!("main"));
        assert_eq!(
            serde_json::to_value(Follow::Branch(b)).unwrap(),
            json!({"branch": b})
        );
    }

    #[test]
    fn a_reference_counts_one_unless_told() {
        let r: Reference = serde_json::from_value(json!({
            "item": ItemId::new(), "version": VersionId::new(), "kind": "component"
        }))
        .unwrap();
        assert_eq!(r.count, 1);
        assert_eq!(r.follows, None);
    }

    #[test]
    fn roles_order_by_what_they_allow() {
        assert!(Role::Viewer < Role::Editor && Role::Editor < Role::Approver);
        assert!(Role::Approver < Role::Admin);
        for r in [Role::Viewer, Role::Editor, Role::Approver, Role::Admin] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
        }
    }

    #[test]
    fn errors_say_their_status() {
        assert_eq!(ErrorCode::Locked.status(), 409);
        assert_eq!(ErrorCode::Unauthorised.status(), 401);
        let e: ApiError =
            serde_json::from_value(json!({"code": "lock_required", "message": "Take the lock"}))
                .unwrap();
        assert_eq!(e.code, ErrorCode::LockRequired);
    }
}
