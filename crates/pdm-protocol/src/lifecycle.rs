//! The lifecycle: levels, revision schemes,
//! approval, releases and their reviews, and the rules for what a release's
//! next revision is called, shared by the server (which enforces them) and
//! the app (which shows them before it asks).
//!
//! Draft → In Review → Released → Obsolete. A version is Draft until a
//! release holds it; In Review while a release that holds it waits for its
//! approvers; Released once one is final, at a level (Prototype or
//! Production) with a revision named by the level's scheme for its kind of
//! item. A release is never undone; a revision may be made Obsolete.

use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Prototype,
    /// Ranks above Prototype: a production revision serves where a
    /// prototype is asked for, not the other way.
    Production,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Prototype => "prototype",
            Level::Production => "production",
        }
    }

    pub fn parse(s: &str) -> Option<Level> {
        Some(match s {
            "prototype" => Level::Prototype,
            "production" => Level::Production,
            _ => return None,
        })
    }
}

// ------------------------------------------------------------------ settings

/// How an item's revisions are named at one level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionScheme {
    pub style: RevisionStyle,
    /// Before each label: `P` makes P1, P2.
    #[serde(default)]
    pub prefix: String,
    /// The first label after the prefix: `A`, `1`, `1.0.0` when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// Letters left out (`I`, `O`, `Q`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<char>,
    /// Numbers padded with zeros to this many digits (`01`).
    #[serde(default)]
    pub width: u32,
    /// A prototype scheme only: prototypes counted before each production
    /// revision, named after it: `B-P1`, `B-P2`, then `B`.
    #[serde(default)]
    pub before_production: bool,
    /// Dotted only: what a release raises unless it says.
    #[serde(default)]
    pub raise: Raise,
    /// The server refuses a label lower than the last (free text has no
    /// order).
    #[serde(default = "yes")]
    pub only_up: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionStyle {
    /// A, B, … Z, AA, AB, …
    Letters,
    /// 1, 2, 3 …
    Numbers,
    /// major.minor.patch.
    Dotted,
    /// Typed at each release; no order.
    FreeText,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Raise {
    Major,
    #[default]
    Minor,
    Patch,
}

impl RevisionScheme {
    pub fn letters() -> RevisionScheme {
        RevisionScheme {
            style: RevisionStyle::Letters,
            prefix: String::new(),
            start: None,
            skip: vec!['I', 'O', 'Q'],
            width: 0,
            before_production: false,
            raise: Raise::Minor,
            only_up: true,
        }
    }

    pub fn numbers(prefix: &str) -> RevisionScheme {
        RevisionScheme {
            style: RevisionStyle::Numbers,
            prefix: prefix.to_string(),
            skip: Vec::new(),
            ..RevisionScheme::letters()
        }
    }

    pub fn dotted() -> RevisionScheme {
        RevisionScheme {
            style: RevisionStyle::Dotted,
            skip: Vec::new(),
            ..RevisionScheme::letters()
        }
    }

    pub fn free_text() -> RevisionScheme {
        RevisionScheme {
            style: RevisionStyle::FreeText,
            skip: Vec::new(),
            only_up: false,
            ..RevisionScheme::letters()
        }
    }
}

/// Whether a level's releases wait for approvers, how many, and who.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub needed: bool,
    /// How many approvers must approve (other than who submitted it).
    pub approvers: u32,
    /// The least role that approves: [`Role::Approver`] (approvers and
    /// admins) or [`Role::Admin`] (admins only). Settings kept before it
    /// (API 10) are approvers'.
    #[serde(default = "approver")]
    pub by: Role,
}

/// Who approves where nothing says: approvers, and admins with them.
fn approver() -> Role {
    Role::Approver
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerLevel<T> {
    pub prototype: T,
    pub production: T,
}

impl<T> PerLevel<T> {
    pub fn get(&self, level: Level) -> &T {
        match level {
            Level::Prototype => &self.prototype,
            Level::Production => &self.production,
        }
    }

    pub fn get_mut(&mut self, level: Level) -> &mut T {
        match level {
            Level::Prototype => &mut self.prototype,
            Level::Production => &mut self.production,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerKind<T> {
    pub part: T,
    pub assembly: T,
    pub drawing: T,
}

impl<T> PerKind<T> {
    pub fn get(&self, kind: ItemKind) -> &T {
        match kind {
            ItemKind::Part => &self.part,
            ItemKind::Assembly => &self.assembly,
            ItemKind::Drawing => &self.drawing,
        }
    }

    pub fn get_mut(&mut self, kind: ItemKind) -> &mut T {
        match kind {
            ItemKind::Part => &mut self.part,
            ItemKind::Assembly => &mut self.assembly,
            ItemKind::Drawing => &mut self.drawing,
        }
    }

    pub fn all(&self) -> [&T; 3] {
        [&self.part, &self.assembly, &self.drawing]
    }
}

/// An org's or a project's lifecycle settings, all of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lifecycle {
    pub approval: PerLevel<Approval>,
    pub schemes: PerLevel<PerKind<RevisionScheme>>,
}

impl Default for Lifecycle {
    /// One person may release their own work; prototypes P1, P2, …;
    /// production A, B, … without I, O and Q.
    fn default() -> Lifecycle {
        let no = Approval {
            needed: false,
            approvers: 1,
            by: Role::Approver,
        };
        let prototype = RevisionScheme::numbers("P");
        let production = RevisionScheme::letters();
        Lifecycle {
            approval: PerLevel {
                prototype: no,
                production: no,
            },
            schemes: PerLevel {
                prototype: PerKind {
                    part: prototype.clone(),
                    assembly: prototype.clone(),
                    drawing: prototype,
                },
                production: PerKind {
                    part: production.clone(),
                    assembly: production.clone(),
                    drawing: production,
                },
            },
        }
    }
}

/// What a project sets differently from its org; none: the org's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overrides {
    #[serde(default)]
    pub approval: PerLevel<Option<Approval>>,
    #[serde(default)]
    pub schemes: PerLevel<PerKind<Option<RevisionScheme>>>,
}

impl Lifecycle {
    /// The org's settings with a project's overrides.
    pub fn with(&self, o: &Overrides) -> Lifecycle {
        let pick = |a: &Option<RevisionScheme>, b: &RevisionScheme| a.clone().unwrap_or(b.clone());
        let kinds = |o: &PerKind<Option<RevisionScheme>>, s: &PerKind<RevisionScheme>| PerKind {
            part: pick(&o.part, &s.part),
            assembly: pick(&o.assembly, &s.assembly),
            drawing: pick(&o.drawing, &s.drawing),
        };
        Lifecycle {
            approval: PerLevel {
                prototype: o.approval.prototype.unwrap_or(self.approval.prototype),
                production: o.approval.production.unwrap_or(self.approval.production),
            },
            schemes: PerLevel {
                prototype: kinds(&o.schemes.prototype, &self.schemes.prototype),
                production: kinds(&o.schemes.production, &self.schemes.production),
            },
        }
    }

    /// Why these settings cannot be kept, if they cannot.
    pub fn check(&self) -> Result<(), String> {
        for level in [Level::Prototype, Level::Production] {
            let a = self.approval.get(level);
            if a.needed && a.approvers == 0 {
                return Err(format!(
                    "Choose at least one approver for {} releases that need approval",
                    level.as_str()
                ));
            }
            if !matches!(a.by, Role::Approver | Role::Admin) {
                return Err("Releases can only be approved by approvers or by admins".into());
            }
            for s in self.schemes.get(level).all() {
                s.check()?;
                if s.before_production && level == Level::Production {
                    return Err("Only a prototype scheme can count before production".into());
                }
            }
        }
        Ok(())
    }
}

/// `methods::GetSettings`: an org's settings, and a project's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsView {
    pub org: Lifecycle,
    /// The project's overrides, when a project was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<Overrides>,
    /// What applies: the org's, with the project's overrides.
    pub effective: Lifecycle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub project: ProjectId,
    pub overrides: Overrides,
}

// ------------------------------------------------------------------ revisions

/// A label as a scheme orders it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Seq(u64),
    Dotted(u64, u64, u64),
}

impl RevisionScheme {
    fn alphabet(&self) -> Vec<char> {
        ('A'..='Z').filter(|c| !self.skip.contains(c)).collect()
    }

    fn default_start(&self) -> &'static str {
        match self.style {
            RevisionStyle::Letters => "A",
            RevisionStyle::Numbers => "1",
            RevisionStyle::Dotted => "1.0.0",
            RevisionStyle::FreeText => "",
        }
    }

    fn start_core(&self) -> String {
        match &self.start {
            Some(s) if !s.trim().is_empty() => s.trim().to_string(),
            _ => self.default_start().to_string(),
        }
    }

    /// Why the scheme cannot name anything, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        if self.prefix.chars().any(char::is_whitespace) {
            return Err("A revision's prefix cannot contain spaces".into());
        }
        if self.width > 9 {
            return Err("Numbers can have at most 9 digits".into());
        }
        if self.style == RevisionStyle::Letters {
            if self.skip.iter().any(|c| !c.is_ascii_uppercase()) {
                return Err("The letters to leave out must be capitals, A to Z".into());
            }
            if self.alphabet().len() < 2 {
                return Err("Keep at least two letters to count with".into());
            }
        }
        if self.style != RevisionStyle::FreeText && self.key(&self.start_core()).is_none() {
            return Err(format!("This scheme cannot start at {}", self.start_core()));
        }
        Ok(())
    }

    /// The order of a label's core (after the prefix), if it fits.
    fn key(&self, core: &str) -> Option<Key> {
        match self.style {
            RevisionStyle::Letters => {
                let alpha = self.alphabet();
                let n = alpha.len() as u64;
                let mut seq: u64 = 0;
                if core.is_empty() {
                    return None;
                }
                for c in core.chars() {
                    let i = alpha.iter().position(|a| *a == c)? as u64;
                    seq = seq.checked_mul(n)?.checked_add(i + 1)?;
                }
                Some(Key::Seq(seq))
            }
            RevisionStyle::Numbers => {
                if core.is_empty() || !core.chars().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                core.parse().ok().map(Key::Seq)
            }
            RevisionStyle::Dotted => {
                let parts: Vec<_> = core.split('.').collect();
                if parts.len() != 3 {
                    return None;
                }
                let n = |s: &str| -> Option<u64> {
                    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
                        return None;
                    }
                    s.parse().ok()
                };
                Some(Key::Dotted(n(parts[0])?, n(parts[1])?, n(parts[2])?))
            }
            RevisionStyle::FreeText => None,
        }
    }

    fn core_of(&self, key: Key) -> String {
        match key {
            Key::Seq(mut seq) if self.style == RevisionStyle::Letters => {
                let alpha = self.alphabet();
                let n = alpha.len() as u64;
                let mut out = Vec::new();
                while seq > 0 {
                    seq -= 1;
                    out.push(alpha[(seq % n) as usize]);
                    seq /= n;
                }
                out.iter().rev().collect()
            }
            Key::Seq(seq) => format!("{seq:0width$}", width = self.width as usize),
            Key::Dotted(a, b, c) => format!("{a}.{b}.{c}"),
        }
    }

    /// The core after `last`'s (none: the first), raised by `raise` when
    /// dotted. A last that does not fit (the scheme changed) starts again.
    fn next_core(&self, last: Option<&str>, raise: Raise) -> Option<String> {
        if self.style == RevisionStyle::FreeText {
            return None;
        }
        let last = last
            .and_then(|l| l.strip_prefix(self.prefix.as_str()))
            .and_then(|core| self.key(core));
        let key = match last {
            None => return Some(self.start_core()),
            Some(Key::Seq(n)) => Key::Seq(n + 1),
            Some(Key::Dotted(a, b, c)) => match raise {
                Raise::Major => Key::Dotted(a + 1, 0, 0),
                Raise::Minor => Key::Dotted(a, b + 1, 0),
                Raise::Patch => Key::Dotted(a, b, c + 1),
            },
        };
        Some(self.core_of(key))
    }

    fn order(&self, label: &str) -> Option<Key> {
        self.key(label.strip_prefix(self.prefix.as_str())?)
    }
}

/// What an item has been released as so far: its latest label at each
/// level, and how many prototypes since its latest production revision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub production: Option<String>,
    pub prototype: Option<String>,
    pub prototypes_since_production: u32,
}

/// Why a label cannot be a revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionError {
    /// Free text: the release must say it.
    NeedsLabel,
    /// It does not fit the scheme.
    DoesNotFit(String),
    /// It is not after the last, and the scheme only goes up.
    NotUp { label: String, last: String },
}

impl fmt::Display for RevisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RevisionError::NeedsLabel => write!(
                f,
                "Type a revision. This scheme does not number them for you."
            ),
            RevisionError::DoesNotFit(l) => write!(f, "{l} does not fit this scheme"),
            RevisionError::NotUp { label, last } => {
                write!(
                    f,
                    "{label} does not come after {last}. A new revision must be later than the last one."
                )
            }
        }
    }
}

/// An item's schemes, its kind's at both levels.
pub struct Schemes<'a> {
    pub prototype: &'a RevisionScheme,
    pub production: &'a RevisionScheme,
}

impl Lifecycle {
    pub fn schemes(&self, kind: ItemKind) -> Schemes<'_> {
        Schemes {
            prototype: self.schemes.prototype.get(kind),
            production: self.schemes.production.get(kind),
        }
    }
}

impl Schemes<'_> {
    /// The revision a release at `level` names next, after `history`.
    pub fn next(
        &self,
        level: Level,
        history: &History,
        raise: Option<Raise>,
    ) -> Result<String, RevisionError> {
        let production = |raise: Option<Raise>| {
            let s = self.production;
            s.next_core(history.production.as_deref(), raise.unwrap_or(s.raise))
                .map(|core| format!("{}{core}", s.prefix))
                .ok_or(RevisionError::NeedsLabel)
        };
        match level {
            Level::Production => production(raise),
            Level::Prototype => {
                let s = self.prototype;
                if s.before_production {
                    let base = production(None)?;
                    let n = history.prototypes_since_production as u64 + 1;
                    let n = format!("{n:0width$}", width = s.width as usize);
                    return Ok(format!("{base}-{}{n}", s.prefix));
                }
                s.next_core(history.prototype.as_deref(), raise.unwrap_or(s.raise))
                    .map(|core| format!("{}{core}", s.prefix))
                    .ok_or(RevisionError::NeedsLabel)
            }
        }
    }

    /// Whether `label` may be a release's revision at `level` after
    /// `history`: it fits the scheme and, where the scheme only goes up,
    /// comes after the last.
    pub fn check(&self, level: Level, history: &History, label: &str) -> Result<(), RevisionError> {
        let label = label.trim();
        if label.is_empty() {
            return Err(RevisionError::NeedsLabel);
        }
        let fits = |l: &str| RevisionError::DoesNotFit(l.to_string());
        match level {
            Level::Production => {
                let s = self.production;
                if s.style == RevisionStyle::FreeText {
                    return Ok(());
                }
                let key = s.order(label).ok_or_else(|| fits(label))?;
                if s.only_up
                    && let Some(last) = &history.production
                    && let Some(was) = s.order(last)
                    && key <= was
                {
                    return Err(RevisionError::NotUp {
                        label: label.to_string(),
                        last: last.clone(),
                    });
                }
                Ok(())
            }
            Level::Prototype if self.prototype.before_production => {
                // <next production>-<prefix><n>: only the one that comes next
                let want = self.next(Level::Prototype, history, None)?;
                if label == want {
                    Ok(())
                } else {
                    Err(fits(label))
                }
            }
            Level::Prototype => {
                let s = self.prototype;
                if s.style == RevisionStyle::FreeText {
                    return Ok(());
                }
                let key = s.order(label).ok_or_else(|| fits(label))?;
                if s.only_up
                    && let Some(last) = &history.prototype
                    && let Some(was) = s.order(last)
                    && key <= was
                {
                    return Err(RevisionError::NotUp {
                        label: label.to_string(),
                        last: last.clone(),
                    });
                }
                Ok(())
            }
        }
    }
}

// ------------------------------------------------------------------ releases

id!(
    /// A release: items at exact versions, released together at one level.
    ReleaseId
);

/// A revision an item was released as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub item: ItemId,
    pub level: Level,
    pub label: String,
    pub version: VersionId,
    pub release: ReleaseId,
    pub at: i64,
    #[serde(default)]
    pub obsolete: bool,
}

/// An item at a version, as a release is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    pub item: ItemId,
    pub version: VersionId,
}

/// `methods::PlanRelease`: what releasing these would hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanRelease {
    pub project: ProjectId,
    pub level: Level,
    /// What was picked; what each uses comes too.
    pub items: Vec<At>,
}

/// What a release of the picked items would hold: them and everything they
/// use, each item once at one version, with its next revision and what
/// stands in the way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub level: Level,
    pub lines: Vec<PlanLine>,
    pub approval: Approval,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanLine {
    pub item: ItemId,
    pub kind: ItemKind,
    pub title: String,
    pub version: VersionId,
    pub number: u32,
    /// What the version is now: its revision at this level or above, or the
    /// item's latest at any; none: Draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Revision>,
    /// The revision it becomes; none: it stays as it is (released at this
    /// level or above already), or the scheme needs a label typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub becomes: Option<String>,
    /// The newest Production revision the version comes from, through its
    /// parents: what it is based on, to say, never a block. Main may have moved on since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<Revision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
    /// The plan's other lines this one uses itself, so the
    /// release can be shown as the tree of what goes with what.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<ItemId>,
    /// The plan's other lines it has copies of items of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<ItemId>,
}

/// What a planned line asks of whoever releases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Problem {
    /// Someone else holds the lock of its branch: their work after this
    /// version stays Draft. Confirm, or pin it to a release.
    Editing { by: UserRef },
    /// Released as a prototype only; a production release uses production
    /// releases only, so it is released as production with this.
    OnlyPrototype { label: String },
    /// In another release waiting for review: not until that is decided.
    InReview { release: ReleaseId },
    /// Two versions of it are used: pin one.
    TwoVersions { versions: Vec<VersionId> },
    /// Its scheme is free text: type its revision.
    NeedsLabel,
    /// Required properties of its model are not set: set
    /// them, commit, and release that version.
    RequiredUnset { unset: Vec<UnsetProperty> },
    /// Part numbers its bodies are given clash: give each
    /// body of a different shape its own, commit, and release that version.
    BodyNumbersClash {
        clashes: Vec<crate::BodyNumberClash>,
    },
    /// An algorithmic part whose script does not build at its defaults, or
    /// whose part number does not change with every argument: fix the script, commit, and release that version.
    ScriptRefused { why: String },
    /// Its part numbers are held by other items in the organisation: give it a number of its own, commit, and release
    /// that version.
    NumberHeld { holders: Vec<crate::NumberHolder> },
    /// Configurations of it come to one part number: give
    /// each its own, commit, and release that version.
    ConfigurationsShareNumber { shared: Vec<crate::SharedNumber> },
    /// Its copies of another part's items are not as that part is released: update them, commit, and release that version.
    InterfaceMoved {
        /// The other part.
        item: ItemId,
        title: String,
        /// The items that changed since, by name.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changed: Vec<String>,
        /// Those it no longer offers.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        gone: Vec<String>,
    },
    /// Released parts, not in this release, have copies of its items as they
    /// were before this version.
    /// Only said: whether they must follow is for the user to decide.
    InterfaceUsers { users: Vec<InterfaceUser> },
}

/// A part whose latest release has copies of another part's items that are
/// not as that part is about to be released.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceUser {
    /// Nil, and no title, revision or items, where it is in a project the
    /// caller is not in: that there is one, alone.
    pub item: ItemId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The revision that has the old items.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    /// The items, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
}

impl Problem {
    /// Whether it stops the release until fixed (the others are confirmed).
    pub fn blocks(&self) -> bool {
        matches!(
            self,
            Problem::InReview { .. }
                | Problem::TwoVersions { .. }
                | Problem::NeedsLabel
                | Problem::RequiredUnset { .. }
                | Problem::BodyNumbersClash { .. }
                | Problem::ScriptRefused { .. }
                | Problem::NumberHeld { .. }
                | Problem::ConfigurationsShareNumber { .. }
                | Problem::InterfaceMoved { .. }
        )
    }
}

/// One item of a release as submitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub item: ItemId,
    pub version: VersionId,
    /// The revision, where it is typed (free text) or picked over the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Dotted schemes: what this release raises, over the scheme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raise: Option<Raise>,
    /// A message for this item alone, beside the release's:
    /// none, the release's message applies to it. Dropped on a line that
    /// stays as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// `methods::SubmitRelease`: released at once, or sent for review where the
/// level asks for approval.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubmitRelease {
    pub id: ReleaseId,
    pub project: ProjectId,
    pub level: Level,
    /// Every item the release holds, what each uses among them.
    pub lines: Vec<Line>,
    #[serde(default)]
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseState {
    InReview,
    /// Approved (or needing no approval) and holding a part with
    /// configurations: every configuration's geometry is
    /// baked first, on the computer that submitted it, and only when all of
    /// them build is the release made. Nothing is released yet: no
    /// revision, no main, and its items are in no other release.
    Baking,
    Released,
    Rejected,
    /// A configuration it holds does not build: no release was made, and
    /// what it held is Draft again ([`Release::not_released`] says why).
    NotReleased,
}

impl ReleaseState {
    pub fn as_str(self) -> &'static str {
        match self {
            ReleaseState::InReview => "in_review",
            ReleaseState::Baking => "baking",
            ReleaseState::Released => "released",
            ReleaseState::Rejected => "rejected",
            ReleaseState::NotReleased => "not_released",
        }
    }

    pub fn parse(s: &str) -> Option<ReleaseState> {
        Some(match s {
            "in_review" => ReleaseState::InReview,
            "baking" => ReleaseState::Baking,
            "released" => ReleaseState::Released,
            "rejected" => ReleaseState::Rejected,
            "not_released" => ReleaseState::NotReleased,
            _ => return None,
        })
    }

    /// Not decided yet: its items are in no other release until it is.
    pub fn open(self) -> bool {
        matches!(self, ReleaseState::InReview | ReleaseState::Baking)
    }
}

/// One item of a release, as it holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseLine {
    pub item: ItemId,
    pub kind: ItemKind,
    pub title: String,
    pub version: VersionId,
    pub number: u32,
    pub revision: String,
    /// Released as this already: the release holds it, names nothing new.
    pub stays: bool,
    /// Its own message, as [`Line::message`] gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// What a release's item uses, frozen: the exact version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Uses {
    pub item: ItemId,
    pub uses: ItemId,
    pub version: VersionId,
    pub kind: RefKind,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approved {
    pub by: UserRef,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rejection {
    pub by: UserRef,
    pub at: i64,
    pub comment: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub id: ReleaseId,
    pub project: ProjectId,
    pub level: Level,
    pub state: ReleaseState,
    pub message: String,
    pub submitted_by: UserRef,
    pub submitted_at: i64,
    pub lines: Vec<ReleaseLine>,
    pub uses: Vec<Uses>,
    /// How many approvers it waits for; 0 where none was asked.
    pub approvers_needed: u32,
    /// The least role that approves it, as its level said when it was
    /// submitted ([`Approval::by`]).
    #[serde(default = "approver")]
    pub approved_by: Role,
    pub approvals: Vec<Approved>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejection: Option<Rejection>,
    /// Why no release was made ([`ReleaseState::NotReleased`]): the
    /// configuration that does not build, the feature and what it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_released: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnRelease {
    pub release: ReleaseId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reject {
    pub release: ReleaseId,
    /// Why, for whoever submitted it.
    pub comment: String,
}

/// `methods::ListReleases`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReleaseQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ReleaseState>,
    /// Those waiting for the caller's approval.
    #[serde(default)]
    pub waiting_for_me: bool,
    #[serde(default)]
    pub submitted_by_me: bool,
}

// ------------------------------------------------------------------ outputs

id!(
    /// One file a release hands on: an item's STEP, PDF, DXF or thumbnail.
    OutputId
);

/// What an output is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    /// A part's or an assembly's exact geometry.
    Step,
    /// A drawing's sheets.
    Pdf,
    /// A drawing's sheets as CAD, made with its PDF: a server before it makes none, a
    /// client before it lists it as [`OutputKind::Other`].
    Dxf,
    /// A picture of any item, for lists (256 px).
    Thumbnail,
    /// The same, large (1024 px), for the item's page and to hand on.
    Picture,
    /// One configuration of a part baked: its bodies'
    /// exact geometry in a file beside the version's, made before the
    /// release is (a release holding it is [`ReleaseState::Baking`] until
    /// every one is done), read by whatever uses that configuration.
    Geometry,
    /// A kind a newer server makes that this client does not know: listed,
    /// never made here, so a new kind breaks no older list or event.
    #[serde(other)]
    Other,
}

impl OutputKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OutputKind::Step => "step",
            OutputKind::Pdf => "pdf",
            OutputKind::Dxf => "dxf",
            OutputKind::Thumbnail => "thumbnail",
            OutputKind::Picture => "picture",
            OutputKind::Geometry => "geometry",
            OutputKind::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<OutputKind> {
        Some(match s {
            "step" => OutputKind::Step,
            "pdf" => OutputKind::Pdf,
            "dxf" => OutputKind::Dxf,
            "thumbnail" => OutputKind::Thumbnail,
            "picture" => OutputKind::Picture,
            "geometry" => OutputKind::Geometry,
            _ => return None,
        })
    }

    /// The outputs a release makes of an item of `kind`.
    pub fn of(kind: ItemKind) -> &'static [OutputKind] {
        match kind {
            ItemKind::Part | ItemKind::Assembly => {
                &[OutputKind::Step, OutputKind::Thumbnail, OutputKind::Picture]
            }
            ItemKind::Drawing => &[
                OutputKind::Pdf,
                OutputKind::Dxf,
                OutputKind::Thumbnail,
                OutputKind::Picture,
            ],
        }
    }

    /// Its file's extension.
    pub fn ext(self) -> &'static str {
        match self {
            OutputKind::Step => "step",
            OutputKind::Pdf => "pdf",
            OutputKind::Dxf => "dxf",
            OutputKind::Thumbnail | OutputKind::Picture => "png",
            OutputKind::Geometry => cad_brand::STORE_EXT,
            OutputKind::Other => "bin",
        }
    }
}

/// The file a configuration's baked geometry is, beside its version's own
/// in the store: the name the app's engine looks for
/// beside a part's file (`cad_files::baked_name`, the same words), so
/// whatever uses that configuration of that version reads it and builds
/// nothing. It is the version's, the same for every release of it.
pub fn baked_name(configuration: u64) -> String {
    format!("baked-{configuration}.{}", cad_brand::STORE_EXT)
}

/// The file one set of an algorithmic part's arguments is baked into, beside
/// its version's own in the store: named by the set's key
/// (`baked-a<key>.vola`, `cad_files::baked_set_name`, the same words),
/// so whatever uses that set of that version reads it and runs no script.
pub fn baked_set_name(key: &str) -> String {
    format!("baked-a{key}.{}", cad_brand::STORE_EXT)
}

/// Whether `name` is a configuration's or a set's baked geometry
/// ([`baked_name`], [`baked_set_name`]).
pub fn is_baked_name(name: &str) -> bool {
    name.strip_prefix("baked-")
        .and_then(|n| n.strip_suffix(concat!(".", cad_brand::store_ext!())))
        .is_some_and(|id| match id.strip_prefix('a') {
            Some(key) => key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit()),
            None => !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()),
        })
}

/// Whether `name` may be an output's file beside a version's own in the
/// store: never a path, a dot name, the version's file (or its backups),
/// its records or what its commit keeps beside it. The client and the
/// server hold outputs to this one list.
pub fn output_name_ok(name: &str) -> bool {
    !(name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.starts_with('.')
        || name.starts_with(concat!("item.", cad_brand::store_ext!()))
        || matches!(
            name,
            "version.json" | "head.json" | "held.json" | "picture.png" | "features.json"
        ))
}

/// Where an output is: each moves only forward, done is final; a failed
/// one goes back to pending to be tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputState {
    Pending,
    Making,
    Uploading,
    Done,
    Failed,
}

impl OutputState {
    pub fn as_str(self) -> &'static str {
        match self {
            OutputState::Pending => "pending",
            OutputState::Making => "making",
            OutputState::Uploading => "uploading",
            OutputState::Done => "done",
            OutputState::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<OutputState> {
        Some(match s {
            "pending" => OutputState::Pending,
            "making" => OutputState::Making,
            "uploading" => OutputState::Uploading,
            "done" => OutputState::Done,
            "failed" => OutputState::Failed,
            _ => return None,
        })
    }

    /// Whether `self` may become `to`.
    pub fn may_become(self, to: OutputState) -> bool {
        use OutputState::*;
        matches!(
            (self, to),
            (Pending, Making)
                | (Pending, Failed)
                | (Making, Making)
                | (Making, Uploading)
                | (Making, Failed)
                | (Uploading, Done)
                | (Uploading, Failed)
                // taken again: its computer stopped mid-upload (a crash, a
                // quit), or another after it went quiet
                | (Uploading, Making)
                | (Failed, Pending)
        )
    }
}

/// An output's file, beside its version's own (`item.vola`) in the store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputFile {
    pub name: String,
    pub file: FileRef,
}

/// One output of a release.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub id: OutputId,
    pub release: ReleaseId,
    pub item: ItemId,
    pub version: VersionId,
    pub kind: OutputKind,
    /// The configuration of the item it is of; none: the
    /// item has one, or it is a drawing's or an assembly's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<OutputConfiguration>,
    /// The set of an algorithmic part's arguments it bakes: a geometry output of a set an assembly in the
    /// release uses. None: not a set's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<OutputSet>,
    pub state: OutputState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<OutputFile>,
    /// Whose computer is making it, or made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<UserRef>,
    /// That computer's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_on: Option<String>,
    /// That computer: each one works out `here` by it, an event's being
    /// the computer's that acted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_on_device: Option<crate::DeviceId>,
    /// Made on the caller's computer (claimed by it).
    #[serde(default)]
    pub here: bool,
    pub updated_at: i64,
}

/// The configuration an output is of, as its version's manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputConfiguration {
    pub id: u64,
    pub name: String,
}

/// The set of arguments a geometry output bakes, as the reference using it
/// says it: what the maker builds it from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputSet {
    pub key: String,
    #[serde(default)]
    pub values: BTreeMap<String, serde_json::Value>,
    /// The values not their defaults, as a person reads them; empty: the
    /// defaults.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
}

/// `methods::ListOutputs`: a release's outputs, or those of releases
/// submitted from this computer (`here`), newest release first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<ReleaseId>,
    #[serde(default)]
    pub here: bool,
}

/// `methods::SetOutput`: an output moved on; `done` with its file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetOutput {
    pub output: OutputId,
    pub state: OutputState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<OutputFile>,
    /// With `failed`, of a configuration's geometry: it does not build
    /// (`error` says which feature and why), so the release it is of is not
    /// made ([`ReleaseState::NotReleased`]). Without it a failure is tried
    /// again, as any output's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refuses: bool,
}

/// `methods::MakeObsolete`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Obsolete {
    pub item: ItemId,
    pub level: Level,
    pub revision: String,
    #[serde(default)]
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_kind_a_newer_server_makes_reads_as_other() {
        let k: OutputKind = serde_json::from_str("\"hologram\"").unwrap();
        assert_eq!(k, OutputKind::Other);
        let k: OutputKind = serde_json::from_str("\"picture\"").unwrap();
        assert_eq!(k, OutputKind::Picture);
        assert!(!output_name_ok("features.json") && !output_name_ok("item.vola.bad-1"));
        // either engine's version file
        assert!(!output_name_ok("item.vola") && !output_name_ok("item.vola.bad-1"));
        assert!(output_name_ok("Pump Housing C.png"));
    }

    fn h(production: Option<&str>, prototype: Option<&str>, since: u32) -> History {
        History {
            production: production.map(str::to_string),
            prototype: prototype.map(str::to_string),
            prototypes_since_production: since,
        }
    }

    fn defaults() -> Lifecycle {
        Lifecycle::default()
    }

    #[test]
    fn letters_count_without_i_o_q_and_go_on_past_z() {
        let s = RevisionScheme::letters();
        let next = |l: Option<&str>| s.next_core(l, Raise::Minor).unwrap();
        assert_eq!(next(None), "A");
        assert_eq!(next(Some("A")), "B");
        assert_eq!(next(Some("H")), "J");
        assert_eq!(next(Some("N")), "P");
        assert_eq!(next(Some("P")), "R");
        assert_eq!(next(Some("Z")), "AA");
        assert_eq!(next(Some("AZ")), "BA");
        assert_eq!(s.alphabet().len(), 23);
        assert!(s.key("I").is_none());
        assert!(s.key("AA") > s.key("Z"));
    }

    #[test]
    fn numbers_and_prefixes() {
        let mut s = RevisionScheme::numbers("P");
        assert_eq!(s.next_core(None, Raise::Minor).unwrap(), "1");
        assert_eq!(s.next_core(Some("P9"), Raise::Minor).unwrap(), "10");
        s.width = 2;
        assert_eq!(s.next_core(Some("P09"), Raise::Minor).unwrap(), "10");
        assert_eq!(s.next_core(Some("P1"), Raise::Minor).unwrap(), "02");
        // a label of another scheme starts again
        assert_eq!(s.next_core(Some("B"), Raise::Minor).unwrap(), "1");
    }

    #[test]
    fn dotted_raises_what_a_release_says() {
        let s = RevisionScheme::dotted();
        assert_eq!(s.next_core(None, Raise::Minor).unwrap(), "1.0.0");
        assert_eq!(s.next_core(Some("1.0.0"), Raise::Minor).unwrap(), "1.1.0");
        assert_eq!(s.next_core(Some("1.1.0"), Raise::Major).unwrap(), "2.0.0");
        assert_eq!(s.next_core(Some("2.0.3"), Raise::Patch).unwrap(), "2.0.4");
        assert!(s.key("1.10.0") > s.key("1.9.9"));
        assert!(s.key("1.0").is_none());
    }

    #[test]
    fn the_default_lifecycle_names_p1_and_a() {
        let l = defaults();
        let s = l.schemes(ItemKind::Part);
        assert_eq!(
            s.next(Level::Prototype, &h(None, None, 0), None).unwrap(),
            "P1"
        );
        assert_eq!(
            s.next(Level::Prototype, &h(None, Some("P1"), 1), None)
                .unwrap(),
            "P2"
        );
        assert_eq!(
            s.next(Level::Production, &h(None, Some("P2"), 2), None)
                .unwrap(),
            "A"
        );
        assert_eq!(
            s.next(Level::Production, &h(Some("A"), None, 0), None)
                .unwrap(),
            "B"
        );
        assert!(!l.approval.production.needed);
        assert_eq!(l.check(), Ok(()));
    }

    #[test]
    fn prototypes_before_production_are_named_after_the_next() {
        let mut l = defaults();
        l.schemes.prototype.part.before_production = true;
        let s = l.schemes(ItemKind::Part);
        assert_eq!(
            s.next(Level::Prototype, &h(None, None, 0), None).unwrap(),
            "A-P1"
        );
        assert_eq!(
            s.next(Level::Prototype, &h(None, Some("A-P1"), 1), None)
                .unwrap(),
            "A-P2"
        );
        assert_eq!(
            s.next(Level::Prototype, &h(Some("A"), Some("A-P2"), 0), None)
                .unwrap(),
            "B-P1"
        );
        assert_eq!(
            s.check(Level::Prototype, &h(Some("A"), None, 0), "B-P1"),
            Ok(())
        );
        assert!(
            s.check(Level::Prototype, &h(Some("A"), None, 0), "B-P2")
                .is_err()
        );
        let mut bad = defaults();
        bad.schemes.production.part.before_production = true;
        assert!(bad.check().is_err());
    }

    #[test]
    fn only_up_refuses_a_label_not_after_the_last() {
        let l = defaults();
        let s = l.schemes(ItemKind::Drawing);
        let hist = h(Some("C"), None, 0);
        assert_eq!(s.check(Level::Production, &hist, "D"), Ok(()));
        assert_eq!(s.check(Level::Production, &hist, "F"), Ok(()));
        assert!(matches!(
            s.check(Level::Production, &hist, "B"),
            Err(RevisionError::NotUp { .. })
        ));
        assert!(matches!(
            s.check(Level::Production, &hist, "C"),
            Err(RevisionError::NotUp { .. })
        ));
        assert!(matches!(
            s.check(Level::Production, &hist, "I"),
            Err(RevisionError::DoesNotFit(_))
        ));
        let mut down = defaults();
        down.schemes.production.drawing.only_up = false;
        assert_eq!(
            down.schemes(ItemKind::Drawing)
                .check(Level::Production, &hist, "B"),
            Ok(())
        );
    }

    #[test]
    fn free_text_is_typed_and_has_no_order() {
        let mut l = defaults();
        l.schemes.production.assembly = RevisionScheme::free_text();
        let s = l.schemes(ItemKind::Assembly);
        assert_eq!(
            s.next(Level::Production, &h(None, None, 0), None),
            Err(RevisionError::NeedsLabel)
        );
        assert_eq!(
            s.check(Level::Production, &h(Some("Zulu"), None, 0), "Alpha"),
            Ok(())
        );
        assert_eq!(
            s.check(Level::Production, &h(None, None, 0), "  "),
            Err(RevisionError::NeedsLabel)
        );
    }

    #[test]
    fn a_projects_overrides_win_where_set() {
        let org = defaults();
        let mut o = Overrides::default();
        o.approval.production = Some(Approval {
            needed: true,
            approvers: 2,
            by: Role::Approver,
        });
        o.schemes.production.drawing = Some(RevisionScheme::numbers(""));
        let e = org.with(&o);
        assert_eq!(e.approval.production.approvers, 2);
        assert!(!e.approval.prototype.needed);
        assert_eq!(e.schemes.production.drawing.style, RevisionStyle::Numbers);
        assert_eq!(e.schemes.production.part.style, RevisionStyle::Letters);
    }

    #[test]
    fn schemes_that_cannot_count_are_refused() {
        let mut s = RevisionScheme::letters();
        s.skip = ('A'..='Y').collect();
        assert!(s.check().is_err());
        let mut s = RevisionScheme::letters();
        s.start = Some("I".into());
        assert!(s.check().is_err());
        let mut l = defaults();
        l.approval.production = Approval {
            needed: true,
            approvers: 0,
            by: Role::Approver,
        };
        assert!(l.check().is_err());
    }
}
