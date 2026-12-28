//! The organisation's and its projects' settings in the app: members,
//! where each works and as what (roles are per project; the
//! organisation's page sets one across a member's projects), approval and
//! revision schemes per level and kind, and a project overriding the
//! organisation's one card at a time. Admins only. No GPUI; the views are
//! `pdm_admin_views`.

use crate::app_state::AppState;
use crate::pdm_link::Error as ClientError;
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_words::ui::pdm_admin as words;
use futures::FutureExt as _;
use pdm_protocol::lifecycle::{
    Level, Lifecycle, Overrides, ProjectSettings, Raise, RevisionScheme, RevisionStyle,
    SettingsView,
};
use pdm_protocol::methods::{
    AddProject, GetSettings, InviteUser, ListMembers, ListProjectUses, MaybeProject, NoParams,
    OnProject, OrgMembers, RemoveMember as RemoveMemberMethod, SetOrgMember as SetOrgMemberMethod,
    SetOrgSettings, SetProjectSettings, SetRole as SetRoleMethod,
};
use pdm_protocol::{
    Event, Happened, ItemKind, Member, NewInvite, NewProject, OrgMember, ProjectId, ProjectRole,
    RemoveMember, Role, SetOrgMember, SetRole, UserId,
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

/// Which page of the organisation's tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdminPage {
    #[default]
    Members,
    Approval,
    /// Everyone on the server and the devices they use.
    Devices,
    /// The server: where it runs, its address and version, and for the
    /// local Imbrex server its Warning Zone.
    Server,
    Project(ProjectId),
}

/// A project page's tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectTab {
    #[default]
    Approval,
    Members,
    General,
}

/// The organisation's tab: what it shows and what the server said.
#[derive(Clone, Debug, Default)]
pub struct Admin {
    pub page: AdminPage,
    pub tab: ProjectTab,
    /// The kind whose revision schemes show (`None`: parts).
    pub kind: Option<ItemKind>,
    pub members: Option<Vec<OrgMember>>,
    /// The people on Devices whose devices are listed under them.
    pub devices_open: std::collections::HashSet<pdm_protocol::UserId>,
    pub org: Option<SettingsView>,
    /// Each project's settings, its overrides with them.
    pub projects: HashMap<ProjectId, SettingsView>,
    /// Each project's members, as `members.list` said.
    pub project_members: HashMap<ProjectId, Vec<Member>>,
    /// Settings sent and not answered yet (the org's: `None`), and the
    /// next to send for each: one at a time, in order, each holding the
    /// edits before it, so the server never takes an older one last.
    pub(crate) sending: std::collections::HashSet<Option<ProjectId>>,
    pub(crate) waiting: HashMap<Option<ProjectId>, Result<Overrides, Lifecycle>>,
    /// The part numbers several items hold, as the server
    /// said when the Server page opened: none, not read yet.
    pub duplicates: Option<Vec<pdm_protocol::DuplicateNumber>>,
    /// Which other projects each project's items use, as
    /// the server said when the page opened or someone was last given a
    /// project: none, not read yet.
    pub uses: Option<Vec<pdm_protocol::ProjectUses>>,
}

/// The projects whose items those in `given` use that someone in `has`
/// (and `given`) is not in, each once, in the order the
/// server listed them.
pub(crate) fn uses_missing(
    uses: &[pdm_protocol::ProjectUses],
    given: &[ProjectId],
    has: &BTreeSet<ProjectId>,
) -> Vec<pdm_protocol::ProjectRef> {
    let mut out: Vec<pdm_protocol::ProjectRef> = vec![];
    for u in uses.iter().filter(|u| given.contains(&u.project)) {
        for p in &u.uses {
            if !has.contains(&p.id) && !given.contains(&p.id) && !out.iter().any(|o| o.id == p.id) {
                out.push(p.clone());
            }
        }
    }
    out
}

impl Admin {
    pub fn kind(&self) -> ItemKind {
        self.kind.unwrap_or(ItemKind::Part)
    }

    /// What applies where the page is: the org's, or a project's.
    pub fn shown(&self) -> Option<&Lifecycle> {
        match self.page {
            AdminPage::Project(p) => self.projects.get(&p).map(|v| &v.effective),
            _ => self.org.as_ref().map(|v| &v.org),
        }
    }
}

/// Where New Project… goes once the project is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AfterProject {
    /// Its page in the organisation's tab (its members to add).
    Admin,
    /// Its page in the PDM tab (New Project… in its list).
    Show,
    /// Add to the PDM of that document, asked with no project yet, goes on
    /// into it.
    Add(cad_core::ids::DocId),
}

/// An invitation made: who it is for, the link to
/// send them, until when it is good, and as what they join.
#[derive(Clone, Debug, PartialEq)]
pub struct Invited {
    pub name: String,
    pub link: String,
    pub expires_ms: i64,
    pub as_what: String,
}

/// A dialog of the organisation's tab.
#[derive(Clone, Debug, PartialEq)]
pub enum AdminDialog {
    /// Invite…: a new member, their role and projects; `made` once done,
    /// with the link to send them, shown once.
    Invite {
        role: Role,
        projects: BTreeSet<ProjectId>,
        made: Option<Invited>,
        /// Sent, not answered yet: a second Enter sends nothing.
        inviting: bool,
    },
    /// New Project…: its name (`admin.project_name`), and where the user is
    /// taken once it is made.
    NewProject { then: AfterProject },
    /// Add Member… to a project: who, and as what.
    AddMember {
        project: ProjectId,
        user: Option<UserId>,
        role: Role,
    },
    /// Delete… of one of the organisation's sheet templates: its id and title.
    DeleteTemplate { id: String, title: String },
    /// Delete… of one of the organisation's bend tables, from the Library: its id and name. Asked, as it goes for everyone.
    DeleteBendTable { id: String, name: String },
    /// Delete… of one of the organisation's sketch entity templates, from
    /// the Library: its id and name.
    DeleteEntityTemplate { id: String, name: String },
    /// Delete… of one of the organisation's materials or finishes, from the
    /// Library: its id and name.
    DeleteMaterial { id: String, name: String },
}

/// How many cards a project overrides.
pub fn overrides_count(o: &Overrides) -> usize {
    let a = [
        o.approval.prototype.is_some(),
        o.approval.production.is_some(),
    ];
    let s = [&o.schemes.prototype, &o.schemes.production]
        .into_iter()
        .flat_map(|k| k.all())
        .filter(|x| x.is_some())
        .count();
    a.into_iter().filter(|x| *x).count() + s
}

/// What a project sets differently, said plainly (the project page's
/// line under its name).
pub fn overrides_said(name: &str, o: &Overrides) -> String {
    let mut out: Vec<String> = Vec::new();
    for level in [Level::Prototype, Level::Production] {
        if let Some(a) = o.approval.get(level) {
            out.push(if a.needed {
                words::a_level_release_here_needs_approvers(&a.approvers, &level.as_str())
                    .to_string()
            } else {
                words::a_level_release_here_needs_no(&level.as_str()).to_string()
            });
        }
        for kind in [ItemKind::Part, ItemKind::Assembly, ItemKind::Drawing] {
            if let Some(s) = o.schemes.get(level).get(kind) {
                out.push(
                    words::level_kind_s_are_named_level2(
                        &kind.as_str(),
                        &level.as_str(),
                        &(preview(s, level, None).unwrap_or_default()),
                    )
                    .to_string(),
                );
            }
        }
    }
    match out.len() {
        0 => words::name_takes_the_organisations_settings(&name).to_string(),
        1 => words::name_takes_the_organisations_settings_except(&name, &(out[0])).to_string(),
        n => words::name_takes_the_organisations_settings_except_2(
            &out.join(cad_words::app::REASON_SEPARATOR.text()),
            &n,
            &name,
        )
        .to_string(),
    }
}

/// A scheme card's typed fields (`prefix`, `start`, `skip`), in the order
/// it draws them: its view shows these and Tab goes through them.
pub fn scheme_fields(level: Level, s: &RevisionScheme) -> Vec<&'static str> {
    match s.style {
        RevisionStyle::Letters if !s.prefix.is_empty() || level == Level::Prototype => {
            vec!["prefix", "skip"]
        }
        RevisionStyle::Letters => vec!["skip"],
        RevisionStyle::Numbers => vec!["prefix", "start"],
        RevisionStyle::Dotted => vec!["start"],
        RevisionStyle::FreeText => vec![],
    }
}

/// A scheme card's field's key (`admin.level.<level>.<what>`).
pub fn scheme_key(level: Level, what: &str) -> &'static str {
    match (level, what) {
        (Level::Prototype, "prefix") => "admin.level.prototype.prefix",
        (Level::Prototype, "start") => "admin.level.prototype.start",
        (Level::Prototype, _) => "admin.level.prototype.skip",
        (Level::Production, "prefix") => "admin.level.production.prefix",
        (Level::Production, "start") => "admin.level.production.start",
        (Level::Production, _) => "admin.level.production.skip",
    }
}

/// The first few labels a scheme gives (`P1, P2, P3, …`), as its card
/// says under it; a prototype counted before production names them after
/// the production revision coming (`A-P1, A-P2, … then A`).
pub fn preview(
    s: &RevisionScheme,
    level: Level,
    production: Option<&RevisionScheme>,
) -> Option<String> {
    use pdm_protocol::lifecycle::{History, PerKind, PerLevel};
    if s.style == RevisionStyle::FreeText {
        return Some(words::TYPED_AT_EACH_RELEASE.text().into());
    }
    let prod = production.cloned().unwrap_or_else(RevisionScheme::letters);
    let one = |x: &RevisionScheme| PerKind {
        part: x.clone(),
        assembly: x.clone(),
        drawing: x.clone(),
    };
    let lc = Lifecycle {
        approval: Lifecycle::default().approval,
        schemes: PerLevel {
            prototype: one(if level == Level::Prototype { s } else { &prod }),
            production: one(if level == Level::Production { s } else { &prod }),
        },
    };
    let schemes = lc.schemes(ItemKind::Part);
    let mut h = History::default();
    let mut out = Vec::new();
    if level == Level::Prototype && s.before_production {
        for _ in 0..2 {
            let l = schemes.next(Level::Prototype, &h, None).ok()?;
            out.push(l);
            h.prototypes_since_production += 1;
        }
        let then = schemes.next(Level::Production, &h, None).ok()?;
        return Some(
            words::join_then_then(&out.join(cad_words::app::LIST_SEPARATOR.text()), &then)
                .to_string(),
        );
    }
    let raises = [None, Some(Raise::Major)];
    for i in 0..3 {
        let raise = if s.style == RevisionStyle::Dotted && i == 2 {
            raises[1]
        } else {
            raises[0]
        };
        let l = schemes.next(level, &h, raise).ok()?;
        match level {
            Level::Production => h.production = Some(l.clone()),
            Level::Prototype => h.prototype = Some(l.clone()),
        }
        out.push(l);
    }
    let sep = if s.style == RevisionStyle::Dotted {
        " → "
    } else {
        ", "
    };
    Some(format!("{}{sep}…", out.join(sep)))
}

/// `"I, O, Q"` as letters left out.
fn letters_of(text: &str) -> Vec<char> {
    let mut v: Vec<char> = text
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// One field of a level's card changed: `what` and its `value` as
/// `pdm.set_level` takes them.
pub fn set_field(
    lc: &mut Lifecycle,
    level: Level,
    kind: ItemKind,
    what: &str,
    value: &Value,
) -> Result<(), cad_words::Text> {
    let text = || {
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string())
    };
    let flag = || {
        value
            .as_bool()
            .ok_or(cad_words::Text::from(words::ON_OR_OFF))
    };
    match what {
        "needed" => lc.approval.get_mut(level).needed = flag()?,
        "approvers" => {
            let n = value
                .as_u64()
                .or_else(|| text().trim().parse().ok())
                .ok_or(cad_words::Text::from(words::HOW_MANY_APPROVERS))?;
            lc.approval.get_mut(level).approvers = n.clamp(1, 9) as u32;
        }
        // who approves: approvers (admins with them), or admins only
        "by" => {
            lc.approval.get_mut(level).by = match text().as_str() {
                "approver" => pdm_protocol::Role::Approver,
                "admin" => pdm_protocol::Role::Admin,
                _ => return Err(words::APPROVERS_OR_ADMINS_ONLY.into()),
            }
        }
        _ => {
            let s = lc.schemes.get_mut(level).get_mut(kind);
            match what {
                "style" => {
                    let style = match text().as_str() {
                        "letters" => RevisionStyle::Letters,
                        "numbers" => RevisionStyle::Numbers,
                        "dotted" => RevisionStyle::Dotted,
                        "free_text" => RevisionStyle::FreeText,
                        other => return Err(words::no_revision_style_other(&other)),
                    };
                    if style != s.style {
                        // a fresh scheme of that style, keeping what carries over
                        let keep = (s.only_up, s.before_production);
                        *s = match style {
                            RevisionStyle::Letters => RevisionScheme::letters(),
                            RevisionStyle::Numbers => RevisionScheme::numbers(match level {
                                Level::Prototype => "P",
                                Level::Production => "",
                            }),
                            RevisionStyle::Dotted => RevisionScheme {
                                style,
                                ..RevisionScheme::numbers("")
                            },
                            RevisionStyle::FreeText => RevisionScheme {
                                style,
                                ..RevisionScheme::numbers("")
                            },
                        };
                        s.only_up = keep.0;
                        s.before_production = keep.1 && level == Level::Prototype;
                    }
                }
                "prefix" => s.prefix = text().trim().to_owned(),
                "start" => {
                    let t = text().trim().to_owned();
                    s.start = (!t.is_empty()).then_some(t);
                }
                "skip" => s.skip = letters_of(&text()),
                "before_production" => s.before_production = flag()?,
                "only_up" => s.only_up = flag()?,
                "raise" => {
                    s.raise = match text().as_str() {
                        "major" => Raise::Major,
                        "minor" => Raise::Minor,
                        "patch" => Raise::Patch,
                        other => {
                            return Err(words::a_release_raises_major_minor_or(&other));
                        }
                    }
                }
                other => return Err(words::pdm_set_level_no_other(&other)),
            }
        }
    }
    lc.check().map_err(crate::pdm_state::imbrex_said)
}

fn arg_uuid(args: &Value, k: &str) -> Option<uuid::Uuid> {
    args.get(k)
        .and_then(Value::as_str)
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
}

impl AppState {
    /// The project named in `args` (`{"project": id or name}`).
    fn admin_project_arg(&self, args: &Value) -> Option<ProjectId> {
        let s = args.get("project").and_then(Value::as_str)?;
        uuid::Uuid::parse_str(s).ok().map(ProjectId).or_else(|| {
            self.pdm
                .projects
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(s))
                .map(|p| p.id)
        })
    }

    /// The member named in `args` (`{"user": id or name}`).
    fn admin_user_arg(&self, args: &Value) -> Option<UserId> {
        let s = args.get("user").and_then(Value::as_str)?;
        uuid::Uuid::parse_str(s).ok().map(UserId).or_else(|| {
            self.pdm
                .admin
                .members
                .iter()
                .flatten()
                .find(|m| m.user.name.eq_ignore_ascii_case(s))
                .map(|m| m.user.id)
        })
    }

    /// The organisation's commands; `None` when `id` is not one.
    pub(crate) fn pdm_admin_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "pdm.org_settings" => match args.get("page").and_then(Value::as_str) {
                // the organisation's sheet templates are the Library's, for everyone
                Some("sheet_templates") => {
                    self.library_show_sheets();
                    Ok(())
                }
                Some("approval") => self.admin_open(AdminPage::Approval),
                Some("server") => self.admin_open(AdminPage::Server),
                Some("devices") => self.admin_open(AdminPage::Devices),
                _ => self.admin_open(AdminPage::Members),
            },
            "pdm.project_settings" => {
                match self
                    .admin_project_arg(args)
                    .or_else(|| self.pdm.projects.first().map(|p| p.id))
                {
                    Some(p) => {
                        self.pdm.admin.tab = match args.get("tab").and_then(Value::as_str) {
                            Some("members") => ProjectTab::Members,
                            Some("general") => ProjectTab::General,
                            _ => ProjectTab::Approval,
                        };
                        self.admin_open(AdminPage::Project(p))
                    }
                    None => Err(words::WHICH_PROJECT.into()),
                }
            }
            "pdm.invite" => self.admin_invite(args),
            "pdm.new_project" => self.admin_new_project(args),
            "pdm.set_role" => self.admin_set_role(args),
            "pdm.set_level" | "pdm.override" | "pdm.reset_override" => {
                self.admin_set_level(id, args)
            }
            _ => return None,
        };
        Some(r)
    }

    /// The Library's Sheet templates page in the PDM tab, where the
    /// organisation's sheet templates moved from this tab.
    fn library_show_sheets(&mut self) {
        self.pdm_show_tab(Some(crate::pdm_view::Page::Library {
            kind: crate::app_state::library::LibraryKind::Sheet,
        }));
    }

    fn admin_guard(&self) -> Result<(), cad_words::Text> {
        if !self.pdm.online() {
            return Err(self.pdm.away().into());
        }
        if !self.pdm.org_admin() {
            return Err(words::ONLY_AN_ADMIN_CHANGES_THE_ORGANISATIONS.into());
        }
        Ok(())
    }

    /// Opens the organisation's tab at `page`, asking for what it shows.
    fn admin_open(&mut self, page: AdminPage) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        // from Settings' Organisation Settings…: the page shows, not
        // behind Settings
        self.settings_commit();
        self.settings_view = None;
        self.pdm.view.org_open = true;
        self.start_page = true;
        self.page_tab = crate::app_state::PageTab::Org;
        self.admin_show(page);
        Ok(())
    }

    /// `pdm.ui` `admin_page`, `admin_tab`, `admin_kind`.
    pub(crate) fn pdm_admin_ui(&mut self, what: &str, args: &Value) -> Result<(), cad_words::Text> {
        let a = &mut self.pdm.admin;
        match what {
            "admin_page" => {
                let page = match args.get("page").and_then(Value::as_str) {
                    Some("approval") => AdminPage::Approval,
                    Some("server") => AdminPage::Server,
                    Some("devices") => AdminPage::Devices,
                    Some("sheet_templates") => {
                        self.library_show_sheets();
                        return Ok(());
                    }
                    Some("project") => AdminPage::Project(
                        self.admin_project_arg(args)
                            .ok_or(cad_words::Text::from(words::WHICH_PROJECT))?,
                    ),
                    _ => AdminPage::Members,
                };
                self.admin_show(page);
            }
            // a person's devices on Devices, listed or folded
            "admin_devices" => {
                let user = args
                    .get("user")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<pdm_protocol::UserId>(v).ok())
                    .ok_or(cad_words::Text::from(words::WHOSE_DEVICES))?;
                if !a.devices_open.remove(&user) {
                    a.devices_open.insert(user);
                }
            }
            "admin_tab" => {
                a.tab = match args.get("value").and_then(Value::as_str) {
                    Some("members") => ProjectTab::Members,
                    Some("general") => ProjectTab::General,
                    _ => ProjectTab::Approval,
                }
            }
            "admin_kind" => {
                a.kind = args
                    .get("value")
                    .and_then(Value::as_str)
                    .and_then(ItemKind::parse)
            }
            other => return Err(words::pdm_ui_no_other(&other)),
        }
        Ok(())
    }

    fn admin_show(&mut self, page: AdminPage) {
        self.pdm.admin.page = page;
        self.admin_load_members();
        // for Invite…'s projects
        self.admin_load_uses(None);
        self.admin_load_settings(None);
        // every project's overrides, for the sidebar's counts
        let projects: Vec<ProjectId> = self.pdm.projects.iter().map(|p| p.id).collect();
        for p in projects {
            self.admin_load_settings(Some(p));
        }
        if let AdminPage::Project(p) = page {
            self.admin_load_project_members(p);
        }
        if page == AdminPage::Server {
            self.admin_load_duplicates();
        }
    }

    /// The part numbers several items hold, for the Server page.
    fn admin_load_duplicates(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                async move {
                    let r = c
                        .call::<pdm_protocol::methods::DuplicateNumbers>(&NoParams {})
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(d) => s.pdm.admin.duplicates = Some(d),
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    fn admin_load_members(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                async move {
                    let r = c.call::<OrgMembers>(&NoParams {}).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(m) => s.pdm.admin.members = Some(m),
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    fn admin_load_settings(&mut self, project: Option<ProjectId>) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<GetSettings>(&MaybeProject { project }).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(v) => s.admin_settings_came(project, v),
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    fn admin_settings_came(&mut self, project: Option<ProjectId>, v: SettingsView) {
        match project {
            Some(p) => {
                self.pdm.admin.projects.insert(p, v);
            }
            None => self.pdm.admin.org = Some(v),
        }
    }

    /// Which other projects each project's items use; with
    /// `warn`, someone just given those projects is warned of the ones they
    /// are not in.
    fn admin_load_uses(&mut self, warn: Option<(UserId, Vec<ProjectId>)>) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<ListProjectUses>(&NoParams {}).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(u) => {
                            s.pdm.admin.uses = Some(u);
                            if let Some((user, given)) = warn {
                                s.admin_warn_uses(user, &given);
                            }
                        }
                        // a server before cannot say: no warning
                        Err(e) => log::warn!("{PDM}: which projects use which was not read: {e}"),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// `user` was given `given`: where its items use items in projects they
    /// are not in, a warning naming those, with a button to add them to
    /// each (a warning, never a refusal).
    fn admin_warn_uses(&mut self, user: UserId, given: &[ProjectId]) {
        let Some(uses) = self.pdm.admin.uses.as_deref() else {
            return;
        };
        let Some(m) = self
            .pdm
            .admin
            .members
            .iter()
            .flatten()
            .find(|m| m.user.id == user)
        else {
            return;
        };
        let has: BTreeSet<ProjectId> = m.projects.iter().map(|p| p.project).collect();
        let missing = uses_missing(uses, given, &has);
        if missing.is_empty() {
            return;
        }
        let who = m.user.name.clone();
        let name_of = |p: ProjectId| {
            self.pdm
                .projects
                .iter()
                .find(|x| x.id == p)
                .map(|x| x.name.clone())
        };
        let given_names: Vec<String> = given.iter().filter_map(|p| name_of(*p)).collect();
        let missing_names: Vec<String> = missing.iter().map(|p| p.name.clone()).collect();
        let them = cad_words::and_list_text(&missing_names);
        let title = words::add_who_to_projects_too(them.clone(), &who);
        let detail = words::the_items_in_given_use_items(
            missing.len(),
            cad_words::and_list_text(&given_names),
            them,
            &who,
        );
        let actions = missing
            .iter()
            .map(|p| {
                (
                    words::add_to_project(&p.name),
                    "pdm.set_role",
                    json!({ "user": user, "project": p.id, "member": true }),
                )
            })
            .collect();
        self.pdm_alert(title, Some(detail), actions);
    }

    fn admin_load_project_members(&mut self, project: ProjectId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<ListMembers>(&OnProject { project }).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(m) => {
                            s.pdm.admin.project_members.insert(project, m);
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    // ------------------------------------------------------------ members

    /// `pdm.set_role`: `{user, role}` across their projects (the
    /// organisation's page); `{user, project, role}` in one project;
    /// `{user, project, member: false}` out of it, `true` into it.
    fn admin_set_role(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        let user = self
            .admin_user_arg(args)
            .ok_or(cad_words::Text::from(words::WHO))?;
        let role = args
            .get("role")
            .and_then(Value::as_str)
            .and_then(Role::parse);
        let project = self.admin_project_arg(args);
        let member = args.get("member").and_then(Value::as_bool);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        match (project, member, role) {
            (Some(project), Some(false), _) => w.with_client(
                move |c| {
                    async move {
                        let r = c
                            .call::<RemoveMemberMethod>(&RemoveMember { project, user })
                            .await
                            .map(|_| ());
                        Box::new(move |s: &mut AppState| s.admin_changed(r, Some(project))) as Apply
                    }
                    .boxed()
                },
                |s| s.pdm_say_failed(s.pdm.away()),
            ),
            (Some(project), _, role) => {
                // given a project they were not in: warned where its items
                // use projects they are not in
                let joining = !self
                    .pdm
                    .admin
                    .members
                    .iter()
                    .flatten()
                    .find(|m| m.user.id == user)
                    .is_some_and(|m| m.projects.iter().any(|p| p.project == project));
                // into the project, as the role given or the one they have most
                let role = role
                    .or_else(|| {
                        self.pdm
                            .admin
                            .members
                            .iter()
                            .flatten()
                            .find(|m| m.user.id == user)
                            .and_then(|m| usual_role(&m.projects))
                    })
                    .unwrap_or(Role::Editor);
                let Some(w) = self.pdm.worker.as_mut() else {
                    return Err(crate::pdm_state::TURN_ON.into());
                };
                w.with_client(
                    move |c| {
                        async move {
                            let r = c
                                .call::<SetRoleMethod>(&SetRole {
                                    project,
                                    user,
                                    role,
                                })
                                .await
                                .map(|_| ());
                            Box::new(move |s: &mut AppState| {
                                let given = r.is_ok() && joining;
                                s.admin_changed(r, Some(project));
                                if given {
                                    s.admin_load_uses(Some((user, vec![project])));
                                }
                            }) as Apply
                        }
                        .boxed()
                    },
                    |s| s.pdm_say_failed(s.pdm.away()),
                )
            }
            (None, _, Some(role)) => w.with_client(
                move |c| {
                    async move {
                        let r = c
                            .call::<SetOrgMemberMethod>(&SetOrgMember {
                                user,
                                role: Some(role),
                                projects: None,
                            })
                            .await
                            .map(|_| ());
                        Box::new(move |s: &mut AppState| s.admin_changed(r, None)) as Apply
                    }
                    .boxed()
                },
                |s| s.pdm_say_failed(s.pdm.away()),
            ),
            (None, _, None) => return Err(words::AS_WHAT.into()),
        }
        Ok(())
    }

    /// A change came back: the members asked for again, or why not.
    fn admin_changed(&mut self, r: Result<(), ClientError>, project: Option<ProjectId>) {
        match r {
            Ok(()) => {
                self.admin_load_members();
                if let Some(p) = project {
                    self.admin_load_project_members(p);
                }
                self.pdm_load_projects();
            }
            Err(e) => self.pdm_failed(e),
        }
    }

    /// `pdm.invite`: opens Invite…; with `{"name", "email"}` (and
    /// `role`, `projects`) invites at once.
    fn admin_invite(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        if let (Some(name), Some(email)) = (
            args.get("name").and_then(Value::as_str),
            args.get("email").and_then(Value::as_str),
        ) {
            let role = args
                .get("role")
                .and_then(Value::as_str)
                .and_then(Role::parse)
                .unwrap_or(Role::Editor);
            let projects: BTreeSet<ProjectId> = match args.get("projects") {
                Some(Value::String(s)) if s == "all" => {
                    self.pdm.projects.iter().map(|p| p.id).collect()
                }
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(|v| self.admin_project_arg(&json!({ "project": v })))
                    .collect(),
                _ => BTreeSet::new(),
            };
            self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                role,
                projects: projects.clone(),
                made: None,
                inviting: false,
            }));
            return self.admin_invite_now(name.to_owned(), email.to_owned(), role, projects);
        }
        for k in ["admin.invite_name", "admin.invite_email"] {
            self.pdm.view.texts.remove(k);
        }
        self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
            role: Role::Editor,
            projects: BTreeSet::new(),
            made: None,
            inviting: false,
        }));
        self.pdm_focus("admin.invite_name");
        Ok(())
    }

    fn admin_invite_now(
        &mut self,
        name: String,
        email: String,
        role: Role,
        projects: BTreeSet<ProjectId>,
    ) -> Result<(), cad_words::Text> {
        let name = name.trim().to_owned();
        let email = email.trim().to_owned();
        if name.is_empty() || !email.contains('@') {
            return Err(words::A_NAME_AND_AN_EMAIL_ADDRESS.into());
        }
        if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite { inviting, .. })) =
            &mut self.pdm.view.dialog
        {
            *inviting = true;
        }
        // as the made dialog says it: "Editor in Pumps", "Admin"
        let as_what = if role == Role::Admin {
            words::ADMIN.text().to_owned()
        } else {
            let names: Vec<String> = self
                .pdm
                .projects
                .iter()
                .filter(|p| projects.contains(&p.id))
                .map(|p| p.name.clone())
                .collect();
            let word = crate::pdm_admin_views::role_word(role);
            if names.is_empty() {
                word.to_owned()
            } else {
                words::word_in_join(&names.join(cad_words::app::LIST_SEPARATOR.text()), &word)
                    .to_string()
            }
        };
        let server = crate::pdm_state::server_url(&self.settings.pdm.server);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let who = name.clone();
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<InviteUser>(&NewInvite {
                            email,
                            name,
                            admin: role == Role::Admin,
                            projects: if role == Role::Admin {
                                Vec::new()
                            } else {
                                projects
                                    .into_iter()
                                    .map(|project| ProjectRole { project, role })
                                    .collect()
                            },
                        })
                        .await;
                    Box::new(move |s: &mut AppState| {
                        let made = r.as_ref().ok().map(|inv| Invited {
                            name: who.clone(),
                            // a server that does not know its address says
                            // none: made from the one this app reaches it at
                            link: if inv.link.is_empty() {
                                format!("{}/join#{}", server.trim_end_matches('/'), inv.code)
                            } else {
                                inv.link.clone()
                            },
                            expires_ms: inv.expires_ms,
                            as_what: as_what.clone(),
                        });
                        if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                            made: shown,
                            inviting,
                            ..
                        })) = &mut s.pdm.view.dialog
                        {
                            *inviting = false;
                            if made.is_some() {
                                *shown = made;
                            }
                        }
                        match r {
                            Ok(_) => s.admin_load_members(),
                            Err(e) => s.pdm_failed(e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| {
                if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                    inviting,
                    ..
                })) = &mut s.pdm.view.dialog
                {
                    *inviting = false;
                }
                s.pdm_say_failed(s.pdm.away())
            },
        );
        Ok(())
    }

    /// `pdm.new_project`: opens New Project…; `{"name"}` makes it.
    fn admin_new_project(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        // from the PDM tab's list: its page there once made
        let then = if args.get("then").and_then(Value::as_str) == Some("show") {
            AfterProject::Show
        } else {
            AfterProject::Admin
        };
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            return self.admin_new_project_now(name.to_owned(), then);
        }
        self.admin_ask_project(then);
        Ok(())
    }

    /// The New Project dialog, and where it goes once made.
    pub(crate) fn admin_ask_project(&mut self, then: AfterProject) {
        self.pdm.view.texts.remove("admin.project_name");
        self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::NewProject {
            then,
        }));
        self.pdm_focus("admin.project_name");
    }

    /// Why an admin dialog's main button waits, while it does: what it
    /// needs typed or picked first (Invite's name and email, New Project's
    /// name, Add Member's person).
    pub(crate) fn admin_dialog_waits(&self, d: &AdminDialog) -> Option<&'static str> {
        let t = |k: &str| self.pdm.view.text(k).trim().to_owned();
        match d {
            AdminDialog::Invite { made: None, .. } if t("admin.invite_name").is_empty() => {
                Some(words::TYPE_THEIR_NAME.text())
            }
            AdminDialog::Invite { made: None, .. } if !t("admin.invite_email").contains('@') => {
                Some(words::TYPE_THEIR_EMAIL_ADDRESS.text())
            }
            AdminDialog::NewProject { .. } if t("admin.project_name").is_empty() => {
                Some(words::NAME_THE_PROJECT.text())
            }
            AdminDialog::AddMember { user: None, .. } => Some(words::PICK_WHO_TO_ADD.text()),
            _ => None,
        }
    }

    fn admin_new_project_now(
        &mut self,
        name: String,
        then: AfterProject,
    ) -> Result<(), cad_words::Text> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(words::A_PROJECT_NEEDS_A_NAME.into());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<AddProject>(&NewProject { name }).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(p) => {
                            s.pdm.view.dialog = None;
                            s.pdm.view.field = None;
                            s.pdm_load_projects();
                            // known at once, before the list comes again
                            if !s.pdm.projects.iter().any(|x| x.id == p.id) {
                                s.pdm.projects.push(p.clone());
                            }
                            match then {
                                // the Add that asked goes on, into it
                                AfterProject::Add(doc) => {
                                    s.pdm.view.pane_project = Some(p.id);
                                    let r = if s.pdm_show_doc(doc) {
                                        s.pdm_open_commit(false)
                                    } else {
                                        Err(words::THAT_DOCUMENT_IS_NOT_OPEN.into())
                                    };
                                    if let Err(e) = r {
                                        s.pdm_say_failed(e);
                                    }
                                }
                                AfterProject::Show => {
                                    s.run("pdm.show", serde_json::json!({ "project": p.id }));
                                }
                                AfterProject::Admin => {
                                    s.pdm.admin.tab = ProjectTab::Members;
                                    s.admin_show(AdminPage::Project(p.id));
                                }
                            }
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    // ------------------------------------------------------------ settings

    /// `pdm.set_level {level, what, value, kind?, project?}`: one
    /// field of a card; in a project it overrides that card.
    /// `pdm.override` copies the organisation's card into the
    /// project; `pdm.reset_override` takes the organisation's back.
    /// `what` is `approval` for those two, else a field.
    fn admin_set_level(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        let level = args
            .get("level")
            .and_then(Value::as_str)
            .and_then(Level::parse)
            .ok_or(cad_words::Text::from(words::PROTOTYPE_OR_PRODUCTION))?;
        let kind = args
            .get("kind")
            .and_then(Value::as_str)
            .and_then(ItemKind::parse)
            .unwrap_or_else(|| self.pdm.admin.kind());
        let what = args.get("what").and_then(Value::as_str).unwrap_or_default();
        let approval = matches!(what, "approval" | "needed" | "approvers" | "by");
        let project = match self.pdm.admin.page {
            AdminPage::Project(p) => Some(p),
            _ => None,
        }
        .filter(|_| args.get("project") != Some(&Value::Null))
        .or_else(|| self.admin_project_arg(args));
        let org =
            self.pdm
                .admin
                .org
                .as_ref()
                .map(|v| v.org.clone())
                .ok_or(cad_words::Text::from(
                    words::THE_SETTINGS_ARE_NOT_LOADED_YET,
                ))?;
        match project {
            None => {
                if id != "pdm.set_level" {
                    return Err(words::ONLY_A_PROJECT_OVERRIDES_THE_ORGANISATIONS.into());
                }
                let mut lc = org;
                set_field(
                    &mut lc,
                    level,
                    kind,
                    what,
                    args.get("value").unwrap_or(&Value::Null),
                )?;
                // kept at once, so an edit right after builds on this one
                // rather than on the server's last answer
                if let Some(v) = self.pdm.admin.org.as_mut() {
                    v.org = lc.clone();
                }
                self.admin_send(None, Err(lc));
            }
            Some(p) => {
                let view =
                    self.pdm
                        .admin
                        .projects
                        .get(&p)
                        .cloned()
                        .ok_or(cad_words::Text::from(
                            words::THE_PROJECTS_SETTINGS_ARE_NOT_LOADED,
                        ))?;
                let mut o = view.overrides.clone().unwrap_or_default();
                let mut effective = view.effective.clone();
                match id {
                    "pdm.reset_override" => {
                        if approval {
                            *o.approval.get_mut(level) = None;
                            *effective.approval.get_mut(level) = *org.approval.get(level);
                        } else {
                            *o.schemes.get_mut(level).get_mut(kind) = None;
                            *effective.schemes.get_mut(level).get_mut(kind) =
                                org.schemes.get(level).get(kind).clone();
                        }
                    }
                    "pdm.override" => {
                        if approval {
                            *o.approval.get_mut(level) = Some(*org.approval.get(level));
                        } else {
                            *o.schemes.get_mut(level).get_mut(kind) =
                                Some(org.schemes.get(level).get(kind).clone());
                        }
                    }
                    _ => {
                        let mut lc = view.effective.clone();
                        set_field(
                            &mut lc,
                            level,
                            kind,
                            what,
                            args.get("value").unwrap_or(&Value::Null),
                        )?;
                        if approval {
                            *o.approval.get_mut(level) = Some(*lc.approval.get(level));
                        } else {
                            *o.schemes.get_mut(level).get_mut(kind) =
                                Some(lc.schemes.get(level).get(kind).clone());
                        }
                        effective = lc;
                    }
                }
                // kept at once (as the organisation's above)
                if let Some(v) = self.pdm.admin.projects.get_mut(&p) {
                    v.overrides = Some(o.clone());
                    v.effective = effective;
                }
                self.admin_send(Some(p), Ok(o));
            }
        }
        Ok(())
    }

    /// Sends the organisation's settings (`Err`, the whole of them) or a
    /// project's overrides (`Ok`), and keeps what comes back.
    fn admin_send(&mut self, project: Option<ProjectId>, what: Result<Overrides, Lifecycle>) {
        // one at a time a scope: the latest waits for the one out
        if self.pdm.admin.sending.contains(&project) {
            self.pdm.admin.waiting.insert(project, what);
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.admin.sending.insert(project);
        w.with_client(
            move |c| {
                async move {
                    let r = match (project, what) {
                        (Some(project), Ok(overrides)) => {
                            c.call::<SetProjectSettings>(&ProjectSettings { project, overrides })
                                .await
                        }
                        (_, Err(lc)) => c.call::<SetOrgSettings>(&lc).await,
                        (None, Ok(_)) => {
                            Err(ClientError::Protocol(words::NO_PROJECT.text().into()))
                        }
                    };
                    Box::new(move |s: &mut AppState| {
                        s.pdm.admin.sending.remove(&project);
                        // a later edit waits: it holds this one, and what is
                        // shown is ahead of this answer already
                        if let Some(next) = s.pdm.admin.waiting.remove(&project) {
                            if let Err(e) = r {
                                s.pdm_failed(e);
                            }
                            s.admin_send(project, next);
                            return;
                        }
                        s.admin_settings_answered(project, r);
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.admin.sending.remove(&project);
                s.pdm.admin.waiting.remove(&project);
                s.pdm_say_failed(s.pdm.away())
            },
        );
    }

    fn admin_settings_answered(
        &mut self,
        project: Option<ProjectId>,
        r: Result<SettingsView, ClientError>,
    ) {
        match r {
            Ok(v) => {
                self.admin_settings_came(project, v);
                if project.is_none() {
                    // every project's effective settings follow
                    let ps: Vec<ProjectId> = self.pdm.admin.projects.keys().copied().collect();
                    for p in ps {
                        self.admin_load_settings(Some(p));
                    }
                }
            }
            Err(e) => self.pdm_failed(e),
        }
    }

    // ------------------------------------------------------------ dialogs

    /// Its dialogs' buttons (`pdm.dialog`).
    pub(crate) fn pdm_admin_dialog(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or_default();
        let Some(crate::pdm_dialogs::Dialog::Admin(d)) = self.pdm.view.dialog.clone() else {
            return Ok(());
        };
        match (d, what) {
            (AdminDialog::Invite { made: Some(_), .. }, "go") => {
                self.pdm.view.dialog = None;
                Ok(())
            }
            (AdminDialog::Invite { inviting: true, .. }, "go") => Ok(()),
            (AdminDialog::Invite { role, projects, .. }, "go") => {
                self.pdm_commit_field();
                let name = self.pdm.view.text("admin.invite_name").to_owned();
                let email = self.pdm.view.text("admin.invite_email").to_owned();
                self.admin_invite_now(name, email, role, projects)
            }
            (AdminDialog::Invite { .. }, "role") => {
                let r = args
                    .get("value")
                    .and_then(Value::as_str)
                    .and_then(Role::parse)
                    .ok_or(cad_words::Text::from(words::AS_WHAT))?;
                if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                    role, ..
                })) = &mut self.pdm.view.dialog
                {
                    *role = r;
                }
                Ok(())
            }
            (AdminDialog::Invite { .. }, "project") => {
                let all: Vec<ProjectId> = self.pdm.projects.iter().map(|p| p.id).collect();
                let one = self.admin_project_arg(args);
                if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::Invite {
                    projects,
                    ..
                })) = &mut self.pdm.view.dialog
                {
                    match one {
                        Some(p) => {
                            if !projects.remove(&p) {
                                projects.insert(p);
                            }
                        }
                        // all of them, or none
                        None if projects.len() == all.len() => projects.clear(),
                        None => *projects = all.into_iter().collect(),
                    }
                }
                Ok(())
            }
            (AdminDialog::DeleteTemplate { id, .. }, "go") => {
                self.pdm.view.dialog = None;
                self.delete_shared_template_now(&id)
            }
            (AdminDialog::DeleteBendTable { id, .. }, "go") => {
                self.pdm.view.dialog = None;
                self.run_result("evaluate.table_forget", json!({ "shared": id }))
            }
            (AdminDialog::DeleteMaterial { id, .. }, "go") => {
                self.pdm.view.dialog = None;
                self.delete_shared_look_now(&id)
            }
            (AdminDialog::DeleteEntityTemplate { id, .. }, "go") => {
                self.pdm.view.dialog = None;
                self.delete_entity_template_now(&id)
            }
            (AdminDialog::NewProject { then }, "go") => {
                self.pdm_commit_field();
                let name = self.pdm.view.text("admin.project_name").to_owned();
                self.admin_new_project_now(name, then)
            }
            (
                AdminDialog::AddMember {
                    project,
                    user,
                    role,
                },
                "go",
            ) => {
                let user = user.ok_or(cad_words::Text::from(words::PICK_WHO))?;
                self.pdm.view.dialog = None;
                self.admin_set_role(&json!({ "user": user, "project": project, "role": role }))
            }
            (AdminDialog::AddMember { .. }, "user" | "role") => {
                let u = arg_uuid(args, "user").map(UserId);
                let r = args
                    .get("value")
                    .and_then(Value::as_str)
                    .and_then(Role::parse);
                if let Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::AddMember {
                    user,
                    role,
                    ..
                })) = &mut self.pdm.view.dialog
                {
                    if let Some(u) = u {
                        *user = Some(u);
                    }
                    if let Some(r) = r {
                        *role = r;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Add Member… for a project (`pdm.ui` `add_member`).
    pub(crate) fn admin_add_member(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.admin_guard()?;
        let project = self
            .admin_project_arg(args)
            .ok_or(cad_words::Text::from(words::WHICH_PROJECT))?;
        self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Admin(AdminDialog::AddMember {
            project,
            user: None,
            role: Role::Editor,
        }));
        Ok(())
    }

    /// An event the organisation's tab shows.
    pub(crate) fn pdm_admin_heard(&mut self, h: &Happened) {
        let open = self.pdm.view.org_open;
        match &h.event {
            Event::SettingsChanged { .. } if open => {
                self.admin_load_settings(None);
                let ps: Vec<ProjectId> = self.pdm.admin.projects.keys().copied().collect();
                for p in ps {
                    self.admin_load_settings(Some(p));
                }
            }
            Event::UserAdded { .. }
            | Event::MemberSet { .. }
            | Event::MemberRemoved { .. }
            | Event::UserChanged { .. }
                if open =>
            {
                self.admin_load_members();
                if let AdminPage::Project(p) = self.pdm.admin.page {
                    self.admin_load_project_members(p);
                }
            }
            _ => {}
        }
    }
}

/// The role a member has most across their projects.
pub fn usual_role(projects: &[pdm_protocol::ProjectRole]) -> Option<Role> {
    let mut count: HashMap<Role, usize> = HashMap::new();
    for p in projects {
        *count.entry(p.role).or_default() += 1;
    }
    count
        .into_iter()
        .max_by_key(|(r, n)| (*n, *r))
        .map(|(r, _)| r)
}

/// A member's role as the organisation's page says it: admin for an org
/// admin, the one role they have everywhere, or `None` (several).
pub fn org_role(m: &OrgMember) -> Option<Role> {
    if m.user.admin {
        return Some(Role::Admin);
    }
    let roles: BTreeSet<Role> = m.projects.iter().map(|p| p.role).collect();
    match roles.len() {
        0 => Some(Role::Viewer),
        1 => roles.into_iter().next(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scheme_card_s_fields_are_those_its_style_shows() {
        let letters = RevisionScheme::letters();
        assert_eq!(
            scheme_fields(Level::Prototype, &letters),
            ["prefix", "skip"]
        );
        // production letters show a prefix only once one is set
        assert_eq!(scheme_fields(Level::Production, &letters), ["skip"]);
        assert_eq!(
            scheme_fields(Level::Prototype, &RevisionScheme::numbers("P")),
            ["prefix", "start"]
        );
        assert_eq!(
            scheme_fields(Level::Production, &RevisionScheme::dotted()),
            ["start"]
        );
        assert!(scheme_fields(Level::Production, &RevisionScheme::free_text()).is_empty());
        assert_eq!(
            scheme_key(Level::Production, "start"),
            "admin.level.production.start"
        );
    }

    #[test]
    fn previews_say_the_labels_coming() {
        let lc = Lifecycle::default();
        let proto = lc.schemes.prototype.part.clone();
        let prod = lc.schemes.production.part.clone();
        assert_eq!(
            preview(&proto, Level::Prototype, Some(&prod)).unwrap(),
            "P1, P2, P3, …"
        );
        assert_eq!(
            preview(&prod, Level::Production, None).unwrap(),
            "A, B, C, …"
        );
        let before = RevisionScheme {
            before_production: true,
            ..proto
        };
        assert_eq!(
            preview(&before, Level::Prototype, Some(&prod)).unwrap(),
            "A-P1, A-P2, … then A"
        );
        let mut dotted = Lifecycle::default();
        set_field(
            &mut dotted,
            Level::Production,
            ItemKind::Part,
            "style",
            &json!("dotted"),
        )
        .unwrap();
        let d = dotted.schemes.production.part.clone();
        assert_eq!(
            preview(&d, Level::Production, None).unwrap(),
            "1.0.0 → 1.1.0 → 2.0.0 → …"
        );
    }

    #[test]
    fn a_field_changes_its_card_and_nonsense_is_refused() {
        use pdm_protocol::lifecycle::Approval;
        let mut lc = Lifecycle::default();
        set_field(
            &mut lc,
            Level::Production,
            ItemKind::Part,
            "needed",
            &json!(true),
        )
        .unwrap();
        set_field(
            &mut lc,
            Level::Production,
            ItemKind::Part,
            "approvers",
            &json!(2),
        )
        .unwrap();
        assert_eq!(
            lc.approval.production,
            Approval {
                needed: true,
                approvers: 2,
                by: pdm_protocol::Role::Approver,
            }
        );
        set_field(
            &mut lc,
            Level::Production,
            ItemKind::Drawing,
            "skip",
            &json!("i, o q"),
        )
        .unwrap();
        assert_eq!(lc.schemes.production.drawing.skip, vec!['I', 'O', 'Q']);
        assert_eq!(
            lc.schemes.production.part.skip,
            vec!['I', 'O', 'Q'],
            "parts untouched"
        );
        set_field(
            &mut lc,
            Level::Prototype,
            ItemKind::Part,
            "prefix",
            &json!("X"),
        )
        .unwrap();
        assert_eq!(lc.schemes.prototype.part.prefix, "X");
        assert!(
            set_field(
                &mut lc,
                Level::Prototype,
                ItemKind::Part,
                "prefix",
                &json!("a b")
            )
            .is_err()
        );
        assert!(
            set_field(
                &mut lc,
                Level::Production,
                ItemKind::Part,
                "style",
                &json!("roman")
            )
            .is_err()
        );
    }

    #[test]
    fn a_projects_overrides_are_counted_and_said() {
        use pdm_protocol::lifecycle::Approval;
        let mut o = Overrides::default();
        assert_eq!(overrides_count(&o), 0);
        assert_eq!(
            overrides_said("Pump Line", &o),
            "Pump Line uses the organisation's settings."
        );
        o.approval.production = Some(Approval {
            needed: true,
            approvers: 2,
            by: pdm_protocol::Role::Approver,
        });
        assert_eq!(overrides_count(&o), 1);
        assert_eq!(
            overrides_said("Pump Line", &o),
            "Pump Line uses the organisation's settings except one: a production release here needs two approvers."
        );
    }

    #[test]
    fn a_members_role_is_one_or_several() {
        use pdm_protocol::{ProjectRole, User};
        let p = |r| ProjectRole {
            project: ProjectId(uuid::Uuid::new_v4()),
            role: r,
        };
        let mut m = OrgMember {
            user: User {
                id: UserId(uuid::Uuid::new_v4()),
                email: "a@example.com".into(),
                name: "A".into(),
                admin: false,
            },
            projects: vec![p(Role::Editor), p(Role::Editor)],
            last_seen: None,
            computers: Vec::new(),
        };
        assert_eq!(org_role(&m), Some(Role::Editor));
        m.projects.push(p(Role::Approver));
        assert_eq!(org_role(&m), None);
        assert_eq!(usual_role(&m.projects), Some(Role::Editor));
        m.user.admin = true;
        assert_eq!(org_role(&m), Some(Role::Admin));
    }
}
