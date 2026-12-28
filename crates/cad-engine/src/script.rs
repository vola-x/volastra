//! Algorithmic parts: a script run against a part's
//! model. Each call the script makes is a feature, read from a tool call as
//! any feature is (`calls`), a sketch written as its shapes; a query is
//! answered from what is built so far and becomes the next call's picks, as
//! clicks would. Nothing makes geometry any other way.
//!
//! **The functions**: one for each tool, made from its
//! contract (`cad_algo::functions`) and read here as the tool's panel
//! reads what is clicked and typed ([`Runner::tool`]); a sketch's shapes as
//! the sketch command takes them (`cad_script::sketch`); a query in the
//! words the command line's take (`cad_script::elements`), each element
//! answered with its lasting id, so one held past a call that changed it is
//! refused rather than taken for another at its number; a body's name and
//! looks ([`LOOKS`]); [`reference`] says them all.
//!
//! **Keys.** Every call has a key: its scope, then the name its author gives
//! it (`name:`), else its kind and its count among the unnamed calls of that
//! kind in that scope. Each turn of a loop (`times`, `upto`, `each`,
//! `each_with_index`, `map`, a range's `each`) is a scope, `turn N` inside the
//! scope the loop is in; a `while` or `loop` is none. So `4.times { hole }`
//! makes `turn 1/extrude#1` to `turn 4/extrude#1`, and six turns add
//! `turn 5/…` and `turn 6/…`. Lines are never in a key: a line added above
//! moves nothing. An unnamed call put in before another of its kind in the
//! same scope renumbers that one (`extrude#2` becomes `extrude#3`); a name
//! keeps it. A sketch's shapes are keyed the same way inside the sketch.
//!
//! **The naming number.** A call's object id is worked out from its key
//! alone ([`id_of_key`]): 2^30 plus its hash's remainder by 2^30 - 1, so under
//! 2^31, as a made body's id holds its feature's number in 31 bits
//! (`cad_features::made_body`). Element ids are hashed from it
//! (`cad_topo::name`), so they are the same on every run and in every
//! process. Two keys that come to one number in one run are refused, naming
//! both lines; nothing is renumbered, so no key's number depends on another
//! key being there, and nothing kept from an earlier run decides one.
//!
//! A run is one step of the model: the calls put against the objects by key
//! (the same data rebuilds nothing, changed data rebuilds, a key gone takes
//! its object away), or, where the script fails, nothing.

use crate::Engine;
use crate::doc::{AXES, Doc, ORIGIN, PART, PLANES};
use crate::part::Upto;
use cad_algo::{Answer, Limits, Runtime, ScriptError};
use cad_core::algo::{self as palgo, ArgKind, Declaration, Declared, Limit, Refused};
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_features::{Feature, Sketch, maker_of};
use cad_gcs::Solver;
use cad_model::{Object, ObjectId};
use cad_occt::Cancel;
use cad_protocol::methods::feature::{OptValue, PickRef, ToolCall};
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{GeoId, GeoRef, SketchOp, pending_geo};
use cad_script::elements::{Candidate, Find, Found, Kind as ElementKindWord};
use cad_script::sketch::{Drawing, pending_control, poles_of};
use cad_tools::{OptKind, Tool};
use cad_topo::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// Where a script's ids begin: below, the ids the document gives one by one.
pub const KEYED_FROM: u64 = 1 << 30;
const KEYED_SPAN: u64 = (1 << 30) - 1;
/// The attribute an object keeps its call's key in.
const KEY_ATTR: &str = "script.key";

/// The object id of the call keyed `key`: from the key alone.
pub fn id_of_key(key: &str) -> ObjectId {
    let h = xxhash_rust::xxh3::xxh3_64(format!("script call\0{key}").as_bytes());
    ObjectId(KEYED_FROM + h % KEYED_SPAN)
}

/// A sketch shape's lasting tag, from its key inside the sketch (under 2^48:
/// `cad_topo::name_sketch` doubles a tag).
fn tag_of_shape(key: &str) -> u64 {
    1 + (xxhash_rust::xxh3::xxh3_64(format!("script shape\0{key}").as_bytes()) & ((1 << 48) - 1))
}

/// The engine's functions for scripts, in Ruby: keys and scopes, arguments,
/// what a call answers (a feature, a body, an element), sketches, queries,
/// bodies' names and materials, units and maths. The tools' functions are
/// made from their contracts (`cad_algo::functions`), a sketch's shapes
/// from the shapes it takes (`cad_script::sketch::SHAPES`): together
/// [`functions`]. Loaded under their own name, so an error's line is always
/// the script's.
pub const FUNCTIONS: &str = r##"
module Script
  @scopes = []
  @counts = {}
  def self.key(kind, name, counts = @counts, from = 0)
    path = @scopes[from, @scopes.length - from].join("/")
    own = if name
      name.to_s
    else
      k = path + "\0" + kind
      n = (counts[k] || 0) + 1
      counts[k] = n
      "#{kind}##{n}"
    end
    path.empty? ? own : path + "/" + own
  end
  def self.depth
    @scopes.length
  end
  def self.turn(n)
    @scopes.push("turn #{n}")
    begin
      yield
    ensure
      @scopes.pop
    end
  end
  # a value given to a call, as the engine reads it: what the script holds
  # (a feature, a body, an element, a region) by its handle, the rest as it is
  def self.data(v)
    if v.is_a?(Array)
      out = []
      i = 0
      while i < v.length
        out << data(v[i])
        i += 1
      end
      out
    elsif v.is_a?(Hash)
      out = {}
      ks = v.keys
      i = 0
      while i < ks.length
        out[ks[i].to_s] = data(v[ks[i]])
        i += 1
      end
      out
    elsif v.respond_to?(:to_data)
      v.to_data
    else
      v
    end
  end
  # a sketch's points are in its plane: a Vec3's x and y
  def self.flat(v)
    if v.is_a?(Vec3)
      [v.x, v.y]
    elsif v.is_a?(Array)
      out = []
      i = 0
      while i < v.length
        out << flat(v[i])
        i += 1
      end
      out
    elsif v.is_a?(Hash)
      out = {}
      ks = v.keys
      i = 0
      while i < ks.length
        out[ks[i].to_s] = flat(v[ks[i]])
        i += 1
      end
      out
    else
      v
    end
  end
  def self.list(a)
    out = []
    i = 0
    while i < a.length
      out << yield(a[i])
      i += 1
    end
    out
  end
  def self.tool(fn, kind, name, a, k)
    key = Script.key(kind, name)
    Feature.of(__cad_call({"op" => "tool", "fn" => fn, "key" => key, "name" => name && name.to_s,
      "args" => data(a), "kw" => data(k)}))
  end
  def self.find(words, bodies)
    found = __cad_call({"op" => "find", "words" => data(words), "bodies" => bodies})
    list(found) { |e| Element.new(e) }
  end
end

class Integer
  def times
    i = 0
    while i < self
      Script.turn(i + 1) { yield i }
      i += 1
    end
    self
  end
  def upto(last)
    i = self
    n = 1
    while i <= last
      Script.turn(n) { yield i }
      i += 1
      n += 1
    end
    self
  end
end

class Array
  def each
    i = 0
    while i < length
      Script.turn(i + 1) { yield self[i] }
      i += 1
    end
    self
  end
  def each_with_index
    i = 0
    while i < length
      Script.turn(i + 1) { yield self[i], i }
      i += 1
    end
    self
  end
  def map
    out = []
    i = 0
    while i < length
      Script.turn(i + 1) { out << yield(self[i]) }
      i += 1
    end
    out
  end
end

class Range
  def each
    i = self.begin
    n = 1
    while exclude_end? ? i < self.end : i <= self.end
      Script.turn(n) { yield i }
      i = i.succ
      n += 1
    end
    self
  end
end

# the units the last few values were made in, so an argument's default
# says its kind: arg :diameter, 32.mm is a length
module Script
  @units = []
  def self.unit(v, kind)
    @units.shift if @units.length >= 16
    @units << [v, kind]
    v
  end
  def self.units_taken
    u = @units
    @units = []
    u
  end
end
class Numeric
  def mm; Script.unit(to_f, "length"); end
  def cm; Script.unit(to_f * 10.0, "length"); end
  def m; Script.unit(to_f * 1000.0, "length"); end
  def inch; Script.unit(to_f * 25.4, "length"); end
  define_method(:in) { Script.unit(to_f * 25.4, "length") }
  def deg; Script.unit(to_f, "angle"); end
  def rad; Script.unit(to_f * (180.0 / Math::PI), "angle"); end
end

def pi
  Math::PI
end
def sin(a)
  Math.sin(a * Math::PI / 180.0)
end
def cos(a)
  Math.cos(a * Math::PI / 180.0)
end
def tan(a)
  Math.tan(a * Math::PI / 180.0)
end
def asin(x)
  Math.asin(x) * 180.0 / Math::PI
end
def acos(x)
  Math.acos(x) * 180.0 / Math::PI
end
def atan(x)
  Math.atan(x) * 180.0 / Math::PI
end
def atan2(y, x)
  Math.atan2(y, x) * 180.0 / Math::PI
end
def sqrt(x)
  Math.sqrt(x)
end
def vec(x, y, z = 0)
  Vec3.new(x.to_f, y.to_f, z.to_f)
end

def arg(name, default, range: nil, one_of: nil, label: nil, kind: nil)
  units = Script.units_taken
  low = high = nil
  if range
    raise ArgumentError, "An argument's range is two numbers: low..high" unless range.is_a?(Range)
    if range.exclude_end?
      raise ArgumentError, "An argument's range takes both its ends: write it with two dots, low..high"
    end
    low = range.begin
    high = range.end
  end
  list = one_of && one_of.to_a
  # its kind from the unit its default, range or list was written in
  made = [default, low, high]
  made.concat(list) if list
  unit = nil
  i = 0
  while i < units.length
    unit = units[i][1] if made.include?(units[i][0])
    i += 1
  end
  v = __cad_call({"op" => "arg", "name" => name.to_s, "default" => default,
    "kind" => kind ? kind.to_s : unit, "symbol" => default.is_a?(Symbol),
    "float" => default.is_a?(Float),
    "low" => low, "high" => high, "one_of" => list, "label" => label && label.to_s,
    "taken" => respond_to?(name.to_sym, true)})
  v = v.to_sym if default.is_a?(Symbol)
  Object.define_method(name) { v }
  v
end

def base_number(text)
  __cad_call({"op" => "base_number", "text" => text.to_s})
  nil
end

def base_description(text)
  __cad_call({"op" => "base_description", "text" => text.to_s})
  nil
end

def part_number(text)
  __cad_call({"op" => "part_number", "text" => text.to_s})
  nil
end

def description(text)
  __cad_call({"op" => "description", "text" => text.to_s})
  nil
end

# what can be searched for its faces, edges and vertices
module Findable
  def find(**w)
    Script.find(w, Script.list(bodies) { |b| b.name })
  end
  def faces(**w)
    w[:kind] = "face"
    find(**w)
  end
  def edges(**w)
    w[:kind] = "edge"
    find(**w)
  end
  def vertices(**w)
    w[:kind] = "vertex"
    find(**w)
  end
end

class Body
  include Findable
  attr_reader :name
  def initialize(name)
    @name = name
  end
  def bodies
    [self]
  end
  def to_data
    {"body" => @name}
  end
  def inspect
    "#<body #{@name}>"
  end
  alias to_s inspect
end

class Feature
  include Findable
  attr_reader :name, :bodies
  def self.of(a)
    a["sketch"] ? SketchFeature.new(a) : Feature.new(a)
  end
  def initialize(a)
    @name = a["object"]
    @bodies = Script.list(a["bodies"] || []) { |b| Body.new(b) }
  end
  def body
    @bodies.first
  end
  def to_data
    {"feature" => @name}
  end
  def inspect
    "#<#{@name}>"
  end
  alias to_s inspect
end

class SketchFeature < Feature
  # the closed region of it a point is in
  def region(p)
    Region.new(@name, Script.flat(p))
  end
end

class Region
  def initialize(sketch, at)
    @sketch = sketch
    @at = at
  end
  def to_data
    {"feature" => @sketch, "inside" => @at}
  end
  def inspect
    "#<region of #{@sketch} at #{@at}>"
  end
end

class Element
  attr_reader :kind, :form, :position, :direction, :radius, :length, :area, :made_by, :body
  def initialize(a, more = {})
    @a = a
    @more = more
    @kind = a["kind"]
    @form = a["form"]
    @position = a["position"] && Vec3.new(*a["position"])
    @direction = a["direction"] && Vec3.new(*a["direction"])
    @radius = a["radius"]
    @length = a["length"]
    @area = a["area"]
    @made_by = a["made_by"]
    @body = a["body"] && Body.new(a["body"])
  end
  # this face at a point on it (where a hole goes)
  def at(p)
    Element.new(@a, @more.merge("at" => Script.data(p)))
  end
  # this edge, how a surface meets the face beside it (contact, tangent, curvature)
  def meets(choice)
    Element.new(@a, @more.merge("choice" => choice.to_s))
  end
  def to_data
    {"element" => @a["id"], "kind" => @kind}.merge(@more)
  end
  def inspect
    "#<#{@kind} #{@a["name"]}>"
  end
  alias to_s inspect
end

def find(**w)
  Script.find(w, nil)
end

class Shapes
  attr_reader :shapes
  def initialize
    @shapes = []
    @counts = {}
    @from = Script.depth
  end
  def add(kind, name, construction, a, k)
    entry = {}
    if a.empty?
      entry[kind] = Script.flat(k)
    else
      entry[kind] = Script.flat(a.length == 1 ? a[0] : a)
      ks = k.keys
      i = 0
      while i < ks.length
        entry[ks[i].to_s] = Script.flat(k[ks[i]])
        i += 1
      end
    end
    entry["name"] = Script.key(kind, name, @counts, @from)
    entry["construction"] = true if construction
    @shapes << entry
    self
  end
end

def sketch(on = :xy, name: nil)
  key = Script.key("sketch", name)
  s = Shapes.new
  yield s
  Feature.of(__cad_call({"op" => "sketch", "key" => key, "name" => name && name.to_s,
    "on" => Script.data(on), "shapes" => s.shapes}))
end

def body(b, name: nil, material: nil, finish: nil)
  __cad_call({"op" => "body", "body" => Script.data(b), "label" => name && name.to_s,
    "material" => material && material.to_s, "finish" => finish && finish.to_s})
  b
end
"##;

/// Every function a script has: [`FUNCTIONS`], a method of a sketch's for
/// each shape it takes, and one for each tool.
pub fn functions() -> &'static str {
    static ALL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ALL.get_or_init(made_functions)
}

fn made_functions() -> String {
    let mut out = String::from(FUNCTIONS);
    out.push_str("class Shapes\n");
    for shape in cad_script::sketch::SHAPES {
        out.push_str(&format!(
            "  def {shape}(*a, name: nil, construction: false, **k)\n    add({shape:?}, name, construction, a, k)\n  end\n"
        ));
    }
    out.push_str("end\n");
    out.push_str(&cad_algo::functions::ruby());
    out
}

/// Every function a script has, as a person reads it: the command line's
/// help's text (`cad_script::algo`), one for both.
pub fn reference() -> String {
    cad_script::algo::reference()
}

/// The functions [`reference`] tells of, each with how it is called and
/// what it does in a line.
const CORE: &[(&str, &str, &str)] = &[
    (
        "arg",
        "arg(name, default, range:, one_of:, label:, kind:)",
        "Declares an argument the part is made with",
    ),
    (
        "base_number",
        "base_number(text)",
        "The part number of the part itself, the same whatever its arguments",
    ),
    (
        "base_description",
        "base_description(text)",
        "The description of the part itself, the same whatever its arguments",
    ),
    (
        "part_number",
        "part_number(text)",
        "The part's part number, worked out from the arguments",
    ),
    ("description", "description(text)", "The part's description"),
    (
        "sketch",
        "sketch(on = :xy, name: nil) { |s| ... }",
        "A sketch on a plane or a flat face",
    ),
    (
        "find",
        "find(**words)",
        "The faces, edges and vertices of the part as it stands",
    ),
    (
        "body",
        "body(b, name:, material:, finish:)",
        "Names a body and gives it a material or a finish",
    ),
    ("vec", "vec(x, y, z = 0)", "A point or a vector"),
    ("sin", "sin(degrees)", "The sine of an angle in degrees"),
    ("cos", "cos(degrees)", "The cosine of an angle in degrees"),
    ("tan", "tan(degrees)", "The tangent of an angle in degrees"),
    ("asin", "asin(x)", "The angle in degrees whose sine is x"),
    ("acos", "acos(x)", "The angle in degrees whose cosine is x"),
    ("atan", "atan(x)", "The angle in degrees whose tangent is x"),
    (
        "atan2",
        "atan2(y, x)",
        "The angle in degrees of the point (x, y)",
    ),
    ("sqrt", "sqrt(x)", "The square root of x"),
    ("pi", "pi", "π"),
];

/// Every function a script has, for the Script panel's list and its help
/// (`algo.functions`): [`CORE`], a sketch's shapes, then each tool's, made
/// from its contract as [`reference`] is.
pub fn function_list() -> Vec<cad_protocol::methods::algo::Function> {
    use cad_protocol::methods::algo::Function;
    let mut out: Vec<Function> = CORE
        .iter()
        .map(|(name, call, title)| Function {
            name: (*name).into(),
            call: (*call).into(),
            title: (*title).into(),
            help: String::new(),
        })
        .collect();
    for shape in cad_script::sketch::SHAPES {
        out.push(Function {
            name: (*shape).into(),
            call: format!("s.{shape}(...)"),
            title: format!("A sketch's {shape}"),
            help: String::new(),
        });
    }
    // each tool's block of the reference: its line, then its arguments
    let reference = cad_algo::functions::reference();
    let mut blocks: Vec<(String, String)> = vec![];
    for line in reference.lines() {
        if line.starts_with(' ') {
            if let Some((_, help)) = blocks.last_mut() {
                help.push_str(line.trim_start());
                help.push('\n');
            }
        } else if !line.is_empty() {
            blocks.push((line.to_owned(), String::new()));
        }
    }
    for (head, help) in blocks {
        let (call, title) = head.split_once(" — ").unwrap_or((head.as_str(), ""));
        let name = call.split('(').next().unwrap_or(call);
        out.push(Function {
            name: name.into(),
            call: call.into(),
            title: title.into(),
            help: help.trim_end().into(),
        });
    }
    out
}

/// How a run went.
#[derive(Debug)]
pub struct Report {
    pub outcome: Result<(), ScriptError>,
    pub printed: String,
    /// Each object the run made: its key and the script's line that made it.
    pub made: BTreeMap<ObjectId, (String, u32)>,
    /// What was built anew in the run, by id.
    pub built: BTreeSet<ObjectId>,
    /// The time the script itself ran, and the time its builds took.
    pub script: Duration,
    pub building: Duration,
    /// The stop came inside a build.
    pub stopped_in_build: bool,
    /// What its head declared: the arguments in order, the set, its part
    /// number and description, and why it was refused before building.
    pub declaration: Declaration,
    /// Where a run that failed or stopped kept what built
    /// ([`Partial::Keep`]): the line of the last call that built, none where
    /// nothing did.
    pub built_to: Option<u32>,
}

/// What a run that fails or stops leaves of the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partial {
    /// The part as the last run that built left it (a set built apart, a
    /// script run from the Terminal: nothing changes where it fails).
    RollBack,
    /// What the run built up to the failing call, the calls after it kept
    /// past the bar to be found again by the next run (the tab's own
    /// runs).
    Keep,
}

/// Why a call is not answered.
enum Halt {
    Said(String),
    Stop,
}

fn said(s: impl Into<String>) -> Halt {
    Halt::Said(s.into())
}

/// What a script's `body` said of one body: its name and looks, by the
/// body's id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Look {
    body: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finish: Option<String>,
}

/// The attribute that keeps what the last run that built said of the
/// bodies, so what a later run no longer says goes.
const LOOKS: &str = "algo.looks";

/// The part's standard planes, axes and origin by the words a script uses.
fn standard(word: &str) -> Option<&'static str> {
    Some(match word {
        "xy" => PLANES[0],
        "xz" => PLANES[1],
        "yz" => PLANES[2],
        "x" => AXES[0],
        "y" => AXES[1],
        "z" => AXES[2],
        "origin" => ORIGIN,
        w if PLANES.contains(&w) || AXES.contains(&w) || w == ORIGIN || w == PART => {
            return [PLANES.as_slice(), AXES.as_slice(), &[ORIGIN, PART]]
                .concat()
                .into_iter()
                .find(|n| *n == w);
        }
        _ => return None,
    })
}

/// What a script's head says as it runs: its arguments,
/// its base number, its part number and its description. They come before
/// the part's first sketch, feature, query or body, so they are read without building
/// anything ([`declaration`]); one after it is refused.
#[derive(Default)]
struct Head {
    declared: Vec<Declared>,
    /// Each argument's value, made regular: what the script is given.
    set: BTreeMap<String, Value>,
    /// The base number and the line that gave it.
    base_number: Option<(String, u32)>,
    /// The part's own description and the line that gave it.
    base_description: Option<(String, u32)>,
    /// The part number and the line that gave it.
    part_number: Option<(String, u32)>,
    description: Option<String>,
    /// A call that makes or reads the model has come.
    modelled: bool,
}

impl Head {
    /// Answers a head's call; none where `op` is not one.
    fn handle(
        &mut self,
        op: &str,
        c: &Value,
        line: u32,
        values: &BTreeMap<String, Value>,
    ) -> Option<Result<Value, Halt>> {
        Some(match op {
            "arg" => self.arg(c, values),
            "base_number" | "base_description" | "part_number" | "description" => {
                self.text(op, c, line)
            }
            _ => return None,
        })
    }

    /// An argument declared: its kind, label and what it takes; its value
    /// the one showing, else its default, made regular.
    fn arg(&mut self, c: &Value, values: &BTreeMap<String, Value>) -> Result<Value, Halt> {
        let name = c["name"].as_str().unwrap_or_default().to_owned();
        if name.is_empty() {
            return Err(said("An argument needs a name"));
        }
        if self.modelled {
            return Err(said(format!(
                "Declare {name} before the part's first sketch or feature"
            )));
        }
        if c["taken"] == json!(true) {
            return Err(said(format!(
                "{name} is the name of a function: call the argument something else"
            )));
        }
        if self.declared.iter().any(|d| d.name == name) {
            return Err(said(format!("The argument {name} is declared twice")));
        }
        let default = &c["default"];
        let kind = match (c["kind"].as_str(), default) {
            (_, Value::Null) => {
                return Err(said(format!(
                    "{name} needs a default: arg :{name}, followed by its value"
                )));
            }
            (_, Value::Bool(_)) => ArgKind::YesNo,
            (_, Value::String(_)) => ArgKind::Text,
            (Some("length"), Value::Number(_)) => ArgKind::Length,
            (Some("angle"), Value::Number(_)) => ArgKind::Angle,
            (Some("number"), Value::Number(_)) => ArgKind::Number,
            (Some("whole"), Value::Number(_)) => ArgKind::Whole,
            (Some(k), Value::Number(_)) => {
                return Err(said(format!(
                    "{name}'s kind is length, angle, number or whole, not {k}"
                )));
            }
            // the host writes 2.0 as 2: a Float says so
            (None, Value::Number(n)) if (n.is_i64() || n.is_u64()) && c["float"] != json!(true) => {
                ArgKind::Whole
            }
            (None, Value::Number(_)) => ArgKind::Number,
            _ => {
                return Err(said(format!(
                    "{name} takes a number, text, true or false: no argument takes geometry, a file or another document"
                )));
            }
        };
        let label = c["label"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| Declared::label_of(&name));
        let mut d = Declared {
            name: name.clone(),
            label,
            kind,
            default: Value::Null,
            limit: Limit::Free,
            symbol: c["symbol"] == json!(true),
        };
        let ranged = !c["low"].is_null() || !c["high"].is_null();
        if let Some(list) = c["one_of"].as_array() {
            if ranged {
                return Err(said(format!(
                    "{} takes a range or a list, not both",
                    d.label
                )));
            }
            if list.is_empty() {
                return Err(said(format!("{}'s list is empty", d.label)));
            }
            let values = list
                .iter()
                .map(|v| d.regular(v))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| said(e.english()))?;
            d.limit = Limit::OneOf { values };
        } else if ranged {
            if !kind.numeric() {
                return Err(said(format!(
                    "{} is {}: only a number takes a range",
                    d.label,
                    kind.word().english()
                )));
            }
            let (Some(low), Some(high)) = (c["low"].as_f64(), c["high"].as_f64()) else {
                return Err(said(format!(
                    "{}'s range is two numbers: low..high",
                    d.label
                )));
            };
            if low > high {
                return Err(said(format!(
                    "{}'s range runs down: write its lower end first",
                    d.label
                )));
            }
            d.limit = Limit::Range { low, high };
        }
        d.default = d.regular(default).map_err(|e| said(e.english()))?;
        let value = match values.get(&name) {
            Some(v) => d.regular(v).map_err(|e| said(e.english()))?,
            None => d.default.clone(),
        };
        self.set.insert(name, value.clone());
        self.declared.push(d);
        Ok(value)
    }

    /// The part's own number or description, or a set's, given once.
    fn text(&mut self, op: &str, c: &Value, line: u32) -> Result<Value, Halt> {
        let what = match op {
            "base_number" => "base number",
            "base_description" => "base description",
            "part_number" => "part number",
            _ => "description",
        };
        if self.modelled {
            return Err(said(if op.starts_with("base_") {
                format!("Give the {what} before the part's first sketch or feature")
            } else {
                format!(
                    "Give the {what} before the part's first sketch or feature: it is worked out from the arguments alone"
                )
            }));
        }
        let text = c["text"].as_str().unwrap_or_default().trim().to_owned();
        let slot = match op {
            "base_number" => &mut self.base_number,
            "base_description" => &mut self.base_description,
            "part_number" => &mut self.part_number,
            _ => {
                if self.description.is_some() {
                    return Err(said(format!("The {what} is given twice")));
                }
                self.description = Some(text).filter(|t| !t.is_empty());
                return Ok(Value::Null);
            }
        };
        if slot.is_some() {
            return Err(said(format!("The {what} is given twice")));
        }
        if text.is_empty() {
            return Err(said(format!("The {what} is empty")));
        }
        *slot = Some((text, line));
        Ok(Value::Null)
    }

    fn declaration(&self) -> Declaration {
        Declaration {
            declared: self.declared.clone(),
            values: self.set.clone(),
            key: palgo::key(&self.set),
            // no arguments: one part, whose number and description are its own
            base_number: self
                .base_number
                .as_ref()
                .or_else(|| {
                    self.part_number
                        .as_ref()
                        .filter(|_| self.declared.is_empty())
                })
                .map(|(t, _)| t.clone()),
            base_description: self
                .base_description
                .as_ref()
                .map(|(t, _)| t)
                .or(self
                    .description
                    .as_ref()
                    .filter(|_| self.declared.is_empty()))
                .cloned(),
            part_number: self.part_number.as_ref().map(|(t, _)| t.clone()),
            description: self.description.clone(),
            refused: None,
        }
    }
}

fn raised(message: impl Into<String>) -> ScriptError {
    ScriptError::Raised {
        line: None,
        class: "RuntimeError".into(),
        message: message.into(),
        backtrace: vec![],
        meant: None,
    }
}

/// The head of `source` run with `values`, in a runtime of its own, up to
/// the first call that makes or reads the model; and whether one came.
fn head_of(
    source: &str,
    values: &BTreeMap<String, Value>,
    cancel: &Cancel,
) -> Result<(Head, bool), ScriptError> {
    let asks = cancel.clone();
    let mut rt = Runtime::polling(Limits::default(), Box::new(move || asks.is_cancelled()))
        .map_err(|_| raised("The script runtime could not start"))?;
    if let Err(err) = rt.load("functions", functions()).outcome {
        return Err(raised(format!(
            "The engine's functions for scripts fail: {err}"
        )));
    }
    let mut head = Head::default();
    let mut reached = false;
    let run = rt.run_calling(source, &mut |req| {
        let Ok(v) = serde_json::from_str::<Value>(req) else {
            return Answer::Refused("The engine could not read this call".into());
        };
        let line = v["line"].as_u64().unwrap_or(0) as u32;
        let c = &v["call"];
        match head.handle(c["op"].as_str().unwrap_or_default(), c, line, values) {
            Some(Ok(v)) => Answer::Value(v.to_string()),
            Some(Err(Halt::Said(s))) => Answer::Refused(s),
            Some(Err(Halt::Stop)) => Answer::Stop,
            // the model: the head ends here
            None => {
                reached = true;
                Answer::Stop
            }
        }
    });
    match run.outcome {
        Ok(_) => Ok((head, reached)),
        Err(ScriptError::Stopped { .. }) if reached && !cancel.is_cancelled() => Ok((head, true)),
        Err(err) => Err(err),
    }
}

/// What `source` declares with `values` (any argument not given its default),
/// read without building anything: its arguments, the set, its base number, part
/// number and description; refused where it gives no part number, or one that
/// does not tell every argument apart, or a base number that is not the part's
/// whatever its arguments. A script that declares and makes nothing needs none;
/// one with no base number is not refused here, only in Imbrex.
///
/// The same script and values declare the same, so what it came to is kept
/// (`KNOWN`): an assembly's parts, its BOM and its looks at their files ask
/// again and again, a runtime started for each argument every time.
pub fn declaration(
    source: &str,
    values: &BTreeMap<String, Value>,
    cancel: &Cancel,
) -> Result<Declaration, ScriptError> {
    let given = serde_json::to_string(values).unwrap_or_default();
    let key = xxhash_rust::xxh3::xxh3_128(format!("{source}\0{given}").as_bytes());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, d)) = known().iter().find(|(k, _)| *k == key) {
        return Ok(d.clone());
    }
    let made = declared_by(source, values, cancel)?;
    // (one stopped halfway found fewer arguments apart than there are)
    if !cancel.is_cancelled() {
        let mut known = known();
        if known.len() >= KNOWN_MOST {
            known.pop_front();
        }
        known.push_back((key, made.clone()));
    }
    Ok(made)
}

/// What scripts declared, by script and values, the latest last.
static KNOWN: std::sync::Mutex<std::collections::VecDeque<(u128, Declaration)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
const KNOWN_MOST: usize = 256;

fn declared_by(
    source: &str,
    values: &BTreeMap<String, Value>,
    cancel: &Cancel,
) -> Result<Declaration, ScriptError> {
    let (head, reached) = head_of(source, values, cancel)?;
    let mut out = head.declaration();
    out.refused = match &head.part_number {
        None if head.declared.is_empty() && !reached => None,
        None => Some(Refused {
            line: None,
            message: if head.declared.is_empty() {
                "Give the part a part number: write part_number before the part's first sketch or feature.".into()
            } else {
                "Give the part a part number: write part_number before the part's first sketch or feature, worked out from every argument.".into()
            },
        }),
        Some(number) => {
            let found = apart(source, &out, cancel);
            base_refused(&head, number, &found).or_else(|| {
                found.number_alike.map(|message| Refused {
                    line: Some(number.1),
                    message,
                })
            })
        }
    };
    Ok(out)
}

/// Values to try `d` at instead of `now`, to see whether the part number
/// changes with it: the other choices; else a step either way, the range's
/// ends and further, so a value rounded into the part number still moves it.
fn candidates(d: &Declared, now: &Value) -> Vec<Value> {
    let tried: Vec<Value> = match (&d.limit, d.kind) {
        (Limit::OneOf { values }, _) => values.clone(),
        (_, ArgKind::YesNo) => vec![Value::Bool(!now.as_bool().unwrap_or(false))],
        (_, ArgKind::Text) => {
            let t = now.as_str().unwrap_or_default();
            vec![
                json!(format!("{t}2")),
                json!(if t.is_empty() { "A" } else { "" }),
            ]
        }
        (limit, _) => {
            let x = now.as_f64().unwrap_or(0.0);
            let mut v = vec![x + 1.0];
            if let Limit::Range { low, high } = limit {
                v.extend([*low, *high]);
            }
            v.extend([if x == 0.0 { 10.0 } else { x * 2.0 }, x - 1.0, x + 10.0]);
            v.into_iter().map(Value::from).collect()
        }
    };
    let mut out: Vec<Value> = vec![];
    for v in tried.iter().filter_map(|v| d.regular(v).ok()) {
        if !palgo::same(&v, now) && !out.iter().any(|o| palgo::same(o, &v)) {
            out.push(v);
        }
    }
    out
}

/// Why `base`'s part number does not tell every argument apart, found by
/// running the head again with each changed: an argument whose every
/// change leaves it as it is is not used; a yes or no, or a choice, two of
/// whose values come to one part number, is not told apart. A part number
/// that hashes its arguments is used; none where every one is.
///
/// The same runs say which arguments the base number and the base description
/// change with.
fn apart(source: &str, base: &Declaration, cancel: &Cancel) -> Apart {
    let mut unused = vec![];
    let mut base_moved: Vec<String> = vec![];
    let mut described_moved: Vec<String> = vec![];
    let mut alike = vec![];
    for d in &base.declared {
        let Some(now) = base.values.get(&d.name) else {
            continue;
        };
        // a yes or no, or a choice: each value's part number, to find two
        // alike; anything else: until one change moves it
        let every = d.kind == ArgKind::YesNo || matches!(d.limit, Limit::OneOf { .. });
        let mut numbers: Vec<(Value, String)> = base
            .part_number
            .iter()
            .map(|n| (now.clone(), n.clone()))
            .collect();
        let mut moved = false;
        for c in candidates(d, now) {
            if cancel.is_cancelled() {
                return Apart::default();
            }
            let mut values = base.values.clone();
            values.insert(d.name.clone(), c.clone());
            let Ok((other, _)) = head_of(source, &values, cancel) else {
                continue;
            };
            let there = other.declaration();
            for (changed, list) in [
                (there.base_number != base.base_number, &mut base_moved),
                (
                    there.base_description != base.base_description,
                    &mut described_moved,
                ),
            ] {
                if changed && !list.contains(&d.label) {
                    list.push(d.label.clone());
                }
            }
            let Some((number, _)) = other.part_number else {
                continue;
            };
            moved |= base.part_number.as_ref() != Some(&number);
            numbers.push((c, number));
            if moved && !every {
                break;
            }
        }
        if numbers.len() > 1 && !moved {
            unused.push(d.label.clone());
        } else if every {
            let mut said: Vec<&str> = vec![];
            for (i, (_, n)) in numbers.iter().enumerate() {
                if said.contains(&n.as_str()) {
                    continue;
                }
                let group: Vec<String> = numbers[i..]
                    .iter()
                    .filter(|(_, m)| m == n)
                    .map(|(v, _)| d.shown(v))
                    .collect();
                if group.len() > 1 {
                    said.push(n);
                    alike.push(format!("{} {}", d.label, group.join(" and ")));
                }
            }
        }
    }
    let mut out = vec![];
    if !unused.is_empty() {
        out.push(format!(
            "The part number does not use: {}. Two parts that differ only in these would share a part number.",
            unused.join(", ")
        ));
    }
    if !alike.is_empty() {
        out.push(format!(
            "The part number is the same for {}: make it tell them apart.",
            alike.join("; ")
        ));
    }
    Apart {
        number_alike: (!out.is_empty()).then(|| out.join(" ")),
        base_moved,
        described_moved,
    }
}

/// What running a script's head with each argument changed found.
#[derive(Default)]
struct Apart {
    /// Why its part number does not tell every argument apart.
    number_alike: Option<String>,
    /// The arguments its base number changes with, by their labels.
    base_moved: Vec<String>,
    /// And its base description.
    described_moved: Vec<String>,
}

/// Why `head`'s base number or base description cannot be the part's: it changes with an argument, or this set's part number,
/// `number`, is the same as the base number, compared as Imbrex compares two
/// (its case aside). None where they can, where none is given, and where the
/// script has no arguments.
fn base_refused(head: &Head, number: &(String, u32), found: &Apart) -> Option<Refused> {
    for (what, given, moved) in [
        ("base number", &head.base_number, &found.base_moved),
        (
            "base description",
            &head.base_description,
            &found.described_moved,
        ),
    ] {
        if let Some((_, line)) = given
            && !moved.is_empty()
        {
            return Some(Refused {
                line: Some(*line),
                message: format!(
                    "The {what} changes with: {}. It must be the same for every argument.",
                    moved.join(", ")
                ),
            });
        }
    }
    let (base, _) = head.base_number.as_ref()?;
    (!head.declared.is_empty() && number.0.to_lowercase() == base.to_lowercase()).then(|| Refused {
        line: Some(number.1),
        message: format!(
            "The part number is the same as the base number, {base}. Each set of arguments needs its own."
        ),
    })
}

struct Runner<'a> {
    d: &'a mut Doc,
    cancel: Cancel,
    values: &'a BTreeMap<String, Value>,
    head: Head,
    /// What the document holds that no script made: kept first.
    fixed: Vec<ObjectId>,
    seen: Vec<ObjectId>,
    made: BTreeMap<ObjectId, (String, u32)>,
    built: BTreeSet<ObjectId>,
    building: Duration,
    stopped_in_build: bool,
    looks: Vec<Look>,
}

impl Runner<'_> {
    fn handle(&mut self, req: &str) -> Answer {
        let Ok(v) = serde_json::from_str::<Value>(req) else {
            return Answer::Refused("The engine could not read this call".into());
        };
        let line = v["line"].as_u64().unwrap_or(0) as u32;
        let c = &v["call"];
        let op = c["op"].as_str().unwrap_or_default();
        let r = match self.head.handle(op, c, line, self.values) {
            Some(r) => r,
            None => {
                self.head.modelled = true;
                match op {
                    "sketch" => self.sketch(c, line),
                    "tool" => self.tool(c, line),
                    "find" => self.find(c),
                    "body" => self.body(c),
                    _ => Err(said("The engine has no such call")),
                }
            }
        };
        match r {
            Ok(v) => Answer::Value(v.to_string()),
            Err(Halt::Said(s)) => Answer::Refused(s),
            Err(Halt::Stop) => Answer::Stop,
        }
    }

    fn key(c: &Value) -> Result<&str, Halt> {
        c["key"].as_str().ok_or_else(|| said("A call has no key"))
    }

    /// Puts `feature` in under its key's id, after this run's calls so far,
    /// the bar at it; and whether it is new.
    fn place(
        &mut self,
        key: &str,
        line: u32,
        label: &str,
        feature: Feature,
    ) -> Result<(ObjectId, bool), Halt> {
        if standard(key).is_some_and(|n| n == key) {
            return Err(said(format!(
                "{key} is the part's own: call this something else"
            )));
        }
        let id = id_of_key(key);
        if let Some((k, l)) = self.made.get(&id) {
            return Err(said(if k == key {
                format!(
                    "Line {l} made a call with this key already ({key}): give one of them a name"
                )
            } else {
                format!(
                    "This call ({key}) and line {l}'s ({k}) come to the same number: give one of them a name"
                )
            }));
        }
        let m = &mut self.d.model;
        let refused = |e: cad_model::HistoryError| said(e.to_string());
        let new = m.doc.get(id).is_none();
        match m.doc.get(id).cloned() {
            Some(o) => {
                // an earlier run's object of this number, its key's or another's
                let same = o.data == feature && o.name == key && o.label == label;
                if !same {
                    m.set(id, |o| {
                        o.data = feature;
                        o.name = key.to_owned();
                        o.label = label.to_owned();
                        o.attrs.insert(KEY_ATTR.into(), json!(key));
                    })
                    .map_err(refused)?;
                }
            }
            None => {
                let mut o = Object::new(id, key, label, feature);
                o.attrs.insert(KEY_ATTR.into(), json!(key));
                // made now: a merge of it keeps each body it takes in
                cad_features::made_now(&mut o);
                // an algorithmic part shows its bodies: what makes none (a
                // sketch, a plane, an axis, a point, a curve) is made
                // hidden; Show after it is the user's
                o.visible = !matches!(
                    o.data,
                    Feature::Sketch(_)
                        | Feature::Datum(_)
                        | Feature::ProjectedCurve(_)
                        | Feature::Bridge(_)
                );
                m.add_keyed(o, None).map_err(refused)?;
            }
        }
        self.made.insert(id, (key.to_owned(), line));
        self.seen.push(id);
        let mut order = self.fixed.clone();
        order.extend(&self.seen);
        let placed: BTreeSet<ObjectId> = order.iter().copied().collect();
        order.extend(m.doc.order().iter().filter(|x| !placed.contains(x)));
        m.set_order(order);
        m.set_tip(Some(id));
        Ok((id, new))
    }

    /// Builds as far as `id`; its failure is the call's refusal.
    fn build(&mut self, id: ObjectId) -> Result<(), Halt> {
        let t = Instant::now();
        let report = self.d.rebuild_upto(&self.cancel, id);
        self.building += t.elapsed();
        self.built.extend(report.built.iter().copied());
        if report.cancelled || self.cancel.is_cancelled() {
            self.stopped_in_build = true;
            return Err(Halt::Stop);
        }
        match self.d.results.get(id).map(|b| &b.result) {
            Some(Err(e)) => Err(said(e.message.english())),
            _ => Ok(()),
        }
    }

    /// The bodies feature `id` made or last changed, by the names picks
    /// give them, as the part stands.
    fn bodies_of(&self, id: ObjectId) -> Vec<String> {
        let doc = &self.d.model.doc;
        self.d
            .bodies(Upto::Bar)
            .iter()
            .filter(|b| b.changed_by == id || maker_of(b.id) == id)
            .map(|b| crate::part::body_id_name(doc, b.id).0)
            .collect()
    }

    /// The body called `name` as the part stands.
    fn body_named(&self, name: &str) -> Result<ObjectId, Halt> {
        let doc = &self.d.model.doc;
        self.d
            .bodies(Upto::Bar)
            .iter()
            .find(|b| crate::part::body_id_name(doc, b.id).as_str() == name)
            .map(|b| b.id)
            .ok_or_else(|| {
                said(format!(
                    "There is no body {name} at this point of the script"
                ))
            })
    }

    /// What a feature, body or element the script holds answers: the
    /// feature's name, the body's, the element as the part names it now.
    fn is_sketch(&self, key: &str) -> bool {
        self.d
            .object_id(&ObjectName(key.to_owned()))
            .ok()
            .and_then(|id| self.d.model.doc.get(id))
            .is_some_and(|o| o.data.is_sketch())
    }

    /// Sketch `key`'s drawing, if it is a sketch.
    fn sketch_state(&self, key: &str) -> Option<&cad_protocol::sketch::SketchState> {
        let id = self.d.object_id(&ObjectName(key.to_owned())).ok()?;
        match self.d.model.doc.get(id).map(|o| &o.data) {
            Some(Feature::Sketch(sk)) => Some(&sk.state),
            _ => None,
        }
    }

    /// The curves of sketch `key` that are not construction, each a pick of
    /// its own; none where `key` is no sketch.
    fn curves_of(&self, key: &str) -> Option<Vec<PickRef>> {
        Some(
            self.sketch_state(key)?
                .geometry
                .iter()
                .filter(|g| !g.construction)
                .map(|g| PickRef::of(ObjectName(key.to_owned()), &format!("Geo{}", g.id.0)))
                .collect(),
        )
    }

    /// The element whose lasting id is `id`, of `kind`, as the part names it
    /// now (`Edge7`): a query's answer held past a call that changed it is
    /// refused, not taken for another element at its number.
    fn element_now(&self, id: &str, kind: Kind) -> Result<ElementName, Halt> {
        let mut before = 0usize;
        for b in self.d.bodies(Upto::Bar).iter() {
            let list = b.shape.elements(kind);
            if let Some(at) = list.iter().position(|e| e.id.hex() == id) {
                return Ok(ElementName(format!(
                    "{}{}",
                    kind_word(kind).0,
                    before + at + 1
                )));
            }
            before += list.len();
        }
        Err(said(format!(
            "That {} is no longer on the part: a call since it was found changed it. Find it again after that call",
            kind_word(kind).1
        )))
    }

    /// The name of the body that holds the element whose lasting id is
    /// `id`, as picks name bodies; refused as [`Self::element_now`] refuses.
    fn body_holding(&self, id: &str, kind: Kind) -> Result<String, Halt> {
        let doc = &self.d.model.doc;
        self.d
            .bodies(Upto::Bar)
            .iter()
            .find(|b| b.shape.elements(kind).iter().any(|e| e.id.hex() == id))
            .map(|b| crate::part::body_id_name(doc, b.id).0)
            .ok_or_else(|| {
                said(format!(
                    "That {} is no longer on the part: a call since it was found changed it. Find it again after that call",
                    kind_word(kind).1
                ))
            })
    }

    /// One value given to input `input` of `tool`, as its picks.
    fn picks_of(
        &self,
        tool: &Tool,
        input: &cad_tools::Input,
        v: &Value,
        out: &mut Vec<PickRef>,
    ) -> Result<(), Halt> {
        let takes = |k: cad_tools::Kind| input.set.looks_for(k);
        let bodies_only = takes(cad_tools::Kind::Body)
            && !takes(cad_tools::Kind::Feature)
            && !takes(cad_tools::Kind::Sketch);
        match v {
            Value::Array(list)
                if !(input.id == "pieces"
                    && list.len() == 3
                    && list.iter().all(Value::is_number)) =>
            {
                for x in list {
                    self.picks_of(tool, input, x, out)?;
                }
            }
            Value::Null => {}
            // a Cut's pieces, each by a point on it
            Value::Array(p) if input.id == "pieces" => {
                let at = [p[0].as_f64(), p[1].as_f64(), p[2].as_f64()];
                if let [Some(x), Some(y), Some(z)] = at {
                    out.push(PickRef {
                        at: Some([x, y, z]),
                        ..PickRef::whole(ObjectName(PART.into()))
                    });
                }
            }
            // a pattern's copy to skip, by its number along it (the
            // original 1), or [along the first, along the second]
            Value::Number(n) if takes(cad_tools::Kind::Instance) => {
                let i = n
                    .as_u64()
                    .filter(|i| *i >= 2)
                    .ok_or_else(|| said("A copy is its number along the pattern: 2 and on"))?;
                out.push(PickRef::of(
                    ObjectName(String::new()),
                    &format!("{},0", i - 1),
                ));
            }
            Value::String(s) => {
                let name = standard(s).map_or_else(|| s.clone(), str::to_owned);
                out.push(PickRef::whole(ObjectName(name)));
            }
            Value::Object(o) => {
                if let Some(id) = o.get("element").and_then(Value::as_str) {
                    let kind = match o.get("kind").and_then(Value::as_str) {
                        Some("face") => Kind::Face,
                        Some("edge") => Kind::Edge,
                        _ => Kind::Vertex,
                    };
                    // where bodies alone are taken, a face is "a face of
                    // each": the body it is on, as a click in the box takes it
                    if bodies_only {
                        out.push(PickRef::whole(ObjectName(self.body_holding(id, kind)?)));
                        return Ok(());
                    }
                    let at = o
                        .get("at")
                        .and_then(|a| serde_json::from_value::<[f64; 3]>(a.clone()).ok());
                    out.push(PickRef {
                        element: self.element_now(id, kind)?,
                        at,
                        choice: o.get("choice").and_then(Value::as_str).map(str::to_owned),
                        ..PickRef::whole(ObjectName(PART.into()))
                    });
                } else if let Some(name) = o.get("body").and_then(Value::as_str) {
                    out.push(PickRef::whole(ObjectName(name.to_owned())));
                } else if let Some(key) = o.get("feature").and_then(Value::as_str) {
                    if let Some(at) = o.get("inside") {
                        let inside = serde_json::from_value::<[f64; 2]>(at.clone())
                            .map_err(|_| said("A region is a point in it, [x, y]"))?;
                        // named as the app names it, the smallest holding the
                        // point: a sketch with no element is read whole
                        let region = self
                            .sketch_state(key)
                            .and_then(|state| cad_sketch::regions::Regions::find(state).at(inside))
                            .ok_or_else(|| {
                                said(format!(
                                    "No region of {key} holds [{}, {}]",
                                    inside[0], inside[1]
                                ))
                            })?;
                        out.push(PickRef {
                            inside: Some(inside),
                            ..PickRef::of(
                                ObjectName(key.to_owned()),
                                &format!("Region{}", region + 1),
                            )
                        });
                    } else if let Some(curves) = self.curves_of(key).filter(|_| {
                        takes(cad_tools::Kind::Curve) && !takes(cad_tools::Kind::Sketch)
                    }) {
                        // a sketch where single curves are taken: each of its
                        // curves, as clicked one by one
                        out.extend(curves);
                    } else if bodies_only && !self.is_sketch(key) {
                        let id = id_of_key(key);
                        let bodies = self.bodies_of(id);
                        if bodies.is_empty() {
                            return Err(said(format!(
                                "{}: {key} leaves no body of its own here",
                                input.id
                            )));
                        }
                        out.extend(bodies.into_iter().map(|b| PickRef::whole(ObjectName(b))));
                    } else {
                        out.push(PickRef::whole(ObjectName(key.to_owned())));
                    }
                } else {
                    return Err(said(format!("{}: {v} is not something to pick", input.id)));
                }
            }
            v => {
                return Err(said(format!(
                    "{}: {v} is not something to pick for {}",
                    input.id,
                    tool.title.english()
                )));
            }
        }
        Ok(())
    }

    /// A call of a tool's function, read by its contract as the panel reads
    /// what is clicked and typed, put in under its key and built.
    fn tool(&mut self, c: &Value, line: u32) -> Result<Value, Halt> {
        let key = Self::key(c)?.to_owned();
        let fname = c["fn"].as_str().unwrap_or_default();
        let f = cad_algo::functions::function(fname)
            .ok_or_else(|| said(format!("There is no function {fname}")))?;
        let tool = f.tool;
        let ids = || {
            let mut all: Vec<&str> = tool
                .inputs
                .iter()
                .filter(|i| i.built)
                .map(|i| i.id)
                .collect();
            all.extend(tool.params.iter().map(|p| p.id));
            all.extend(tool.options.iter().map(|o| o.id));
            all.dedup();
            all.join(", ")
        };
        // what it was given by name; what by place is read once the options
        // say what it takes there (with of: :bodies, a
        // mirror's first is its bodies, not its features)
        let named: Vec<(String, Value)> = c["kw"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        // why `k` is not taken under the options given: the options it is
        // taken under, where it says
        let not_asked = |k: &str, only: Option<&[cad_tools::When]>| match only
            .map(|w| cad_tools::script::only_with(tool, w, cad_tools::script::Spelling::Script))
        {
            Some(with) if !with.is_empty() => said(format!("{k} applies only with {with}")),
            _ => said(format!("{k} is not asked for with those options")),
        };
        let each_of = |k: &str| {
            tool.inputs
                .iter()
                .filter(|i| i.built)
                .filter_map(|i| i.each.as_ref())
                .find(|e| e.id == k)
        };
        // the options first: what else there is goes by them
        let mut call = ToolCall::of(tool);
        let mut options = tool.defaults();
        for (k, v) in &named {
            let Some(opt) = tool.options.iter().find(|o| o.id == k) else {
                continue;
            };
            if tool.inputs.iter().any(|i| i.id == k) {
                continue;
            }
            // a switch and the value it brings have one name (an extrude's
            // draft): a value turns it on
            let valued = tool.params.iter().any(|p| p.id == k) && !v.is_boolean();
            let set = if valued {
                OptValue::Switch(true)
            } else {
                option_value(opt, v)?
            };
            options.set(
                opt.id,
                match &set {
                    OptValue::Switch(on) => cad_tools::Value::Switch(*on),
                    OptValue::Choice(c) => cad_tools::Value::Choice(c.clone()),
                },
            );
            call.options.insert(opt.id.to_owned(), set);
        }
        // merge said, it adds, rather than cut where it goes into a body
        let adds = tool.options.iter().any(|o| {
            o.id == "operation"
                && matches!(&o.kind, OptKind::OneOf { choices, .. } if choices.iter().any(|c| c.id == "add"))
        });
        if adds
            && named.iter().any(|(k, _)| k == "merge")
            && !call.options.contains_key("operation")
        {
            options.set("operation", cad_tools::Value::Choice("add".into()));
            call.options
                .insert("operation".into(), OptValue::Choice("add".into()));
        }
        // an option said that its others leave out is refused, as an input or
        // a value is, never taken and then dropped (a mirror of
        // features told merge: false merged)
        for (k, _) in &named {
            let Some(opt) = tool.options.iter().find(|o| o.id == k) else {
                continue;
            };
            if tool.inputs.iter().any(|i| i.id == k) {
                continue;
            }
            if !tool.options_now(&options).any(|o| o.id == k) {
                return Err(not_asked(k, Some(opt.only)));
            }
        }
        // what it takes by place, as the options given ask, but what was given
        // by name: an option that asks for an input before the main value
        // (extrude's end: :up_to_surface, its end_face) leaves the value where
        // it was for a call that names that input
        let all = cad_tools::script::positional_with(tool, &options);
        let is_named = |id: &str| named.iter().any(|(k, _)| k == id);
        let positional: Vec<&str> = all.iter().copied().filter(|id| !is_named(id)).collect();
        let by_place = c["args"].as_array().cloned().unwrap_or_default();
        if by_place.len() > positional.len() {
            if let Some(k) = all.iter().take(by_place.len()).find(|id| is_named(id)) {
                return Err(said(format!("{k} is given twice")));
            }
            return Err(said(format!(
                "{fname} takes {} by place ({}): name the rest",
                positional.len(),
                positional.join(", ")
            )));
        }
        let mut given: Vec<(String, Value)> = by_place
            .into_iter()
            .zip(&positional)
            .map(|(v, id)| ((*id).to_owned(), v))
            .collect();
        for (k, v) in named {
            if given.iter().any(|(g, _)| *g == k) {
                return Err(said(format!("{k} is given twice")));
            }
            given.push((k, v));
        }
        for (k, v) in &given {
            if let Some(input) = tool.inputs.iter().find(|i| i.id == k && i.built) {
                let Some(now) = tool.input(&options, k) else {
                    // the options it is taken under, where one input has the name
                    let mut alike = tool.inputs.iter().filter(|i| i.id == k && i.built);
                    let only = match (alike.next(), alike.next()) {
                        (Some(one), None) => Some(one.only),
                        _ => None,
                    };
                    return Err(not_asked(k, only));
                };
                let mut picks = vec![];
                self.picks_of(tool, now, v, &mut picks)?;
                if let Some(most) = now.count.most()
                    && picks.len() as u32 > most
                {
                    return Err(said(format!(
                        "{} takes {most}, and {} were given",
                        input.label.english(),
                        picks.len()
                    )));
                }
                call.inputs.insert(k.clone(), picks);
            } else if let Some(p) = tool
                .params
                .iter()
                .find(|p| p.id == k && !(v.is_boolean() && tool.options.iter().any(|o| o.id == k)))
            {
                if !tool.all_hold(&options, p.only) {
                    return Err(not_asked(k, Some(p.only)));
                }
                let n = v
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| said(format!("{k}: {v} is not a number")))?;
                if p.kind == cad_tools::ParamKind::Count && (n - n.round()).abs() > 1e-9 {
                    return Err(said(format!("{k}: {n} is not a whole number")));
                }
                call.params.insert(k.clone(), n);
            } else if tool.options.iter().any(|o| o.id == k) || each_of(k).is_some() {
            } else {
                return Err(said(format!("{fname} has no {k}: it takes {}", ids())));
            }
        }
        // one choice for every pick that has one of its own, but those it
        // was said of in the pick
        for (k, v) in &given {
            let Some(each) = each_of(k) else {
                continue;
            };
            let choice = v
                .as_str()
                .and_then(|s| {
                    each.choices
                        .iter()
                        .filter(|c| c.built)
                        .find(|c| c.id == s || c.label.english().eq_ignore_ascii_case(s))
                })
                .map(|c| c.id)
                .ok_or_else(|| {
                    said(format!(
                        "{k}: {v} is not one of {}",
                        each.choices
                            .iter()
                            .filter(|c| c.built)
                            .map(|c| c.id)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })?;
            let option = tool.options.iter().any(|o| o.id == k);
            for i in tool
                .inputs
                .iter()
                .filter(|i| i.each.as_ref().map(|e| e.id) == Some(each.id))
            {
                for p in call.inputs.get_mut(i.id).into_iter().flatten() {
                    if p.choice.is_some() {
                        continue;
                    }
                    let edge = p.element.as_str().starts_with("Edge");
                    p.choice = (!option && edge).then(|| choice.to_owned());
                }
            }
        }
        // what it does not ask for under its options is not sent, and what
        // it does and was not given is as the tool starts
        let now: Vec<_> = tool.params_now(&options).collect();
        call.params.retain(|id, _| now.iter().any(|p| p.id == id));
        for p in now {
            call.params.entry(p.id.to_owned()).or_insert(p.default);
        }
        let inputs: Vec<_> = tool.inputs_now(&options).collect();
        call.inputs
            .retain(|id, _| inputs.iter().any(|i| i.id == id));
        for i in inputs {
            if call.input(i.id).is_empty() && !i.optional && i.count.least() > 0 {
                return Err(said(format!(
                    "{fname} needs {}: {}",
                    i.id,
                    i.prompt.english()
                )));
            }
        }
        for o in tool.options_now(&options) {
            match options.get(o.id) {
                Some(cad_tools::Value::Switch(on)) => {
                    call.options
                        .entry(o.id.to_owned())
                        .or_insert(OptValue::Switch(*on));
                }
                Some(cad_tools::Value::Choice(c)) => {
                    call.options
                        .entry(o.id.to_owned())
                        .or_insert_with(|| OptValue::Choice(c.clone()));
                }
                None => {}
            }
        }
        call.options
            .retain(|id, _| tool.options_now(&options).any(|o| o.id == id));
        let feature =
            crate::features::feature_of_call(self.d, &call, None).map_err(|e| said(e.message))?;
        let label = c["name"].as_str().unwrap_or(&key).to_owned();
        let hide = crate::features::used_up(self.d, &feature);
        let (id, new) = self.place(&key, line, &label, feature)?;
        // the sketches it uses up hidden as it is made, as the app's are;
        // Hide and Show after it the user's, what shows
        if new {
            for sketch in hide {
                if self.d.model.doc.get(sketch).is_some_and(|o| o.visible) {
                    self.d
                        .model
                        .set(sketch, |o| o.visible = false)
                        .map_err(|e| said(e.to_string()))?;
                }
            }
        }
        self.build(id)?;
        Ok(json!({"object": key, "id": id.0, "bodies": self.bodies_of(id)}))
    }

    /// What a sketch goes on: a standard plane by its word, a plane the
    /// script made, a flat face it found.
    fn support_of(&self, on: &Value) -> Result<ps::SketchSupport, Halt> {
        let base = |p| ps::SketchSupport::BasePlane { plane: p };
        Ok(match on {
            Value::String(s) => match standard(s) {
                Some(n) if n == PLANES[0] => base(ps::BasePlane::Xy),
                Some(n) if n == PLANES[1] => base(ps::BasePlane::Xz),
                Some(n) if n == PLANES[2] => base(ps::BasePlane::Yz),
                _ => {
                    return Err(said(format!(
                        "A sketch goes on xy, xz, yz, a plane or a flat face, not {s}"
                    )));
                }
            },
            Value::Object(o) if o.contains_key("feature") => ps::SketchSupport::Face {
                object: ObjectName(o["feature"].as_str().unwrap_or_default().to_owned()),
                element: ElementName(String::new()),
            },
            Value::Object(o) if o.get("kind").and_then(Value::as_str) == Some("face") => {
                ps::SketchSupport::Face {
                    object: ObjectName(PART.into()),
                    element: self.element_now(
                        o.get("element").and_then(Value::as_str).unwrap_or_default(),
                        Kind::Face,
                    )?,
                }
            }
            v => {
                return Err(said(format!(
                    "A sketch goes on xy, xz, yz, a plane or a flat face, not {v}"
                )));
            }
        })
    }

    /// A sketch, drawn as its shapes say (`cad_script::sketch`): each
    /// curve tagged by its shape's key, so its elements' ids are the same
    /// whatever is drawn before it.
    fn sketch(&mut self, c: &Value, line: u32) -> Result<Value, Halt> {
        let key = Self::key(c)?.to_owned();
        let support = self.support_of(&c["on"])?;
        let (frame, on, on_plane) =
            crate::sketch_model::support(self.d, &support, None).map_err(|e| said(e.message))?;
        let mut sk = Sketch {
            on,
            on_plane,
            ..Sketch::new(frame, serde_json::to_value(&support).unwrap_or_default())
        };
        let mut drawing = Drawing::default();
        drawing.shapes(&c["shapes"]).map_err(said)?;
        drawing.join();
        let vars = cad_model::Variables::default();
        let refusal = || {
            cad_sketch::ops::Refusal::Invalid(
                // a script's language stays English (words-keep.tsv)
                cad_words::Text::verbatim("A script's sketch is drawn from its shapes alone"),
            )
        };
        // one batch, but where a relation is of a control point the batch
        // is yet to make
        let controls = drawing.controls.len();
        let pending = |r: &GeoRef| (0..controls).any(|i| r.geo == pending_control(i));
        let later = drawing.related.iter().any(|op| {
            matches!(op, SketchOp::AddConstraint { first, second, third, .. }
                if [Some(first), second.as_ref(), third.as_ref()].into_iter().flatten().any(pending))
        });
        let mut ops = std::mem::take(&mut drawing.ops);
        if !later {
            ops.append(&mut drawing.related);
        }
        let (added, _, mut picked) = crate::sketches::apply_ops(&mut sk, ops, refusal(), &vars)
            .map_err(|e| said(e.message))?;
        let mut ids: BTreeMap<i32, GeoId> = BTreeMap::new();
        for (i, g) in added.iter().enumerate() {
            ids.insert(pending_geo(i).0, *g);
        }
        for (i, (spline, at)) in drawing.controls.iter().enumerate() {
            let pole = ids
                .get(&spline.0)
                .and_then(|g| poles_of(&sk.state, *g).get(*at).copied());
            if let Some(g) = pole {
                ids.insert(pending_control(i).0, g);
            }
        }
        if !drawing.related.is_empty() {
            let mut related = std::mem::take(&mut drawing.related);
            for op in &mut related {
                if let SketchOp::AddConstraint {
                    first,
                    second,
                    third,
                    ..
                } = op
                {
                    for r in [Some(first), second.as_mut(), third.as_mut()]
                        .into_iter()
                        .flatten()
                    {
                        if let Some(g) = ids.get(&r.geo.0) {
                            r.geo = *g;
                        }
                    }
                }
            }
            let (_, _, more) = crate::sketches::apply_ops(&mut sk, related, refusal(), &vars)
                .map_err(|e| said(e.message))?;
            picked.extend(more);
        }
        // every curve tagged by the key of its shape; what showing a
        // spline's control points makes (a circle on each, a point on each
        // knot, a line along each leg of the control polygon) by its
        // spline's and its place
        let mut tag_of: BTreeMap<GeoId, (u64, String)> = BTreeMap::new();
        let legs = cad_sketch::control_points::legs(&sk.state);
        for (i, g) in added.iter().enumerate() {
            let name = drawing.made.get(i).cloned().unwrap_or_default();
            let (poles, knots) = cad_sketch::control_points::handles(&sk.state, *g);
            let mut tag = |geo: GeoId, what: &str, k: usize| {
                let key = format!("{name}\0{what} {}", k + 1);
                tag_of.insert(geo, (tag_of_shape(&key), key));
            };
            for (k, pole) in poles.into_iter().enumerate() {
                tag(pole, "pole", k);
            }
            for (k, knot) in knots.into_iter().enumerate() {
                tag(knot, "knot", k);
            }
            for (leg, (_, k)) in legs.iter().filter(|(_, (curve, _))| curve == g) {
                tag(*leg, "leg", *k);
            }
            tag_of.insert(*g, (tag_of_shape(&name), name));
        }
        let mut tags = Vec::with_capacity(sk.state.geometry.len());
        let mut seen_tags: BTreeMap<u64, &str> = BTreeMap::new();
        for g in &sk.state.geometry {
            let (tag, name) = tag_of.get(&g.id).ok_or_else(|| {
                said("The engine made a curve in this sketch that no shape named")
            })?;
            if let Some(other) = seen_tags.insert(*tag, name) {
                return Err(said(format!(
                    "Two shapes of this sketch come to one key ({other} and {name}): give one a name"
                )));
            }
            tags.push(*tag);
        }
        sk.next_tag = tags.iter().max().map_or(1, |t| t + 1);
        sk.tags = tags;
        let tags = sk.tags.clone();
        cad_gcs::relate_with(&mut Solver::new(), &mut sk.state, Some(&tags), &picked);
        let label = c["name"].as_str().unwrap_or(&key).to_owned();
        let (id, _) = self.place(&key, line, &label, Feature::Sketch(sk))?;
        self.build(id)?;
        Ok(json!({"object": key, "id": id.0, "sketch": true, "bodies": []}))
    }

    /// The faces, edges and vertices a query asks for, as the part stands, in
    /// the words `cad_script::elements` reads; each answered with its
    /// lasting id.
    fn find(&mut self, c: &Value) -> Result<Value, Halt> {
        let mut words = c["words"].clone();
        let Some(w) = words.as_object_mut() else {
            return Err(said(
                "What to find is a list of words: kind: :edge, along: :z",
            ));
        };
        // the bodies to look in: a feature's, a body, by name
        let mut scope: Option<Vec<String>> = c["bodies"].as_array().map(|a| {
            a.iter()
                .filter_map(|b| b.as_str().map(str::to_owned))
                .collect()
        });
        if let Some(b) = w.remove("body") {
            let names = match &b {
                Value::String(s) => vec![s.clone()],
                Value::Object(o) if o.contains_key("body") => {
                    vec![o["body"].as_str().unwrap_or_default().to_owned()]
                }
                Value::Object(o) if o.contains_key("feature") => {
                    self.bodies_of(id_of_key(o["feature"].as_str().unwrap_or_default()))
                }
                v => return Err(said(format!("body: {v} is not a body"))),
            };
            scope = Some(names);
        }
        if let Some(Value::Object(o)) = w.get("made_by").cloned()
            && let Some(k) = o.get("feature").and_then(Value::as_str)
        {
            w.insert("made_by".into(), json!(k));
        }
        let find = Find::read(&words).map_err(said)?;
        let (all, lasting) = measured(self.d, scope.as_deref(), &|c| {
            find.may(c, &|want, own| want == own.as_str())
        });
        let chosen = find.choose(all, &|want, made_by| want == made_by.as_str());
        Ok(Value::Array(
            chosen
                .into_iter()
                .map(|f| {
                    let i = &f.info;
                    json!({
                        "id": lasting.get(f.candidate.element.as_str()),
                        "name": f.candidate.element.as_str(),
                        "kind": f.candidate.kind.word(),
                        "form": i.form,
                        "position": i.position,
                        "direction": i.direction,
                        "radius": i.radius,
                        "length": i.length,
                        "area": i.area,
                        "made_by": i.made_by.as_ref().map(|m| m.as_str()),
                        "body": f.candidate.body.as_ref().map(|b| b.as_str()),
                    })
                })
                .collect(),
        ))
    }

    /// A body named, given a material or a finish: kept until the run
    /// ends, then written (`LOOKS`).
    fn body(&mut self, c: &Value) -> Result<Value, Halt> {
        let name = match &c["body"] {
            Value::String(s) => s.clone(),
            Value::Object(o) if o.contains_key("body") => {
                o["body"].as_str().unwrap_or_default().to_owned()
            }
            Value::Object(o) if o.contains_key("feature") => {
                let key = o["feature"].as_str().unwrap_or_default();
                match self.bodies_of(id_of_key(key)).as_slice() {
                    [one] => one.clone(),
                    [] => return Err(said(format!("{key} leaves no body of its own"))),
                    many => {
                        return Err(said(format!(
                            "{key} leaves {} bodies: give body one of them, from its bodies",
                            many.len()
                        )));
                    }
                }
            }
            v => return Err(said(format!("{v} is not a body"))),
        };
        let id = self.body_named(&name)?;
        let text = |k: &str| c[k].as_str().map(str::to_owned);
        let look = Look {
            body: id.0,
            label: text("label"),
            material: text("material"),
            finish: text("finish"),
        };
        self.looks.retain(|l| l.body != id.0);
        self.looks.push(look);
        Ok(Value::Null)
    }
}

/// Every face, edge and vertex of the part's bodies as it stands, in
/// `scope`'s bodies where given, that `keep` takes, named as the part
/// names them (`Face3`, counted across its bodies), measured; with each
/// one's lasting id by its name. A script's `find` and a query written for
/// a click (`algo.query_of`) go through it.
pub(crate) fn measured(
    d: &Doc,
    scope: Option<&[String]>,
    keep: &dyn Fn(&Candidate) -> bool,
) -> (Vec<Found>, BTreeMap<String, String>) {
    let doc = &d.model.doc;
    let bodies = d.bodies(Upto::Bar);
    let mut all = vec![];
    let mut lasting: BTreeMap<String, String> = BTreeMap::new();
    let mut read_as = vec![];
    let mut before = [0u32; 3];
    for b in bodies.iter() {
        let name = crate::part::body_id_name(doc, b.id);
        let wanted = scope.is_none_or(|s| s.iter().any(|n| n == name.as_str()));
        let t = &b.shape.topology;
        for (k, kind) in [Kind::Face, Kind::Edge, Kind::Vertex]
            .into_iter()
            .enumerate()
        {
            let n = b.shape.elements(kind).len() as u32;
            if wanted {
                let reads = (kind == Kind::Edge)
                    .then(|| cad_occt::sketch::seam_split_edges(&b.shape.shape).ok())
                    .flatten()
                    .unwrap_or_default();
                for local in 1..=n {
                    let i = local as usize - 1;
                    let bounds = match kind {
                        Kind::Face => t.faces.get(i).map(|f| (f.low, f.high)),
                        Kind::Edge => {
                            let e = &t.edges[i];
                            // a seam, a point and the rest of a rim a
                            // seam splits are no edges of their own
                            let rest = reads.get(i).is_some_and(|lead| *lead != local);
                            if e.degenerated || t.is_seam(local) || rest {
                                continue;
                            }
                            Some((e.low, e.high))
                        }
                        Kind::Vertex => t.vertices.get(i).map(|p| (*p, *p)),
                    };
                    let element =
                        ElementName(format!("{}{}", kind_word(kind).0, before[k] + local));
                    let candidate = Candidate {
                        element: element.clone(),
                        kind: [
                            ElementKindWord::Face,
                            ElementKindWord::Edge,
                            ElementKindWord::Vertex,
                        ][k],
                        body: Some(name.clone()),
                        bounds: bounds.map(|(lo, hi)| [lo.map(|x| x as f32), hi.map(|x| x as f32)]),
                    };
                    if !keep(&candidate) {
                        continue;
                    }
                    let info = crate::shapes::element_info(
                        d,
                        &b.shape,
                        kind,
                        local,
                        &element,
                        &mut read_as,
                    );
                    if let Some(e) = b.shape.element(kind, local) {
                        lasting.insert(element.0.clone(), e.id.hex());
                    }
                    all.push(Found { candidate, info });
                }
            }
            before[k] += n;
        }
    }
    (all, lasting)
}

/// A Kind's name prefix and its word.
fn kind_word(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Face => ("Face", "face"),
        Kind::Edge => ("Edge", "edge"),
        Kind::Vertex => ("Vertex", "vertex"),
    }
}

/// A choice or a switch a script gave option `opt`.
fn option_value(opt: &cad_tools::Opt, v: &Value) -> Result<OptValue, Halt> {
    match (&opt.kind, v) {
        (OptKind::Switch { .. }, Value::Bool(on)) => {
            opt.switch_set(*on).map(OptValue::Switch).map_err(said)
        }
        (OptKind::Switch { .. }, v) => Err(said(format!("{}: {v} is not true or false", opt.id))),
        (OptKind::OneOf { .. }, v) => {
            let s = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                v => return Err(said(format!("{}: {v} is not one of its choices", opt.id))),
            };
            opt.choice_named(&s)
                .map(|c| OptValue::Choice(c.to_owned()))
                .map_err(said)
        }
        (OptKind::Text, _) => Err(said(format!("{} is not for a script", opt.id))),
    }
}

/// Writes what this run said of the bodies, and takes back what the last
/// run said and this one no longer does, where nobody changed it since.
fn write_looks(d: &mut Doc, looks: &[Look]) {
    let before: Vec<Look> = d
        .model
        .doc
        .attr(LOOKS)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    for old in &before {
        let now = looks
            .iter()
            .find(|l| l.body == old.body)
            .cloned()
            .unwrap_or_default();
        crate::bodies::change(&mut d.model, ObjectId(old.body), |r| {
            for (slot, was, will) in [
                (&mut r.label, &old.label, &now.label),
                (&mut r.material, &old.material, &now.material),
                (&mut r.finish, &old.finish, &now.finish),
            ] {
                if was.is_some() && will.is_none() && slot == was {
                    *slot = None;
                }
            }
        });
    }
    for l in looks {
        crate::bodies::change(&mut d.model, ObjectId(l.body), |r| {
            for (slot, will) in [
                (&mut r.label, &l.label),
                (&mut r.material, &l.material),
                (&mut r.finish, &l.finish),
            ] {
                if will.is_some() {
                    slot.clone_from(will);
                }
            }
        });
    }
    let kept = (!looks.is_empty()).then(|| serde_json::to_value(looks).unwrap_or_default());
    if d.model.doc.attr(LOOKS) != kept.as_ref() {
        d.model.set_attr(LOOKS, kept);
    }
}

/// Runs `source` in document `d` with the arguments `values` (by name; any
/// other is its default), inside a step its caller opened or outside the
/// undo history (`Model::begin_outside`): what it made stays where the
/// script finishes, and where it fails what it changed is taken back, the
/// part as the last run that built left it. Builds as it goes, and at the
/// end the part as it stands.
pub fn run_in(
    d: &mut Doc,
    cancel: &Cancel,
    source: &str,
    values: &BTreeMap<String, Value>,
    partial: Partial,
) -> Report {
    let asks = cancel.clone();
    let failed = |message: String| Report {
        outcome: Err(ScriptError::Raised {
            line: None,
            class: "RuntimeError".into(),
            message,
            backtrace: vec![],
            meant: None,
        }),
        printed: String::new(),
        made: BTreeMap::new(),
        built: BTreeSet::new(),
        script: Duration::ZERO,
        building: Duration::ZERO,
        stopped_in_build: false,
        declaration: Declaration::default(),
        built_to: None,
    };
    // the head first, refused before anything builds
    let head_t = Instant::now();
    let declared = declaration(source, values, cancel);
    let in_head = head_t.elapsed();
    let declaration = match declared {
        Ok(declaration) => declaration,
        Err(err) => {
            // the arguments as their defaults declare them, so a value the
            // script no longer takes can be changed; none where the head
            // fails at those too
            let declaration = head_of(source, &BTreeMap::new(), cancel)
                .map(|(head, _)| head.declaration())
                .unwrap_or_default();
            return Report {
                outcome: Err(err),
                script: in_head,
                declaration,
                ..failed(String::new())
            };
        }
    };
    if let Some(r) = &declaration.refused {
        return Report {
            outcome: Err(ScriptError::Raised {
                line: r.line,
                class: "RefusedError".into(),
                message: r.message.clone(),
                backtrace: vec![],
                meant: None,
            }),
            script: in_head,
            declaration,
            ..failed(String::new())
        };
    }
    let Ok(mut rt) = Runtime::polling(Limits::default(), Box::new(move || asks.is_cancelled()))
    else {
        return failed("The script runtime could not start".into());
    };
    if let Err(err) = rt.load("functions", functions()).outcome {
        return failed(format!("The engine's functions for scripts fail: {err}"));
    }
    let at = d.model.savepoint();
    let fixed = d
        .model
        .doc
        .order()
        .iter()
        .copied()
        .filter(|id| id.0 < KEYED_FROM)
        .collect();
    let mut runner = Runner {
        d,
        cancel: cancel.clone(),
        values,
        head: Head::default(),
        fixed,
        seen: vec![],
        made: BTreeMap::new(),
        built: BTreeSet::new(),
        building: Duration::ZERO,
        stopped_in_build: false,
        looks: vec![],
    };
    let t = Instant::now();
    let run = rt.run_calling(source, &mut |req| runner.handle(req));
    let total = t.elapsed();
    let Runner {
        d,
        seen,
        fixed,
        made,
        mut built,
        mut building,
        stopped_in_build,
        looks,
        ..
    } = runner;
    let mut outcome = run.outcome.map(|_| ());
    if outcome.is_ok() {
        // what an earlier run made that this one did not: taken away, the
        // last first
        let kept: BTreeSet<ObjectId> = seen.iter().copied().collect();
        let gone: Vec<ObjectId> = d
            .model
            .doc
            .order()
            .iter()
            .rev()
            .copied()
            .filter(|id| id.0 >= KEYED_FROM && !kept.contains(id))
            .collect();
        let mut order = fixed.clone();
        order.extend(&seen);
        d.model.set_order(order);
        for id in gone {
            if let Err(err) = d.model.remove(id) {
                outcome = Err(ScriptError::Raised {
                    line: None,
                    class: "RuntimeError".into(),
                    message: err.to_string(),
                    backtrace: vec![],
                    meant: None,
                });
                break;
            }
        }
        d.model.set_tip(seen.last().copied());
        write_looks(d, &looks);
        // the part number and description the script gives, as a part's own
        for (key, text) in [
            ("part_number", &declaration.part_number),
            ("description", &declaration.description),
        ] {
            let text = text.as_deref().unwrap_or_default();
            let now = d.model.properties().get(key).map(|p| p.value.clone());
            if now.as_deref() != Some(text)
                && let Err(err) = d.model.set_property(key, text)
            {
                outcome = Err(raised(err.0.english()));
                break;
            }
        }
    }
    let in_run = building;
    let t = Instant::now();
    let mut built_to = None;
    if outcome.is_ok() {
        let report = d.rebuild(cancel);
        built.extend(report.built.iter().copied());
    } else if partial == Partial::Keep {
        // the bar at the last call that built: the failing call's feature,
        // or one a stop cut short, goes past it with the calls after it
        // (`place` ordered them so)
        let mut upto = seen.clone();
        if let Some(&last) = upto.last()
            && (stopped_in_build || !matches!(d.results.get(last).map(|b| &b.result), Some(Ok(_))))
        {
            upto.pop();
        }
        built_to = upto.last().and_then(|id| made.get(id)).map(|(_, l)| *l);
        // what the calls that ran said of the bodies, and no more: a name or
        // material a later line gives, kept from the last run that built,
        // would make the part depend on what ran before
        write_looks(d, &looks);
        let keyed = d.model.doc.order().iter().any(|id| id.0 >= KEYED_FROM);
        let tip = match upto.last() {
            Some(&id) => Some(id),
            None if keyed => fixed.last().copied(),
            None => None,
        };
        d.model.set_tip(tip);
        d.rebuild(&Cancel::new());
    } else {
        // the part as the last run that built left it, built again where
        // this one built over it, with a token of its own: the run's is the
        // one a stop cancelled
        d.model.rollback(at);
        d.rebuild(&Cancel::new());
    }
    building += t.elapsed();
    Report {
        outcome,
        printed: run.printed,
        made,
        built,
        script: in_head + total.saturating_sub(in_run),
        building,
        stopped_in_build,
        declaration,
        built_to,
    }
}

/// Runs `source` against document `doc` with `args` (by name), one step of
/// its model ("Run Script"): what it made stays where the script finishes,
/// and nothing changes where it fails.
pub fn run(e: &mut Engine, doc: DocId, source: &str, args: &Value) -> Report {
    let cancel = e.cancel.clone();
    let values: BTreeMap<String, Value> = args
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let refused = |message: String| Report {
        outcome: Err(ScriptError::Raised {
            line: None,
            class: "RuntimeError".into(),
            message,
            backtrace: vec![],
            meant: None,
        }),
        printed: String::new(),
        made: BTreeMap::new(),
        built: BTreeSet::new(),
        script: Duration::ZERO,
        building: Duration::ZERO,
        stopped_in_build: false,
        declaration: Declaration::default(),
        built_to: None,
    };
    let d = match e.doc_mut(doc) {
        Ok(d) => d,
        Err(err) => return refused(err.message),
    };
    if d.model.begin("Run Script").is_err() {
        return refused(crate::doc::FINISH_FIRST.english().to_owned());
    }
    let report = run_in(d, &cancel, source, &values, Partial::RollBack);
    if report.outcome.is_ok() {
        let _ = d.model.commit();
        d.modified = true;
    } else {
        let _ = d.model.abort();
    }
    report
}
