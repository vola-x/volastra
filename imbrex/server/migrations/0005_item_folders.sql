-- Where an item is filed in its project: '' at the top,
-- else a folder's name ('Housing'); not versioned, moved with items.move.
-- Its own migration: a database already past 0001 gets it too.
alter table items add column folder text not null default '';
