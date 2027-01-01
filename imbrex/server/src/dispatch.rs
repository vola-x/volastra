//! One call of a method by name, its params and result as JSON: what the
//! WebSocket and `POST /v1/call/<method>` both do. The list below is every
//! method the server answers.

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use crate::ops::{
    admin, bend_tables, bom, bookmarks, entity_templates, interfaces, items, lifecycle, materials,
    me, outputs, part_numbers, property_templates, search, sheet_library, store,
};
use pdm_protocol::Method;
use pdm_protocol::methods::*;
use serde_json::Value;

macro_rules! dispatch {
    ($s:expr, $caller:expr, $name:expr, $params:expr; $($m:ty => $f:path,)*) => {{
        $(
            if $name == <$m as Method>::NAME {
                let params: <$m as Method>::Params = read($params)?;
                let result: <$m as Method>::Result = $f($s, $caller, params).await?;
                return serde_json::to_value(result)
                    .map_err(|e| Failure::internal(format!("a response could not be written: {e}")));
            }
        )*
        Err(Failure::no_method(format!("The server has no method {}", $name)))
    }};
}

/// Calls `method` as `caller` with `params` (null reads as `{}`).
pub async fn call(s: &AppState, caller: &Caller, method: &str, params: Value) -> Result<Value> {
    dispatch!(s, caller, method, params;
        GetMe => me::get,
        SignOut => me::sign_out,
        ListDevices => me::devices,
        RevokeDevice => me::revoke_device,
        ListUsers => admin::users,
        AddUser => admin::add_user,
        InviteUser => admin::invite,
        ListProjects => admin::projects,
        AddProject => admin::add_project,
        ListProjectUses => admin::project_uses,
        ListMembers => admin::members,
        SetRole => admin::set_role,
        RemoveMember => admin::remove_member,
        OrgMembers => admin::org_members,
        SetOrgMember => admin::set_org_member,
        SetStoreLocation => admin::set_store_location,
        StartUpdate => crate::updates::start,
        AnnounceUpdate => crate::updates::announce,
        ListOutputs => outputs::list,
        SetOutput => outputs::set,
        ListItems => items::list,
        ItemSummaries => items::summaries,
        AddItem => items::add,
        ItemsByUid => items::by_uid,
        GetItem => items::get,
        ListVersions => items::versions,
        WhereUsed => items::where_used,
        SearchItems => search::search,
        GetBom => bom::bom,
        ListBookmarks => bookmarks::list,
        AddBookmark => bookmarks::add,
        RenameBookmark => bookmarks::rename,
        MoveBookmark => bookmarks::move_bookmark,
        DeleteBookmark => bookmarks::delete,
        LinkItems => bookmarks::link,
        UnlinkItems => bookmarks::unlink,
        SetBookmarkSearch => bookmarks::set_search,
        GetVersion => items::version,
        GetClosure => items::closure,
        StoreUrls => store::urls,
        StoreUpload => store::upload,
        StoreUploaded => store::uploaded,
        CommitVersion => items::commit,
        StartBranch => items::start_branch,
        DeleteBranch => items::delete_branch,
        TakeLock => items::take_lock,
        ReleaseLock => items::release_lock,
        AskUnlock => items::ask_unlock,
        AskCommit => items::ask_commit,
        WaitUnlock => items::wait_unlock,
        ListRevisions => lifecycle::item_revisions,
        GetSettings => lifecycle::settings,
        SetOrgSettings => lifecycle::set_org_settings,
        SetProjectSettings => lifecycle::set_project_settings,
        ListBendTables => bend_tables::list,
        SaveBendTableMethod => bend_tables::save,
        DeleteBendTable => bend_tables::delete,
        ListMaterials => materials::list,
        SaveMaterialMethod => materials::save,
        DeleteMaterial => materials::delete,
        ListPropertyTemplates => property_templates::list,
        SavePropertyTemplateMethod => property_templates::save,
        DeletePropertyTemplate => property_templates::delete,
        ListSheetLibrary => sheet_library::list,
        SaveSheetLibraryMethod => sheet_library::save,
        DeleteSheetLibraryEntry => sheet_library::delete,
        ListEntityTemplates => entity_templates::list,
        SaveEntityTemplateMethod => entity_templates::save,
        DeleteEntityTemplate => entity_templates::delete,
        EntityTemplateVersions => entity_templates::versions,
        EntityTemplateAt => entity_templates::version,
        EntityTemplateUsedIn => entity_templates::used_in,
        NumbersHeld => part_numbers::held,
        InterfacesCommitted => interfaces::committed,
        DuplicateNumbers => part_numbers::duplicates,
        PlanRelease => lifecycle::plan,
        SubmitRelease => lifecycle::submit,
        ApproveRelease => lifecycle::approve,
        RejectRelease => lifecycle::reject,
        GetRelease => lifecycle::get,
        ListReleases => lifecycle::list,
        MakeObsolete => lifecycle::make_obsolete,
        UnknownVersions => store::unknown,
        ReportBadFile => store::bad,
        ReportPutBack => store::put_back,
    )
}

fn read<T: serde::de::DeserializeOwned>(params: Value) -> Result<T> {
    let params = if params.is_null() {
        Value::Object(Default::default())
    } else {
        params
    };
    serde_json::from_value(params)
        .map_err(|e| Failure::invalid(format!("The params are not valid: {e}")))
}
