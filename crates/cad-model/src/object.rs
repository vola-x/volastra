//! An object: its lasting id, its names, its typed fields (the feature
//! library's, [`Data`]), a small map of attributes for what the app tags,
//! and the fields bound to the document's variables.

use crate::link::Link;
use cad_words::model::object as words;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, OnceLock};

/// An object's lasting id in its document: never reused, never renumbered
/// (but as another document's come into it, [`ids_written_as`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub u64);

/// Ids as another document has them, by what they are here.
pub type WrittenAs = Arc<std::collections::HashMap<ObjectId, ObjectId>>;

thread_local! {
    /// What ids are written as on this thread while [`ids_written_as`] runs.
    static WRITTEN_AS: std::cell::RefCell<Option<WrittenAs>> = const { std::cell::RefCell::new(None) };
}

/// Written as its number, or while [`ids_written_as`] runs as the id it says.
impl Serialize for ObjectId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let id = WRITTEN_AS.with_borrow(|m| m.as_ref().and_then(|m| m.get(self)).copied());
        s.serialize_u64(id.unwrap_or(*self).0)
    }
}

/// Runs `write` with every object id it writes, wherever in a value it is,
/// written as `map` has it (one it has not, as it is): how one document's
/// objects are read into another under ids of its own (a merge of two
/// branches, whose new objects were given the same ids), with
/// no list of the fields that hold one to be left out of date.
pub fn ids_written_as<T>(map: WrittenAs, write: impl FnOnce() -> T) -> T {
    /// Put back however `write` ends.
    struct Back(Option<WrittenAs>);
    impl Drop for Back {
        fn drop(&mut self) {
            WRITTEN_AS.set(self.0.take());
        }
    }
    let _back = Back(WRITTEN_AS.replace(Some(map)));
    write()
}

impl ObjectId {
    /// Its slot in the arena (ids start at 1).
    pub(crate) fn slot(self) -> usize {
        self.0.saturating_sub(1) as usize
    }
}

/// What a document's objects are: their typed fields (the feature
/// library's), and what each is built from.
///
/// The model derives everything else from these: the dependency graph and
/// in-lists from the links, a failed object's stand-in from
/// [`Data::passes`], a delete's relinking from [`Data::relink`], a
/// variable's binding from [`Data::set_number`]. Large parts of a value
/// that rarely change should sit behind an `Arc`, so an undo step that
/// keeps an object's before and after shares them; [`Data::weight`] counts
/// what one version adds.
pub trait Data:
    Clone + PartialEq + Debug + Send + Sync + Serialize + DeserializeOwned + 'static
{
    /// Which rules its builder builds by: raised whenever the same object
    /// would now build to something else, so a result
    /// kept from before (a file's, a configuration's) no longer matches
    /// its fingerprint and is built again, never shown as it was until a
    /// rebuild. 0 adds nothing to the hash.
    const RULES: u32 = 0;

    /// Which rules its own kind builds by, beside [`Data::RULES`]: raised when only this kind would now build to
    /// something else, so a kept result of another kind still matches and
    /// only this kind, and what is built from it, builds again. 0 adds
    /// nothing to the hash.
    fn kind_rules(&self) -> u32 {
        0
    }

    /// The objects this one is built from (local links, whole objects),
    /// in a stable order: what [`crate::Inputs`] gives the builder.
    fn links(&self) -> Vec<ObjectId>;

    /// Its other links: to elements, global, hidden, or other documents'
    /// published results. The graph is [`Data::links`] and these.
    fn other_links(&self) -> Vec<Link> {
        vec![]
    }

    /// The link whose result this object passes on when it fails and is
    /// skipped (the kernel's `health.py`): a fillet's body as
    /// it was before it. `None`: it passes nothing, and what uses it gets
    /// nothing from it.
    fn passes(&self) -> Option<ObjectId> {
        None
    }

    /// Points its links to `old` at `new` (none: it loses them), as a
    /// delete moves what used a feature onto what that feature built on.
    /// Whether anything changed.
    fn relink(&mut self, _old: ObjectId, _new: Option<ObjectId>) -> bool {
        false
    }

    /// Renames variable `from` to `to` in the texts its own fields keep
    /// beside the model's bindings (a sketch's dimensions keep theirs);
    /// whether anything changed.
    fn rename_variable(&mut self, _from: &str, _to: &str) -> bool {
        false
    }

    /// The number at `path` (`end.length`, `radius`), for a binding.
    fn number(&self, _path: &str) -> Option<f64> {
        None
    }

    /// Sets the number at `path` as the app takes the same value typed;
    /// whether it changed, or why it cannot follow a variable.
    fn set_number(&mut self, path: &str, _value: f64) -> Result<bool, cad_words::Text> {
        Err(words::path_cannot_follow_a_variable(path))
    }

    /// About how many bytes a value of it holds that a copy does not
    /// share, for the undo log's memory budget.
    fn weight(&self) -> usize {
        256
    }
}

/// What the app tags an object with beyond its typed fields: small
/// values by name.
pub type Attrs = BTreeMap<String, serde_json::Value>;

/// Why a bound object does not build at its variables' values, as its
/// card says it (`summary`: a few words; `message`: the sentence), and
/// what it comes from, so a variable renamed is renamed in its words too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundFailure {
    pub summary: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<BoundCause>,
}

/// What a bound failure comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "KeptCause", into = "KeptCause")]
pub enum BoundCause {
    /// It does not build at the values: what its build said.
    DoesNotFit { said: cad_words::Text },
    /// A text it follows has no value: the text and why.
    NoValue { text: String, why: cad_words::Text },
}

/// How a file keeps a [`BoundCause`]: each sentence in English, which every
/// build reads, and beside it by its id where it has one, which a build
/// with the catalogue reads instead, so a part opened in another language
/// says it in that language.
#[derive(Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
enum KeptCause {
    DoesNotFit {
        said: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "cad_words::wire::option"
        )]
        said_id: Option<cad_words::Text>,
    },
    NoValue {
        text: String,
        why: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "cad_words::wire::option"
        )]
        why_id: Option<cad_words::Text>,
    },
}

/// A sentence as a file keeps it: its English, and itself where it has an id.
fn kept(t: &cad_words::Text) -> (String, Option<cad_words::Text>) {
    (t.english(), t.id().is_some().then(|| t.clone()))
}

impl From<BoundCause> for KeptCause {
    fn from(c: BoundCause) -> Self {
        match c {
            BoundCause::DoesNotFit { said } => {
                let (said, said_id) = kept(&said);
                KeptCause::DoesNotFit { said, said_id }
            }
            BoundCause::NoValue { text, why } => {
                let (why, why_id) = kept(&why);
                KeptCause::NoValue { text, why, why_id }
            }
        }
    }
}

impl From<KeptCause> for BoundCause {
    fn from(c: KeptCause) -> Self {
        match c {
            KeptCause::DoesNotFit { said, said_id } => BoundCause::DoesNotFit {
                said: said_id.unwrap_or_else(|| cad_words::Text::verbatim(said)),
            },
            KeptCause::NoValue { text, why, why_id } => BoundCause::NoValue {
                text,
                why: why_id.unwrap_or_else(|| cad_words::Text::verbatim(why)),
            },
        }
    }
}

/// An object's fields bound to the document's variables: by path, the
/// expression as the user typed it (`cad_core::expr`), and why the
/// last change of a variable could not be followed, if it could not.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bindings {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub exprs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<BoundFailure>,
}

impl Bindings {
    pub fn is_empty(&self) -> bool {
        self.exprs.is_empty() && self.failure.is_none()
    }
}

/// One object: its id, its name (the engine's, lasting, unique in the
/// document: what the protocol calls it), its label (the user's), whether
/// it shows, and its typed fields.
#[derive(Serialize, Deserialize)]
#[serde(bound = "D: Data")]
pub struct Object<D: Data> {
    pub id: ObjectId,
    pub name: String,
    pub label: String,
    /// Whether it shows. The view's, not the model's: a change of it alone
    /// is no undo step, and an undo leaves it as it is unless the step
    /// changed it (FreeCAD's undo restores only what a step changed).
    pub visible: bool,
    /// Left out of the build by the user (Suppress): never
    /// built, what builds on it built on what it leaves in its place
    /// ([`crate::Builder::without`]). The model's, not the view's: a
    /// change of it is an undo step, and it is in the fingerprint.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// Left out of the configuration showing: built as a
    /// suppressed object is, but only here. The document is always the
    /// configuration showing, so this is that configuration's tick, set
    /// as it is shown ([`crate::Model::show_configuration`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_out: bool,
    pub data: D,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attrs: Attrs,
    #[serde(default, skip_serializing_if = "Bindings::is_empty")]
    pub bindings: Bindings,
    /// What its fields are worked out from in each configuration, for an object bound to variables in a document
    /// with more than one: its fields as they were when it was last changed
    /// by anything but a configuration being shown. Each configuration's
    /// fields are these with its values set, so they come to the same
    /// whichever configuration was showing before (a sketch solved from
    /// where another configuration left it comes to the same geometry only
    /// nearly, and a configuration that is nearly the same is out of date).
    /// Not in the content's hash: what builds is `data`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Arc<D>>,
    /// Its content's hash, worked out once per version (a version never
    /// changes: the document holds it behind an `Arc`).
    #[serde(skip)]
    hash: OnceLock<u128>,
}

impl<D: Data> Object<D> {
    pub fn new(id: ObjectId, name: &str, label: &str, data: D) -> Self {
        Object {
            id,
            name: name.to_owned(),
            label: label.to_owned(),
            visible: true,
            suppressed: false,
            left_out: false,
            data,
            attrs: Attrs::new(),
            bindings: Bindings::default(),
            base: None,
            hash: OnceLock::new(),
        }
    }

    /// What a rebuild depends on of it: its typed fields, a binding's
    /// failure and whether it is suppressed, hashed (xxh3, 128 bits), once
    /// for this version. Not suppressed, its hash is what it was before
    /// suppression was built, so a file's cached results still hold. A file
    /// it links counts by its name alone ([`placeless`]).
    pub fn content_hash(&self) -> u128 {
        *self.hash.get_or_init(|| {
            let mut bytes = serde_json::to_vec(&self.data).unwrap_or_default();
            if let Some(without) = placeless(&bytes) {
                bytes = without;
            }
            if let Some(f) = &self.bindings.failure {
                bytes.extend_from_slice(f.summary.as_bytes());
                bytes.push(0);
                bytes.extend_from_slice(f.message.as_bytes());
            }
            // left out of a configuration builds as suppressed does, so
            // the two share a result
            if self.suppressed || self.left_out {
                bytes.extend_from_slice(b"\0suppressed");
            }
            // the rules it is built by, once there are any (`Data::RULES`)
            if D::RULES != 0 {
                bytes.extend_from_slice(b"\0rules");
                bytes.extend_from_slice(&D::RULES.to_le_bytes());
            }
            // and its own kind's, once raised (`Data::kind_rules`): none
            // leaves the hash as it was before kinds had rules of their own
            let kind = self.data.kind_rules();
            if kind != 0 {
                bytes.extend_from_slice(b"\0kind rules");
                bytes.extend_from_slice(&kind.to_le_bytes());
            }
            xxhash_rust::xxh3::xxh3_128(&bytes)
        })
    }

    /// Every link it holds: its local ones, then the others.
    pub fn all_links(&self) -> Vec<Link> {
        let mut out: Vec<Link> = self.data.links().into_iter().map(Link::local).collect();
        out.extend(self.data.other_links());
        out
    }

    /// The objects of the document it depends on (local and global links),
    /// each once, in order.
    pub fn depends_on(&self) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = vec![];
        for l in self.all_links() {
            if let Some(id) = l.object()
                && l.depends()
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }

    /// About how many bytes this version holds.
    pub fn weight(&self) -> usize {
        96 + self.name.len()
            + self.label.len()
            + self.data.weight()
            + self
                .attrs
                .iter()
                .map(|(k, v)| k.len() + 16 + v.to_string().len())
                .sum::<usize>()
            + self
                .bindings
                .exprs
                .iter()
                .map(|(k, v)| k.len() + v.len() + 32)
                .sum::<usize>()
    }
}

impl<D: Data> Clone for Object<D> {
    /// A copy to change: its hash is worked out again when asked.
    fn clone(&self) -> Self {
        Object {
            id: self.id,
            name: self.name.clone(),
            label: self.label.clone(),
            visible: self.visible,
            suppressed: self.suppressed,
            left_out: self.left_out,
            data: self.data.clone(),
            attrs: self.attrs.clone(),
            bindings: self.bindings.clone(),
            base: self.base.clone(),
            hash: OnceLock::new(),
        }
    }
}

impl<D: Data> PartialEq for Object<D> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.label == other.label
            && self.visible == other.visible
            && self.suppressed == other.suppressed
            && self.left_out == other.left_out
            && self.data == other.data
            && self.attrs == other.attrs
            && self.bindings == other.bindings
            && self.base == other.base
    }
}

impl<D: Data> Debug for Object<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Object")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("label", &self.label)
            .field("visible", &self.visible)
            .field("suppressed", &self.suppressed)
            .field("left_out", &self.left_out)
            .field("data", &self.data)
            .field("attrs", &self.attrs)
            .field("bindings", &self.bindings)
            .finish()
    }
}

/// The members that hold the path of a file an object links (an Import's
/// source, another document an external link reads), as a file keeps them
/// relative to itself (`cad_files::paths`).
const PLACES: [&str; 2] = ["path", "file"];

/// `bytes`, an object's fields as JSON, with each absolute path a member of
/// [`PLACES`] holds cut to the file's name; None where it holds none, so
/// what links no file hashes to the byte as it did before. Where a linked file sits is no input to a build: an
/// Import builds from the copy its part keeps, by its hash, and an
/// external link from the other document's result. Its name is (an
/// Import's bodies the file leaves unnamed are named after it). So a part
/// opened from a folder moved or copied whole, where its links are found
/// again under the new folder, is as up to date as where it was saved.
fn placeless(bytes: &[u8]) -> Option<Vec<u8>> {
    let holds = |key: &str| {
        let needle = format!("\"{key}\":\"");
        bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
    };
    if !PLACES.iter().any(|k| holds(k)) {
        return None;
    }
    fn cut(v: &mut serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                let mut changed = false;
                for (key, v) in m.iter_mut() {
                    if let serde_json::Value::String(s) = v
                        && PLACES.contains(&key.as_str())
                    {
                        let path = std::path::Path::new(s.as_str());
                        if path.is_absolute()
                            && let Some(name) = path.file_name()
                        {
                            *s = name.to_string_lossy().into_owned();
                            changed = true;
                        }
                    } else {
                        changed |= cut(v);
                    }
                }
                changed
            }
            serde_json::Value::Array(items) => {
                items.iter_mut().fold(false, |changed, v| cut(v) | changed)
            }
            _ => false,
        }
    }
    let mut value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    cut(&mut value).then(|| {
        // In the names' order whichever way this was built: where any crate
        // built with it asks serde_json for `preserve_order`, as the app's
        // window does, a map keeps the order it was read in, and an engine
        // built with the app took no result one built alone had kept.
        value.sort_all_objects();
        serde_json::to_vec(&value).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::placeless;

    /// What links a file is hashed the same by every build of this: with
    /// serde_json's `preserve_order` too, which the app's window turns on for
    /// all that is built with it.
    #[cfg(unix)]
    #[test]
    fn a_linked_file_is_hashed_in_the_names_order() {
        let read = br#"{"path":"/boat/Hull.vola","kind":"import","file":{"name":"Hull.vola","hash":"ab"}}"#;
        assert_eq!(
            String::from_utf8(placeless(read).unwrap()).unwrap(),
            r#"{"file":{"hash":"ab","name":"Hull.vola"},"kind":"import","path":"Hull.vola"}"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_counts_by_its_name_wherever_its_folder_is() {
        let at = |dir: &str| {
            serde_json::to_vec(&serde_json::json!({"kind": "import",
                "path": format!("{dir}/Hull.vola"),
                "file": {"hash": "ab", "name": "Hull.vola"},
                "links": [{"external": {"doc": "u1", "file": format!("{dir}/Rudder.vola")}}]}))
            .unwrap()
        };
        let here = placeless(&at("/home/someone/boat")).unwrap();
        assert_eq!(here, placeless(&at("/copies/boat")).unwrap());
        assert!(!String::from_utf8_lossy(&here).contains("/home"));
        // another name is another input
        let renamed = serde_json::to_vec(&serde_json::json!({"kind": "import",
            "path": "/copies/boat/Keel.vola", "file": {"hash": "ab", "name": "Hull.vola"}}))
        .unwrap();
        assert_ne!(placeless(&renamed), placeless(&at("/copies/boat")));
        // what links no file is hashed as it was, to the byte
        for plain in [
            serde_json::json!({"kind": "sweep", "path": [{"object": "Sketch1"}]}),
            serde_json::json!({"kind": "extrude", "depth": 5.0, "file": "Notes.txt"}),
        ] {
            assert_eq!(placeless(&serde_json::to_vec(&plain).unwrap()), None);
        }
    }
}
