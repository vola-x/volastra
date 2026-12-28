//! The Result row every tool that makes a solid, a thin wall or a
//! surface shares: Solid | Thin | Surface
//! (U), a wall's thickness and side under it; on Extrude, Revolve, Sweep
//! and Loft a menu under the title, the wall a section of its own. The one tool panel draws it
//! for a tool on its contract (`tool_panel`), Revolve's and Sweep's
//! panels for theirs; Extrude's own panel went with its move onto its
//! contract.

use crate::app_state::AppState;
use crate::controls::Segment;
use crate::feature_edit::{FeatureTool, ToolOption};
use crate::feature_extrude::{self as fx, Made};
use crate::feature_overlay::choice;
use crate::tool_words::ThinSide;
use cad_theme::Theme;
use cad_words::ui::feature_extrude_panel as words;
use gpui::{Entity, ParentElement, Styled, div};

/// Solid | Thin | Surface (U): one of three (a thin surface cannot be);
/// a wall's thickness and side under it. Extrude's Result,
/// and Revolve's, Sweep's and Loft's; `id` the tool's.
pub(crate) fn thin_result(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
    id: &'static str,
) -> gpui::Div {
    let made = fx::made(tool);
    let result_id = match id {
        "revolve" => "revolve-result",
        "sweep" => "sweep-result",
        "loft" => "loft-result",
        _ => "extrude-result",
    };
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(6.))
        .child(choice(
            state,
            t,
            result_id,
            vec![
                Segment::new(Made::Solid, words::SOLID.text())
                    .tip(words::A_SOLID_ITS_REGIONS_FILLED.text()),
                Segment::new(Made::Thin, words::THIN.text())
                    .tip(words::A_THIN_WALL_ALONG_THE_PROFILES.text()),
                Segment::new(Made::Surface, words::SURFACE.text())
                    .keyed(app.option_key(ToolOption::Surface))
                    .tip(words::A_SURFACE_BODY_THE_PROFILES_CURVES.text()),
            ],
            &made,
            |m, s| s.run("feature.option", serde_json::json!({ "result": m.word() })),
        ))
        .children(thin_wall(state, app, tool, t, id))
}

/// A thin wall's thickness and side while Thin is chosen: the Thin feature
/// section's, under Result's row where a tool has it there.
pub(crate) fn thin_wall(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
    id: &'static str,
) -> Option<gpui::Div> {
    let side_id = match id {
        "revolve" => "revolve-thin-side",
        "sweep" => "sweep-thin-side",
        "loft" => "loft-thin-side",
        _ => "extrude-thin-side",
    };
    let made = fx::made(tool);
    let mut body = div().flex().flex_col().gap(crate::kit::dense(6.));
    if let Some((_, side)) = tool.thin.filter(|_| made == Made::Thin) {
        let index = crate::feature_ops::fields(tool)
            .iter()
            .position(|f| f.label == crate::feature_ops::THICKNESS)
            .unwrap_or(0);
        // an open profile has no inside: its sides
        let open = open_profile(app, tool);
        let (one, two) = if open {
            (words::SIDE_1.text(), words::SIDE_2.text())
        } else {
            (words::OUTSIDE.text(), words::INSIDE.text())
        };
        body = body
            .child(crate::feature_ops_panel::field_row(
                state,
                tool,
                t,
                index,
                words::THICKNESS.text(),
            ))
            .child(choice(
                state,
                t,
                side_id,
                vec![
                    Segment::new(ThinSide::Outside, one).tip(if open {
                        words::THE_WALL_ON_ONE_SIDE_OF.text()
                    } else {
                        words::THE_WALL_OUTSIDE_THE_PROFILE.text()
                    }),
                    Segment::new(ThinSide::Inside, two).tip(if open {
                        words::THE_WALL_ON_THE_OTHER_SIDE.text()
                    } else {
                        words::THE_WALL_INSIDE_THE_PROFILE.text()
                    }),
                    Segment::new(ThinSide::MidPlane, words::MID_PLANE.text())
                        .tip(words::HALF_THE_WALL_EACH_SIDE.text()),
                ],
                &side,
                |side, s| {
                    let word = match side {
                        ThinSide::Outside => "outside",
                        ThinSide::Inside => "inside",
                        ThinSide::MidPlane => "mid_plane",
                    };
                    s.run("feature.option", serde_json::json!({ "thin_side": word }));
                },
            ));
        return Some(body);
    }
    None
}

/// Whether the profile is open curves (a whole sketch with no region):
/// a thin wall's sides are then Side 1 and Side 2. A loft's, when every
/// profile is.
fn open_profile(app: &AppState, tool: &FeatureTool) -> bool {
    use crate::feature_edit::Target;
    use crate::tool_words::Profile;
    let open = |sketch: &cad_core::ObjectName| {
        app.active()
            .and_then(|d| d.regions.get(sketch))
            .is_none_or(|r| r.is_empty())
    };
    match &tool.target {
        Target::Sketch(sketch, regions) if regions.is_empty() => open(sketch),
        Target::Profiles(profiles) => {
            !profiles.is_empty()
                && profiles.iter().all(|p| {
                    matches!(p, Profile::Sketch { sketch, regions } if regions.is_empty() && open(sketch))
                })
        }
        _ => false,
    }
}
