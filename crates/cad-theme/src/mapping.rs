//! Base16 role mapping. The Base16 convention:
//!
//! | base | role (dark scheme)                 |
//! |------|------------------------------------|
//! | 00   | default background                 |
//! | 01   | lighter background (status bars)   |
//! | 02   | selection background               |
//! | 03   | comments, invisibles               |
//! | 04   | dark foreground (status bars)      |
//! | 05   | default foreground                 |
//! | 06   | light foreground                   |
//! | 07   | lightest foreground                |
//! | 08   | red (errors, deleted)              |
//! | 09   | orange (numbers, constants)        |
//! | 0A   | yellow (classes, warnings)         |
//! | 0B   | green (strings, success)           |
//! | 0C   | cyan (support, regex)              |
//! | 0D   | blue (functions, accent)           |
//! | 0E   | purple (keywords)                  |
//! | 0F   | brown (deprecated, embedded)       |
//!
//! Light schemes invert the grey ramp themselves (00 lightest, 07
//! darkest), so the same mapping applies; what a light ground needs
//! differently (light faces under dark edges, white paper, a backdrop and
//! shadows a step down rather than near black) consults the variant.

use crate::color::Rgba;
use crate::scheme::{Scheme, Variant};
use crate::tokens::{
    CadTokens, CodeTokens, DrawingTokens, IconTokens, OrnamentTokens, PdmTokens, TerminalTokens,
    Theme, UiTokens,
};

impl Theme {
    pub fn from_scheme(scheme: &Scheme) -> Theme {
        let b = |i: usize| scheme.base(i);
        let dark = scheme.variant == Variant::Dark;
        let black = Rgba::rgb(0.0, 0.0, 0.0);

        // Island layout: three backgrounds ordered by luminance. Schemes
        // disagree about whether base01 is lighter or darker than base00
        // (Tokyo Night: darker; Everforest, Zenburn, Monokai: lighter), so
        // order them instead of trusting the index.
        let (well, island) = if b(0x00).luminance() <= b(0x01).luminance() {
            (b(0x00), b(0x01))
        } else {
            (b(0x01), b(0x00))
        };
        // how far the backdrop, canvas and shadows go towards black: a
        // light theme needs only a step
        let (backdrop, canvas_dim, shadow_alpha) = if dark {
            (0.22, 0.12, 0.5)
        } else {
            (0.07, 0.05, 0.18)
        };
        let ui = UiTokens {
            bg_window: well.mix(black, backdrop),
            bg_base: well,
            bg_surface: island,
            bg_elevated: island.mix(b(0x02), 0.5),
            bg_hover: b(0x02).with_alpha(0.6),
            bg_selected: b(0x02),
            border: b(0x02),
            border_strong: b(0x03),
            border_focus: b(0x0D),
            text: b(0x05),
            text_muted: b(0x04),
            text_faint: b(0x03),
            text_strong: b(0x06),
            accent: b(0x0D),
            accent_fg: b(0x00),
            accent_bg: b(0x0D).with_alpha(0.16),
            text_selection: b(0x0D).with_alpha(0.4),
            error: b(0x08),
            warning: b(0x0A),
            success: b(0x0B),
            info: b(0x0C),
            error_bg: b(0x08).with_alpha(0.12),
            warning_bg: b(0x0A).with_alpha(0.12),
            success_bg: b(0x0B).with_alpha(0.12),
            // Show Me How: a scheme's orange, set per
            // bundled theme in `builtin::SHOW_ME`
            show_me: b(0x09),
            show_me_fg: b(0x00),
            show_me_bg: b(0x09).with_alpha(0.14),
            shadow: b(0x00).mix(black, 0.6).with_alpha(shadow_alpha),
            rollback_bar: b(0x0A),
            rollback_phantom: b(0x0A).with_alpha(0.5),
            scroll_thumb: b(0x04).with_alpha(0.45),
        };

        // Faces sit between the background and the foreground so edges and
        // sketch lines stay legible on top of them.
        let face = if dark {
            b(0x03).mix(b(0x04), 0.6)
        } else {
            b(0x02).mix(b(0x03), 0.3)
        };
        // edges and silhouettes in the foregrounds: light on a dark ground,
        // dark on a light one
        let edge = b(0x06);
        let silhouette = b(0x07);
        // the other way round, for Settings' Edge colour (`EdgeTone`): the
        // backgrounds' end, the one furthest from the foreground (schemes
        // do not order base00 to base02 alike)
        let ground = [b(0x00), b(0x01), b(0x02)]
            .into_iter()
            .min_by(|x, y| {
                let (lx, ly) = (x.luminance(), y.luminance());
                let (lx, ly) = if dark { (lx, ly) } else { (-lx, -ly) };
                lx.total_cmp(&ly)
            })
            .expect("three");
        let (edge_dark, edge_light) = if dark { (ground, edge) } else { (edge, ground) };
        let cad = CadTokens {
            viewport_bg_top: b(0x00).mix(b(0x01), 0.5),
            viewport_bg_bottom: b(0x00),
            // a sketch's grid is a faint guide, 70% see-through: at full
            // strength it competed with the sketch
            grid_major: b(0x02).with_alpha(0.3),
            grid_minor: b(0x01).mix(b(0x02), 0.5).with_alpha(0.3),
            axis_x: b(0x08),
            axis_y: b(0x0B),
            axis_z: b(0x0D),
            face,
            face_selected: b(0x0D).with_alpha(0.55),
            // Hover is the handles' yellow, unlike selection's blue: what a click would take, not what is taken.
            face_preselected: b(0x0A).with_alpha(0.35),
            edge,
            edge_dark,
            edge_light,
            base_edge: edge.with_alpha(0.45),
            edge_selected: b(0x0D),
            edge_preselected: b(0x0A),
            silhouette,
            datum_plane: b(0x0C).with_alpha(0.075),
            datum_plane_edge: b(0x0C).with_alpha(0.55),
            datum_axis: b(0x0A).with_alpha(0.8),
            sketch_under_constrained: b(0x0D),
            sketch_fully_constrained: b(0x05),
            sketch_conflicting: b(0x08),
            sketch_redundant: b(0x0A),
            sketch_missing: b(0x09),
            // lighter than the curves it is drawn for, which it distracted
            // from at full strength
            sketch_construction: b(0x04).with_alpha(0.6),
            sketch_context: b(0x04),
            sketch_external: b(0x0E),
            sketch_selected: b(0x0B),
            sketch_preselected: b(0x0A),
            sketch_preview: b(0x05).with_alpha(0.6),
            sketch_constraint_glyph: b(0x0C),
            sketch_dimension: b(0x0E),
            sketch_dimension_text: b(0x06),
            sketch_dimension_reference: b(0x04),
            sketch_snap: b(0x0A),
            sketch_origin: b(0x09),
            manipulator: b(0x0A),
            face_created: b(0x0A).with_alpha(0.35),
            // neither selection's blue nor hover's yellow
            direction_first: b(0x0E),
            direction_second: b(0x09),
            // a fill's guides: apart from its edges' accent blue, a
            // selection's and a hover's (never shown with a boundary's)
            guide: b(0x0E),
            explode_line: b(0x0E),
            // another part's interface: apart from the part's own sketches
            // (blue and the text's colour), hover's yellow and a selection
            interface: b(0x0E),
            // a flat pattern's bends: up and down told apart at a glance
            bend_up: b(0x0B),
            bend_down: b(0x09),
            // the face colour warmed: a cut, not a pick or a hover
            section_cap: face.mix(b(0x09), 0.45),
            // the cut's orange, stronger than a hover's tint: what goes
            face_removed: b(0x09).with_alpha(0.75),
            // the error red: where a knit is not closed
            edge_open: b(0x08),
            // the strong foreground: a white centre
            gizmo_centre: b(0x06),
            // purple, as the dimensions' but thin and on the curve
            curvature_comb: b(0x0E),
            // green, yellow and red: draws, needs draft, locks
            draft_positive: b(0x0B),
            draft_requires: b(0x0A),
            draft_negative: b(0x08),
            // the selection's blue first, then apart from it and from
            // hover's yellow, a cut's orange and the error red
            pick_inputs: [b(0x0D), b(0x0E), b(0x0B), b(0x0C)],
            // cool and warm, both apart from the error red between them
            interference: [b(0x0C), b(0x09)],
            // Freeform's curves, in the text's colour
            free_curve: b(0x05),
        };

        // A sheet is a step lighter than the islands (darker in a light
        // scheme), its ink the scheme's foregrounds; annotations take the
        // sketch dimension's colour so they read as the app's, not the
        // model's.
        let drawing = DrawingTokens {
            canvas: ui.bg_base.mix(black, canvas_dim),
            // a light theme's sheet is white, as it prints
            paper: if dark {
                ui.bg_surface.mix(b(0x02), 0.22)
            } else {
                ui.bg_surface
            },
            paper_edge: b(0x03),
            line: b(0x06),
            line_thin: b(0x04),
            format: b(0x03),
            format_text: b(0x04),
            annotation: b(0x0E),
            annotation_text: b(0x06),
            revision: b(0x0E),
            draft_text: b(0x0A),
            explode_line: b(0x0E),
            sketch: b(0x0C),
            ghost_fill: b(0x0D).with_alpha(0.07),
        };

        // the PDM's states: each an existing base, so every
        // scheme has them; the backgrounds at 0.14
        let bg = |c: Rgba| c.with_alpha(0.14);
        let pdm = PdmTokens {
            draft: b(0x04),
            review: b(0x0A),
            prototype: b(0x0E),
            production: b(0x0B),
            obsolete: b(0x03),
            lock_mine: b(0x0D),
            lock_other: b(0x09),
            // every accent but main's green, the first the accent
            branches: [b(0x0D), b(0x0E), b(0x09), b(0x0C), b(0x08), b(0x0A)],
            newer: b(0x0C),
            bookmark: b(0x0A),
            added: b(0x0B),
            changed: b(0x0A),
            removed: b(0x08),
            host_local: b(0x09),
            host_cloud: b(0x0D),
            invite: b(0x0E),
            prototype_bg: bg(b(0x0E)),
            production_bg: bg(b(0x0B)),
            obsolete_bg: bg(b(0x03)),
            newer_bg: bg(b(0x0C)),
        };

        // Coloured icons: each family the base its result
        // has in the view; the fill a fifth of it or so over the island
        let icon = IconTokens {
            sketch: b(0x0D),
            solid: b(0x0A),
            reference: b(0x0C),
            surface: b(0x0E),
            sheet: b(0x0B),
            annotation: b(0x0E),
            assembly: b(0x0E),
            neutral: b(0x04),
            fill_alpha: 0.22,
            outline_mix: 0.8,
        };

        // The start page's line art: figures inked in the
        // foreground, a light theme's a touch softer; hatching between the
        // borders
        // Base16's terminal colours; a Base24 scheme has brights of its own
        // (12 to 17), in other schemes each bright is its colour
        let bright = |i: usize, base24: usize| {
            if scheme.is_base24() { b(base24) } else { b(i) }
        };
        let terminal = TerminalTokens {
            ground: island,
            text: b(0x05),
            cursor: b(0x0D),
            cursor_text: b(0x00),
            selection: b(0x0D).with_alpha(0.3),
            ansi: [
                // black on a light ground is its darkest, not its lightest
                if dark { b(0x02) } else { b(0x07) },
                b(0x08),
                b(0x0B),
                b(0x0A),
                b(0x0D),
                b(0x0E),
                b(0x0C),
                // and white its lightest a word still shows in
                if dark { b(0x05) } else { b(0x04) },
                b(0x03),
                bright(0x08, 0x12),
                bright(0x0B, 0x14),
                bright(0x0A, 0x13),
                bright(0x0D, 0x16),
                bright(0x0E, 0x17),
                bright(0x0C, 0x15),
                if dark { b(0x07) } else { b(0x03) },
            ],
        };
        // a script's words by Base16's own roles
        let code = CodeTokens {
            text: b(0x05),
            keyword: b(0x0E),
            string: b(0x0B),
            symbol: b(0x0C),
            number: b(0x09),
            comment: b(0x03).mix(b(0x04), 0.35),
            function: b(0x0D),
            named: b(0x0A),
            constant: b(0x0C).mix(b(0x0D), 0.5),
            line_number: b(0x03),
            line_number_current: b(0x05),
            current_line: b(0x0D).with_alpha(if dark { 0.06 } else { 0.08 }),
        };
        let ornament = OrnamentTokens {
            dot: b(0x09),
            engrave: if dark {
                b(0x05)
            } else {
                b(0x05).mix(island, 0.1)
            },
            engrave_hatch: b(0x02).mix(b(0x03), 0.6),
            engrave_hole: well,
        };

        Theme {
            name: scheme.name.clone(),
            variant: scheme.variant,
            ui,
            cad,
            drawing,
            pdm,
            icon,
            ornament,
            terminal,
            code,
        }
    }
}

#[allow(dead_code)]
fn _assert_rgba_is_small(c: Rgba) -> [f32; 4] {
    c.to_array()
}
