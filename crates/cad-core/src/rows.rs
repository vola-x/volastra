//! The brain behind every list of rows: the feature tree,
//! the part's Outliner, an assembly's tree and a drawing's outliner. Each
//! list draws its own rows and keeps its own selection (a part's
//! `Selection`, the groups picked by their rows, an assembly's picks inside
//! components, a drawing's); what a click, a right-click and Hide do is
//! decided here, once, over the keys of the rows in the order the list
//! shows them, so every list behaves the same and a new list gets it all.
//!
//! - **A click** ([`Click`], [`pick`]): a plain click selects the row alone
//!   and is where a range starts; ⌘ (Ctrl off the Mac) adds the row or takes
//!   it out and moves the start there; Shift selects every row from the
//!   start to it in place of what was selected, the start staying where it
//!   was. Where the start is no longer selected or not a row of the list,
//!   Shift is a plain click.
//! - **A right-click** ([`keeps`]): on a row outside the selection, that
//!   row alone is selected; on one of the rows selected, they all stay and
//!   the menu is for all of them. The menu then shows only what acts on
//!   every row selected; the rest is hidden (`cad-ui`'s
//!   `menus::for_several`). A row selected as something
//!   else than its key (a body as its faces, a group as what it holds, a
//!   row inside an assembly's component) is asked of its own list.
//! - **Hide and Show** ([`shows`]): on several rows, Show only when every
//!   one is hidden, so one key goes both ways. What is hidden stays
//!   selected, so the key goes hide, show, hide on the same rows.
//!
//! A list's own rules stay its own: which rows a range may take (a drawing
//! ranges over one kind of row, an assembly over components apart from
//! mates), and how a key is written into its selection (a body is selected
//! as its faces). The list passes the keys; this module answers in keys.

/// What a click on a row asks for, from the keys held as it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The row alone; it is where a range starts.
    Plain,
    /// ⌘ (Ctrl off the Mac): the row added or taken out; the start moves to it.
    Toggle,
    /// Shift: every row from the start to this one.
    Range,
}

impl Click {
    /// A click's modifiers: Shift a range, ⌘ (`primary`: Ctrl off the Mac)
    /// one row in or out, neither a plain click.
    pub fn of(shift: bool, primary: bool) -> Self {
        if shift {
            Click::Range
        } else if primary {
            Click::Toggle
        } else {
            Click::Plain
        }
    }

    /// The `extend` a list's click command carries: ⌘ or Shift.
    pub fn extends(self) -> bool {
        self != Click::Plain
    }

    /// The `range` a list's click command carries: Shift.
    pub fn ranges(self) -> bool {
        self == Click::Range
    }
}

/// What a click leaves selected in a list: the rows, in the list's order for
/// a range, and where the next range starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked<K> {
    pub rows: Vec<K>,
    pub anchor: Option<K>,
}

/// A click on `clicked`, a row of a list showing `order`, with `selected`
/// its rows selected and `anchor` where a range starts. A range whose start
/// is no longer selected, or is not shown in `order` (none, or a row of
/// another list), is a plain click.
pub fn pick<K: Clone + PartialEq>(
    order: &[K],
    selected: &[K],
    anchor: Option<&K>,
    clicked: &K,
    click: Click,
) -> Picked<K> {
    let alone = || Picked {
        rows: vec![clicked.clone()],
        anchor: Some(clicked.clone()),
    };
    match click {
        Click::Plain => alone(),
        Click::Toggle => {
            let mut rows = selected.to_vec();
            match rows.iter().position(|k| k == clicked) {
                Some(i) => {
                    rows.remove(i);
                }
                None => rows.push(clicked.clone()),
            }
            Picked {
                rows,
                anchor: Some(clicked.clone()),
            }
        }
        Click::Range => {
            let end = order.iter().position(|k| k == clicked);
            let start = anchor
                .filter(|a| selected.contains(a))
                .and_then(|a| order.iter().position(|k| k == a));
            match (start, end) {
                (Some(s), Some(e)) => Picked {
                    rows: order[s.min(e)..=s.max(e)].to_vec(),
                    anchor: anchor.cloned(),
                },
                _ => alone(),
            }
        }
    }
}

/// A right-click on `clicked`: whether the selection stays as it is (the
/// row is one of those selected, and the menu is for all of them) or the
/// row is to be selected alone first.
pub fn keeps<K: PartialEq>(clicked: &K, selected: &[K]) -> bool {
    selected.contains(clicked)
}

/// Hide or Show on rows whose hidden states are `hidden`: Show only when
/// there is at least one and every one is hidden already, so one key (and
/// one menu row) goes both ways and never does the opposite of what it
/// says on a mixed selection.
pub fn shows(hidden: impl IntoIterator<Item = bool>) -> bool {
    let mut any = false;
    for h in hidden {
        if !h {
            return false;
        }
        any = true;
    }
    any
}
