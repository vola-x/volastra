-- Bookmarks in place of folders: a
-- bookmark lives in a project, nested under another of its project or at
-- its top, and links to items of any project; an item is in any number of
-- them, or none. A Smart Bookmark keeps a search
-- instead of links. Neither is versioned: where an item is bookmarked is
-- not its design, so these tables change as people file things.

create table bookmarks (
    id         uuid primary key,
    project_id uuid not null references projects (id),
    parent_id  uuid references bookmarks (id) on delete cascade,
    name       text not null,
    -- a Smart Bookmark's search (pdm_protocol::Search); null: links
    search     jsonb,
    created_by uuid references users (id),
    created_at timestamptz not null default now()
);
create index bookmarks_project on bookmarks (project_id);
create index bookmarks_parent on bookmarks (parent_id);
-- one name once among its siblings, whatever its case
create unique index bookmarks_name on bookmarks (
    project_id,
    coalesce(parent_id, '00000000-0000-0000-0000-000000000000'::uuid),
    lower(name)
);

create table bookmark_items (
    bookmark_id uuid not null references bookmarks (id) on delete cascade,
    item_id     uuid not null references items (id),
    added_by    uuid references users (id),
    added_at    timestamptz not null default now(),
    primary key (bookmark_id, item_id)
);
create index bookmark_items_item on bookmark_items (item_id);

-- Every folder becomes a bookmark of its name in its project, nested as its
-- path was ('Housing/Castings'), and each item is linked into its own: what
-- was filed stays where it was found.
do $$
declare
    r      record;
    seg    text;
    parent uuid;
    hit    uuid;
begin
    for r in select id, project_id, folder from items where folder <> '' order by folder loop
        parent := null;
        foreach seg in array string_to_array(r.folder, '/') loop
            seg := btrim(seg);
            continue when seg = '';
            hit := null;
            select b.id into hit from bookmarks b
             where b.project_id = r.project_id
               and b.parent_id is not distinct from parent
               and lower(b.name) = lower(seg);
            if hit is null then
                hit := gen_random_uuid();
                insert into bookmarks (id, project_id, parent_id, name)
                     values (hit, r.project_id, parent, seg);
            end if;
            parent := hit;
        end loop;
        if parent is not null then
            insert into bookmark_items (bookmark_id, item_id) values (parent, r.id)
                on conflict do nothing;
        end if;
    end loop;
end
$$;

alter table items drop column folder;
