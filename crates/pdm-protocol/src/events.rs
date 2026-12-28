//! What happened, as the server tells every connection allowed to see it:
//! a lock taken, a version committed, a branch made. Each has a sequence
//! number; a connection that comes back says the last it had and hears what
//! it missed, in order (`wire`).

use crate::*;

/// One thing that happened, numbered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Happened {
    /// Rises with each event, in the order they were committed.
    pub seq: u64,
    pub at: i64,
    /// Who did it, when someone did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserRef>,
    /// The project it happened in; none for the org's own (a user added).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectId>,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    ItemAdded {
        item: ItemSummary,
    },
    /// A version committed.
    VersionAdded {
        item: ItemId,
        branch: BranchId,
        version: VersionId,
        number: u32,
        title: String,
    },
    BranchAdded {
        branch: Branch,
    },
    /// Deleted, its versions with it: no list shows them after.
    BranchDeleted {
        item: ItemId,
        branch: BranchId,
        name: String,
    },
    LockTaken {
        item: ItemId,
        lock: Lock,
    },
    /// Unlocked by its holder, or with a commit that did not keep it.
    LockReleased {
        item: ItemId,
        branch: BranchId,
    },
    /// `by` asks the holder to unlock the branch; told to the holder only.
    UnlockAsked {
        item: ItemId,
        branch: BranchId,
        message: String,
    },
    /// `by` asks the holder to commit; told to the holder only.
    CommitAsked {
        item: ItemId,
        branch: BranchId,
        message: String,
    },
    /// A branch the hearer waited for is unlocked; told to them only.
    WaitOver {
        item: ItemId,
        branch: BranchId,
    },
    ProjectAdded {
        project: ProjectId,
        name: String,
    },
    MemberSet {
        project: ProjectId,
        member: Member,
    },
    /// An output of a release moved on (made, uploaded, done, failed).
    OutputChanged {
        output: crate::Output,
    },
    /// Taken out of a project: they no longer hear it.
    MemberRemoved {
        project: ProjectId,
        user: UserRef,
    },
    /// A user made an org admin or not any more.
    UserChanged {
        user: UserRef,
        admin: bool,
    },
    UserAdded {
        user: UserRef,
    },
    /// Told only to its user; that computer's connection ends after it.
    DeviceRevoked {
        user: UserId,
        device: DeviceId,
    },
    /// Sent for review: its approvers are asked.
    ReleaseSubmitted {
        release: ReleaseId,
        level: Level,
        lines: u32,
        approvers_needed: u32,
    },
    /// One more approver approved it; it is not final until all have.
    ReleaseApproved {
        release: ReleaseId,
        approvals: u32,
        approvers_needed: u32,
    },
    /// Final: these revisions exist from now on.
    Released {
        release: ReleaseId,
        level: Level,
        revisions: Vec<Revision>,
    },
    /// Rejected: what it held is Draft again.
    ReleaseRejected {
        release: ReleaseId,
        comment: String,
    },
    /// Approved, or needing no approval, and holding parts with
    /// configurations: each one's geometry is baked before the release is
    /// made.
    ReleaseBaking {
        release: ReleaseId,
        level: Level,
        /// How many there are to bake.
        configurations: u32,
    },
    /// A configuration it holds does not build: no release was made, and
    /// what it held is Draft again.
    ReleaseNotReleased {
        release: ReleaseId,
        why: String,
    },
    RevisionObsoleted {
        revision: Revision,
    },
    /// A version's file in the store differs from its hash, as `device`
    /// found: a computer holding a good copy in its cache puts it back.
    FileBad {
        item: ItemId,
        version: VersionId,
        device: DeviceRef,
    },
    /// An organisation's bend table saved or deleted: every list of them reads again.
    /// A part keeps its own copy, so no part changes by this.
    BendTablesChanged {
        table: BendTableId,
    },
    /// A material or finish of the organisation's saved or deleted: every list of them reads again. A part keeps its own
    /// copy, so no part changes by this.
    MaterialsChanged {
        material: MaterialId,
    },
    /// An organisation's property template saved or deleted: every list of them reads again. A model keeps its
    /// own copy, so no model changes by this.
    PropertyTemplatesChanged {
        template: PropertyTemplateId,
    },
    /// An organisation's sheet template saved or deleted: every list
    /// of them reads again. A drawing keeps its own copy, so no drawing changes by this.
    SheetLibraryChanged {
        entry: SheetLibraryId,
    },
    /// An organisation's sketch entity template saved or deleted: every list of them reads again. A sketch keeps its
    /// own copy of the version it put down, so no part changes by this.
    EntityTemplatesChanged {
        entry: EntityTemplateId,
    },
    /// `device` put a version's file back in the store from its cache.
    FilePutBack {
        item: ItemId,
        version: VersionId,
        device: DeviceRef,
    },
    /// A bookmark of the event's project was added, renamed, moved, deleted,
    /// or had items linked or taken out: its project's bookmarks are read
    /// again.
    BookmarksChanged {
        bookmark: BookmarkId,
    },
    /// The org's lifecycle settings (no project) or a project's overrides.
    SettingsChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_event_says_its_kind_beside_its_fields() {
        let h = Happened {
            seq: 7,
            at: 1,
            by: None,
            project: Some(ProjectId::new()),
            event: Event::LockReleased {
                item: ItemId::new(),
                branch: BranchId::new(),
            },
        };
        let v = serde_json::to_value(&h).unwrap();
        assert_eq!(v["event"]["kind"], json!("lock_released"));
        assert_eq!(serde_json::from_value::<Happened>(v).unwrap(), h);
    }
}
