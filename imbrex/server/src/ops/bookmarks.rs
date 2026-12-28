//! Bookmarks and Smart Bookmarks:
//! places in a project that link to items of any project, nested, an item
//! in any number of them or none. A bookmark is its project's: that
//! project's editors change it and its members see it. An item it links is
//! still its own project's, so a bookmark lists only the items its reader
//! may see. A Smart Bookmark keeps a search and links nothing.
//!
//! None of it is versioned and none of it is write-once: where an item is
//! bookmarked is not its design. Every change is audited and heard by the
//! bookmark's project (`Event::BookmarksChanged`).

use crate::AppState;
use crate::auth::{self, Caller};
use crate::error::{Failure, Result};
use crate::ops::items::item_ctx;
use pdm_protocol::methods::{BookmarkQuery, Done};
use pdm_protocol::{
    Bookmark, BookmarkId, Event, ItemId, Links, MoveBookmark, NewBookmark, OnBookmark, ProjectId,
    RenameBookmark, Role, Search, SetSearch,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use std::collections::HashMap;
use uuid::Uuid;

/// How deep bookmarks nest at most: a walk up a bookmark's parents stops
/// there, so a cycle (refused anyway) could never hang one.
const DEPTH_MAX: usize = 32;
/// How many items one call links or unlinks at most.
const LINKS_MAX: usize = 1000;
/// A name's length at most, in bytes.
const NAME_MAX: usize = 200;

// ------------------------------------------------------------------ methods

/// The bookmarks of every project the caller is in (an org admin's: all),
/// each with the items it links that the caller may see; with `only`, that
/// one alone, or none when it is gone or hidden (how a client hears of a
/// delete it was told of).
pub async fn list(s: &AppState, caller: &Caller, p: BookmarkQuery) -> Result<Vec<Bookmark>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<BookmarkRow> = sqlx::query_as(&format!(
        "{SELECT} where p.org_id = $1
            and ($2 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $3))
            and ($4::uuid is null or b.id = $4)
          order by lower(b.name), b.id"
    ))
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .bind(p.only.map(|b| b.0))
    .fetch_all(&mut *c)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut links = visible_links(&mut c, caller, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let items = links.remove(&r.id).unwrap_or_default();
            r.into_bookmark(items)
        })
        .collect())
}

/// A new bookmark at its project's top or in one of its bookmarks; with a
/// search, a Smart Bookmark (editors).
pub async fn add(s: &AppState, caller: &Caller, p: NewBookmark) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, p.project).await?;
    auth::need(role, Role::Editor, "add bookmarks")?;
    let name = name_of(&p.name)?;
    if let Some(parent) = p.parent {
        check_parent(&mut tx, p.project, parent).await?;
        let depth = ancestors(&mut tx, parent).await?.len() + 1;
        if depth >= DEPTH_MAX {
            return Err(Failure::invalid(format!(
                "Bookmarks can be at most {DEPTH_MAX} levels deep"
            )));
        }
    }
    check_free(&mut tx, p.project, p.parent, &name, None).await?;
    let id = BookmarkId::new();
    sqlx::query(
        "insert into bookmarks (id, project_id, parent_id, name, search, created_by)
         values ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id.0)
    .bind(p.project.0)
    .bind(p.parent.map(|b| b.0))
    .bind(&name)
    .bind(p.search.as_ref().map(Jsonb))
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.add",
            id.0,
            json!({"name": name, "parent": p.parent, "smart": p.search.is_some()}),
        )
        .await?;
    let b = load(&mut tx, caller, id).await?;
    changed(&mut tx, caller, p.project, id).await?;
    tx.commit().await?;
    Ok(b)
}

pub async fn rename(s: &AppState, caller: &Caller, p: RenameBookmark) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, "rename bookmarks")?;
    let name = name_of(&p.name)?;
    check_free(&mut tx, ctx.project, ctx.parent, &name, Some(p.bookmark)).await?;
    sqlx::query("update bookmarks set name = $2 where id = $1")
        .bind(p.bookmark.0)
        .bind(&name)
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.rename",
            p.bookmark.0,
            json!({ "name": name }),
        )
        .await?;
    let b = load(&mut tx, caller, p.bookmark).await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(b)
}

/// Puts a bookmark in another of its project, or at its top; never inside
/// itself.
pub async fn move_bookmark(s: &AppState, caller: &Caller, p: MoveBookmark) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, "move bookmarks")?;
    if let Some(parent) = p.parent {
        if parent == p.bookmark {
            return Err(Failure::invalid("A bookmark cannot be put inside itself"));
        }
        check_parent(&mut tx, ctx.project, parent).await?;
        let up = ancestors(&mut tx, parent).await?;
        if up.contains(&p.bookmark) {
            return Err(Failure::invalid(
                "A bookmark cannot be put inside a bookmark that it contains",
            ));
        }
        if up.len() + 1 >= DEPTH_MAX {
            return Err(Failure::invalid(format!(
                "Bookmarks can be at most {DEPTH_MAX} levels deep"
            )));
        }
    }
    check_free(&mut tx, ctx.project, p.parent, &ctx.name, Some(p.bookmark)).await?;
    sqlx::query("update bookmarks set parent_id = $2 where id = $1")
        .bind(p.bookmark.0)
        .bind(p.parent.map(|b| b.0))
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.move",
            p.bookmark.0,
            json!({ "parent": p.parent }),
        )
        .await?;
    let b = load(&mut tx, caller, p.bookmark).await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(b)
}

/// Deletes a bookmark and the bookmarks in it, and their links; the items
/// stay as they are.
pub async fn delete(s: &AppState, caller: &Caller, p: OnBookmark) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, "delete bookmarks")?;
    // its bookmarks and every link go with it (on delete cascade)
    sqlx::query("delete from bookmarks where id = $1")
        .bind(p.bookmark.0)
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.delete",
            p.bookmark.0,
            json!({ "name": ctx.name }),
        )
        .await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(Done {})
}

/// Links items into a bookmark: any the caller may see, of any project.
pub async fn link(s: &AppState, caller: &Caller, p: Links) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, &format!("add to {}", ctx.name))?;
    if ctx.smart {
        return Err(Failure::invalid(
            "A Smart Bookmark finds its own items, so items cannot be added to it",
        ));
    }
    let items = seen_items(&mut tx, caller, &p.items).await?;
    for item in &items {
        sqlx::query(
            "insert into bookmark_items (bookmark_id, item_id, added_by) values ($1, $2, $3)
             on conflict do nothing",
        )
        .bind(p.bookmark.0)
        .bind(item.0)
        .bind(caller.user.0)
        .execute(&mut *tx)
        .await?;
    }
    caller
        .audit(
            &mut tx,
            "bookmark.link",
            p.bookmark.0,
            json!({ "items": items }),
        )
        .await?;
    let b = load(&mut tx, caller, p.bookmark).await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(b)
}

/// Takes items' links out of a bookmark.
pub async fn unlink(s: &AppState, caller: &Caller, p: Links) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, &format!("remove from {}", ctx.name))?;
    let items = seen_items(&mut tx, caller, &p.items).await?;
    let ids: Vec<Uuid> = items.iter().map(|i| i.0).collect();
    sqlx::query("delete from bookmark_items where bookmark_id = $1 and item_id = any($2)")
        .bind(p.bookmark.0)
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.unlink",
            p.bookmark.0,
            json!({ "items": items }),
        )
        .await?;
    let b = load(&mut tx, caller, p.bookmark).await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(b)
}

/// A Smart Bookmark's search, changed.
pub async fn set_search(s: &AppState, caller: &Caller, p: SetSearch) -> Result<Bookmark> {
    let mut tx = s.pool.begin().await?;
    let ctx = bookmark_ctx(&mut tx, caller, p.bookmark).await?;
    auth::need(ctx.role, Role::Editor, "change Smart Bookmarks")?;
    if !ctx.smart {
        return Err(Failure::invalid(
            "Only a Smart Bookmark can save a search. This is a normal bookmark.",
        ));
    }
    sqlx::query("update bookmarks set search = $2 where id = $1")
        .bind(p.bookmark.0)
        .bind(Jsonb(&p.search))
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "bookmark.set_search",
            p.bookmark.0,
            json!({ "search": p.search }),
        )
        .await?;
    let b = load(&mut tx, caller, p.bookmark).await?;
    changed(&mut tx, caller, ctx.project, p.bookmark).await?;
    tx.commit().await?;
    Ok(b)
}

// ------------------------------------------------------------------ reads

const SELECT: &str = "select b.id, b.project_id, b.parent_id, b.name, b.search
       from bookmarks b join projects p on p.id = b.project_id";

#[derive(sqlx::FromRow)]
struct BookmarkRow {
    id: Uuid,
    project_id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
    search: Option<Jsonb<Search>>,
}

impl BookmarkRow {
    fn into_bookmark(self, items: Vec<ItemId>) -> Bookmark {
        Bookmark {
            id: BookmarkId(self.id),
            project: ProjectId(self.project_id),
            parent: self.parent_id.map(BookmarkId),
            name: self.name,
            items,
            search: self.search.map(|s| s.0),
        }
    }
}

/// One bookmark as the caller sees it.
async fn load(c: &mut PgConnection, caller: &Caller, id: BookmarkId) -> Result<Bookmark> {
    let row: BookmarkRow = sqlx::query_as(&format!("{SELECT} where b.id = $1"))
        .bind(id.0)
        .fetch_one(&mut *c)
        .await?;
    let items = visible_links(c, caller, &[id.0])
        .await?
        .remove(&id.0)
        .unwrap_or_default();
    Ok(row.into_bookmark(items))
}

/// The items each of these bookmarks links that the caller may see (a
/// member of the item's project, or an org admin), in the order linked.
async fn visible_links(
    c: &mut PgConnection,
    caller: &Caller,
    bookmarks: &[Uuid],
) -> Result<HashMap<Uuid, Vec<ItemId>>> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "select bi.bookmark_id, bi.item_id from bookmark_items bi
           join items i on i.id = bi.item_id
           join projects p on p.id = i.project_id
          where bi.bookmark_id = any($1) and p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))
          order by bi.added_at, bi.item_id",
    )
    .bind(bookmarks)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    let mut out: HashMap<Uuid, Vec<ItemId>> = HashMap::new();
    for (b, i) in rows {
        out.entry(b).or_default().push(ItemId(i));
    }
    Ok(out)
}

// ------------------------------------------------------------------ checks

struct BookmarkCtx {
    project: ProjectId,
    parent: Option<BookmarkId>,
    name: String,
    smart: bool,
    role: Role,
}

/// The bookmark, which must be in the caller's org, and the caller's role
/// in its project; its row is held to the end of the transaction.
async fn bookmark_ctx(
    c: &mut PgConnection,
    caller: &Caller,
    id: BookmarkId,
) -> Result<BookmarkCtx> {
    let row: Option<(Uuid, Option<Uuid>, String, bool)> = sqlx::query_as(
        "select b.project_id, b.parent_id, b.name, b.search is not null
           from bookmarks b join projects p on p.id = b.project_id
          where b.id = $1 and p.org_id = $2
          for update of b",
    )
    .bind(id.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((project, parent, name, smart)) = row else {
        return Err(Failure::not_found("That bookmark does not exist"));
    };
    let project = ProjectId(project);
    let role = auth::role(c, caller, project).await?;
    Ok(BookmarkCtx {
        project,
        parent: parent.map(BookmarkId),
        name,
        smart,
        role,
    })
}

/// A bookmark's name as given: trimmed, not blank, not too long.
fn name_of(name: &str) -> Result<String> {
    let name = auth::check_name(name, "the bookmark")?;
    if name.len() > NAME_MAX {
        return Err(Failure::invalid(format!(
            "A bookmark's name can have at most {NAME_MAX} characters"
        )));
    }
    Ok(name)
}

/// `parent` can hold a bookmark of `project`: it is that project's, and
/// not a Smart Bookmark.
async fn check_parent(c: &mut PgConnection, project: ProjectId, parent: BookmarkId) -> Result<()> {
    let row: Option<(Uuid, bool)> =
        sqlx::query_as("select project_id, search is not null from bookmarks where id = $1")
            .bind(parent.0)
            .fetch_optional(&mut *c)
            .await?;
    match row {
        None => Err(Failure::not_found(
            "The bookmark to put it in does not exist",
        )),
        Some((p, _)) if p != project.0 => Err(Failure::invalid(
            "A bookmark can only be put inside a bookmark of the same project",
        )),
        Some((_, true)) => Err(Failure::invalid(
            "A Smart Bookmark cannot contain other bookmarks",
        )),
        Some(_) => Ok(()),
    }
}

/// No other bookmark beside it in `parent` (or the project's top) has this
/// name, whatever its case.
async fn check_free(
    c: &mut PgConnection,
    project: ProjectId,
    parent: Option<BookmarkId>,
    name: &str,
    except: Option<BookmarkId>,
) -> Result<()> {
    let taken: Option<String> = sqlx::query_scalar(
        "select name from bookmarks
          where project_id = $1 and parent_id is not distinct from $2
            and lower(name) = lower($3) and id is distinct from $4",
    )
    .bind(project.0)
    .bind(parent.map(|b| b.0))
    .bind(name)
    .bind(except.map(|b| b.0))
    .fetch_optional(&mut *c)
    .await?;
    match taken {
        Some(t) => Err(Failure::conflict(format!("{t} already exists"))),
        None => Ok(()),
    }
}

/// The bookmarks `id` is in, nearest first (at most [`DEPTH_MAX`]).
async fn ancestors(c: &mut PgConnection, id: BookmarkId) -> Result<Vec<BookmarkId>> {
    let mut out = Vec::new();
    let mut at = id;
    while out.len() < DEPTH_MAX {
        let parent: Option<Option<Uuid>> =
            sqlx::query_scalar("select parent_id from bookmarks where id = $1")
                .bind(at.0)
                .fetch_optional(&mut *c)
                .await?;
        let Some(Some(p)) = parent else { break };
        at = BookmarkId(p);
        out.push(at);
    }
    Ok(out)
}

/// Each item once, each one the caller may see (else it is refused as not
/// found or not theirs to see).
async fn seen_items(
    c: &mut PgConnection,
    caller: &Caller,
    items: &[ItemId],
) -> Result<Vec<ItemId>> {
    if items.len() > LINKS_MAX {
        return Err(Failure::invalid(format!(
            "You can add at most {LINKS_MAX} items at a time"
        )));
    }
    let mut out: Vec<ItemId> = Vec::with_capacity(items.len());
    for &i in items {
        if out.contains(&i) {
            continue;
        }
        item_ctx(c, caller, i).await?;
        out.push(i);
    }
    Ok(out)
}

/// The bookmark's project hears that its bookmarks changed: last before
/// committing (`crate::events::emit`).
async fn changed(
    c: &mut PgConnection,
    caller: &Caller,
    project: ProjectId,
    bookmark: BookmarkId,
) -> Result<()> {
    caller
        .emit(c, Some(project), Event::BookmarksChanged { bookmark })
        .await
}
