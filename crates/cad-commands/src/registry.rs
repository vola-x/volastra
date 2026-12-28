use crate::command::{CommandContext, CommandId, CommandSpec};
use indexmap::IndexMap;

#[derive(Clone, Debug, Default)]
pub struct CommandRegistry {
    specs: IndexMap<&'static str, CommandSpec>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// The registry with every built-in command.
    pub fn with_builtins() -> Self {
        let mut r = Self::new();
        for spec in crate::builtin::all() {
            r.register(spec);
        }
        r
    }

    /// Panics on duplicate ids: two commands with one id is a programming error.
    pub fn register(&mut self, spec: CommandSpec) {
        let id = spec.id.0;
        assert!(!self.specs.contains_key(id), "duplicate command id {id}");
        self.specs.insert(id, spec);
    }

    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.specs.get(id)
    }

    pub fn contains(&self, id: CommandId) -> bool {
        self.specs.contains_key(id.0)
    }

    pub fn iter(&self) -> impl Iterator<Item = &CommandSpec> {
        self.specs.values()
    }

    /// Commands whose `when` holds in `ctx`, in registration order.
    pub fn available(&self, ctx: &CommandContext) -> impl Iterator<Item = &CommandSpec> + '_ {
        let ctx = *ctx;
        self.specs.values().filter(move |s| s.when.holds(&ctx))
    }

    /// Keeps the commands `keep` says yes to: the app drops Debug ones
    /// outside debug builds and the harness.
    pub fn retain(&mut self, mut keep: impl FnMut(&CommandSpec) -> bool) {
        self.specs.retain(|_, spec| keep(spec));
    }

    pub fn len(&self) -> usize {
        self.specs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_have_unique_ids_and_sane_shape() {
        let r = CommandRegistry::with_builtins();
        assert!(r.len() > 20);
        for spec in r.iter() {
            assert!(spec.id.0.contains('.'), "{} must be area.verb", spec.id);
            assert_eq!(
                spec.id.0,
                spec.id.0.to_lowercase(),
                "{} must be lowercase",
                spec.id
            );
            assert!(!spec.title().is_empty());
        }
    }

    /// Every command has its title in the catalogue, and every title there
    /// is a command's: a command added without its title
    /// would show its id, and a title left behind would be translated for
    /// nothing.
    #[test]
    fn every_command_has_a_title_and_every_title_a_command() {
        let ids: std::collections::BTreeSet<&str> =
            crate::builtin::all().iter().map(|s| s.id.0).collect();
        let titled: std::collections::BTreeSet<&str> = cad_words::titled_commands().collect();
        let untitled: Vec<_> = ids.difference(&titled).collect();
        let orphans: Vec<_> = titled.difference(&ids).collect();
        assert!(
            untitled.is_empty(),
            "no title in cad-words' commands.ftl for {untitled:?}"
        );
        assert!(
            orphans.is_empty(),
            "a title in commands.ftl for no command: {orphans:?}"
        );
    }

    #[test]
    fn availability_follows_context() {
        let r = CommandRegistry::with_builtins();
        let no_doc = CommandContext::default();
        assert!(r.available(&no_doc).all(|s| s.when == crate::When::Always));
        let sketching = CommandContext {
            document_open: true,
            sketch_active: true,
            selection_count: 0,
            ..Default::default()
        };
        assert!(r.available(&sketching).any(|s| s.id.0 == "sketch.line"));
        assert!(!r.available(&sketching).any(|s| s.id.0 == "feature.extrude"));
        // A drawing tool outside a sketch starts one (New Sketch, then the tool).
        let modelling = CommandContext {
            document_open: true,
            sketch_active: false,
            selection_count: 0,
            ..Default::default()
        };
        assert!(r.available(&modelling).any(|s| s.id.0 == "sketch.line"));
        assert!(!r.available(&modelling).any(|s| s.id.0 == "sketch.exit"));
    }

    /// A drawing's sheet has no camera to turn, so the 3D
    /// view's commands (Home, ⌃1…6, Normal To) are not offered there; Zoom
    /// to Fit is, fitting the sheet.
    #[test]
    fn a_drawing_is_not_offered_the_3d_views_commands() {
        let r = CommandRegistry::with_builtins();
        let drawing = CommandContext {
            document_open: true,
            drawing_active: true,
            ..Default::default()
        };
        let part = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let extension = CommandContext {
            document_open: true,
            extension_active: true,
            ..Default::default()
        };
        for id in [
            "view.isometric",
            "view.front",
            "view.bottom",
            "view.normal_to",
            "view.toggle_perspective",
        ] {
            assert!(!r.available(&drawing).any(|s| s.id.0 == id), "{id}");
            assert!(r.available(&part).any(|s| s.id.0 == id), "{id}");
            assert!(r.available(&extension).any(|s| s.id.0 == id), "{id}");
        }
        assert!(r.available(&drawing).any(|s| s.id.0 == "view.fit"));
        assert!(
            !r.available(&drawing)
                .any(|s| s.id.0 == "sheet.reload_format")
        );
    }
}
