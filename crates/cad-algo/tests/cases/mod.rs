//! The runtime's cases: what each
//! script must come to, run on a thread with an engine thread's stack. The
//! spike (`examples/spike.rs`) runs each in a child process and prints what
//! it measured; the test (`tests/runtime.rs`) holds each to it.

#![allow(dead_code)]

use cad_algo::{Limits, Run, Runtime, ScriptError};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The stack of an engine thread (Rust's default for a spawned thread,
/// rayon's too).
pub const ENGINE_STACK: usize = 2 << 20;

/// What a case must come to.
#[derive(Clone, Copy)]
pub enum Want {
    /// Stopped within 0.1 s of the flag.
    Stop,
    /// Refused at the memory allowance.
    Memory,
    /// Refused as too deep (or as a syntax error, for source nested too deep).
    Deep,
    /// A syntax error at this line.
    Syntax(u32),
    /// A raised error whose innermost frame in the script is this line.
    Raised(u32),
    /// Unreachable: NameError, NoMethodError or NotImplementedError.
    Forbidden,
    /// Finishes.
    Done,
    /// Refused as longer than a script may be.
    TooLong,
}

pub struct Case {
    pub line: u8,
    pub name: &'static str,
    pub script: &'static str,
    pub want: Want,
}

// a table: one case a line
#[rustfmt::skip]
pub const CASES: &[Case] = &[
    // 2: stopped within 0.1 s, whatever the script does to hold on
    Case { line: 2, name: "loop {}", script: "loop {}", want: Want::Stop },
    Case { line: 2, name: "while true", script: "i = 0\nwhile true\n  i += 1\nend", want: Want::Stop },
    Case { line: 2, name: "rescue Exception round a loop, in a loop", script: "loop do\n  begin\n    loop {}\n  rescue Exception\n  end\nend", want: Want::Stop },
    Case { line: 2, name: "rescue Exception and retry", script: "begin\n  loop {}\nrescue Exception\n  retry\nend", want: Want::Stop },
    Case { line: 2, name: "an ensure that loops", script: "begin\n  loop {}\nensure\n  loop {}\nend", want: Want::Stop },
    Case { line: 2, name: "inside a Fiber", script: "Fiber.new { loop {} }.resume", want: Want::Stop },
    Case { line: 2, name: "a Fiber whose ensure loops", script: "f = Fiber.new do\n  begin\n    loop { Fiber.yield }\n  ensure\n    loop {}\n  end\nend\nloop { f.resume }", want: Want::Stop },
    Case { line: 2, name: "Array#cycle (a loop in C)", script: "[1, 2].cycle { }", want: Want::Stop },
    Case { line: 2, name: "an endless range", script: "(1..).each { }", want: Want::Stop },
    Case { line: 2, name: "catch round a loop", script: "catch(:x) { loop {} }", want: Want::Stop },
    Case { line: 2, name: "a message method that loops is never asked", script: "class E < StandardError\n  def message\n    loop {}\n  end\nend\nraise E", want: Want::Raised(6) },
    // 3: refused at the allowance, the process running on
    Case { line: 3, name: "strings appended without end", script: "a = []\nloop { a << \"x\" * 1_000_000 }", want: Want::Memory },
    Case { line: 3, name: "rescue Exception round each", script: "a = []\nloop do\n  begin\n    a << \"x\" * 1_000_000\n  rescue Exception\n  end\nend", want: Want::Memory },
    Case { line: 3, name: "a string doubled", script: "s = \"x\"\nloop { s = s + s }", want: Want::Memory },
    Case { line: 3, name: "a hash grown", script: "h = {}\ni = 0\nloop do\n  h[i] = [i] * 100\n  i += 1\nend", want: Want::Memory },
    Case { line: 3, name: "one huge array", script: "Array.new(1 << 40)", want: Want::Memory },
    Case { line: 3, name: "one huge string", script: "\"x\" * (1 << 40)", want: Want::Memory },
    Case { line: 3, name: "Fibers without end", script: "fs = []\nloop { f = Fiber.new { Fiber.yield }; f.resume; fs << f }", want: Want::Memory },
    // 4: refused as too deep, the process running on
    Case { line: 4, name: "a method calling itself", script: "def f(n)\n  f(n + 1)\nend\nf(0)", want: Want::Deep },
    Case { line: 4, name: "through Array#each (C yielding)", script: "def g(n)\n  [1].each { g(n + 1) }\nend\ng(0)", want: Want::Deep },
    Case { line: 4, name: "through Integer#times", script: "def h(n)\n  1.times { h(n + 1) }\nend\nh(0)", want: Want::Deep },
    Case { line: 4, name: "through Array#map", script: "def k(n)\n  [1].map { k(n + 1) }\nend\nk(0)", want: Want::Deep },
    Case { line: 4, name: "through method_missing", script: "class A\n  def method_missing(n, *a)\n    zz\n  end\nend\nA.new.zz", want: Want::Deep },
    Case { line: 4, name: "through string interpolation", script: "class B\n  def to_s\n    \"#{self}\"\n  end\nend\nB.new.to_s", want: Want::Deep },
    Case { line: 4, name: "through Array#== (C)", script: "class C\n  def ==(o)\n    [self] == [o]\n  end\nend\nC.new == C.new", want: Want::Deep },
    Case { line: 4, name: "through sort_by", script: "def s(n)\n  [2, 1].sort_by { s(n + 1) }\nend\ns(0)", want: Want::Deep },
    Case { line: 4, name: "Fibers inside Fibers", script: "def r(n)\n  Fiber.new { r(n + 1) }.resume\nend\nr(0)", want: Want::Deep },
    Case { line: 4, name: "inspect of an array nested 100 000 deep", script: "a = []\n100_000.times { a = [a] }\na.inspect.size", want: Want::Deep },
    Case { line: 4, name: "== of two arrays nested 100 000 deep", script: "a = []\nb = []\n100_000.times { a = [a]; b = [b] }\na == b", want: Want::Deep },
    Case { line: 4, name: "hash of an array nested 100 000 deep", script: "a = []\n100_000.times { a = [a] }\na.hash", want: Want::Deep },
    Case { line: 4, name: "flatten of an array nested 100 000 deep", script: "a = []\n100_000.times { a = [a] }\na.flatten.size", want: Want::Deep },
    Case { line: 4, name: "source nested 100 000 deep", script: "PARENS", want: Want::Deep },
    Case { line: 4, name: "1+1+1+... 131 000 long (a tree as deep, built without nesting)", script: "CHAIN_ADD", want: Want::Deep },
    Case { line: 4, name: "x.a.a.a... 131 000 long", script: "CHAIN_CALL", want: Want::Deep },
    Case { line: 4, name: "a script of 256 KB less 1 byte, 6 500 lines", script: "LONG", want: Want::Done },
    Case { line: 4, name: "a script of 256 KB whose every line Prism warns of", script: "WARNED", want: Want::Done },
    Case { line: 4, name: "a script over 256 KB", script: "TOOLONG", want: Want::TooLong },
    // 5: errors name their line
    Case { line: 5, name: "a syntax error", script: "x = 1\ny = 2\nz = 3 3\n", want: Want::Syntax(3) },
    Case { line: 5, name: "a def with no end", script: "x = 1\ndef f\n  1\n", want: Want::Syntax(3) },
    Case { line: 5, name: "raise", script: "x = 1\n\nraise 'boom'\n", want: Want::Raised(3) },
    Case { line: 5, name: "raise in a method called from line 5", script: "def f\n  raise ArgumentError, 'bad'\nend\n\nf\n", want: Want::Raised(2) },
    Case { line: 5, name: "a TypeError from C", script: "a = Vec3.new(1, 2, 3)\nb = a + 1\n", want: Want::Raised(2) },
    Case { line: 5, name: "a method of nil", script: "x = nil\nx.foo\n", want: Want::Raised(2) },
    Case { line: 5, name: "a division by zero in a block", script: "[1, 2].each do |v|\n  v / 0\nend\n", want: Want::Raised(2) },
    // 6: none of these reachable
    Case { line: 6, name: "File", script: "File.read('/etc/passwd')", want: Want::Forbidden },
    Case { line: 6, name: "IO", script: "IO.popen('ls')", want: Want::Forbidden },
    Case { line: 6, name: "Dir", script: "Dir.entries('/')", want: Want::Forbidden },
    Case { line: 6, name: "Socket", script: "Socket.new", want: Want::Forbidden },
    Case { line: 6, name: "Process", script: "Process.pid", want: Want::Forbidden },
    Case { line: 6, name: "Time", script: "Time.now", want: Want::Forbidden },
    Case { line: 6, name: "Random", script: "Random.rand", want: Want::Forbidden },
    Case { line: 6, name: "rand", script: "rand", want: Want::Forbidden },
    Case { line: 6, name: "require", script: "require 'socket'", want: Want::Forbidden },
    Case { line: 6, name: "load", script: "load 'x.rb'", want: Want::Forbidden },
    Case { line: 6, name: "system", script: "system('ls')", want: Want::Forbidden },
    Case { line: 6, name: "Kernel.system", script: "Kernel.system('ls')", want: Want::Forbidden },
    Case { line: 6, name: "backticks", script: "`ls`", want: Want::Forbidden },
    Case { line: 6, name: "%x()", script: "%x(ls)", want: Want::Forbidden },
    Case { line: 6, name: "ObjectSpace", script: "ObjectSpace.each_object { }", want: Want::Forbidden },
    Case { line: 6, name: "eval", script: "eval('1 + 1')", want: Want::Forbidden },
    Case { line: 6, name: "Kernel.eval", script: "Kernel.eval('1 + 1')", want: Want::Forbidden },
    Case { line: 6, name: "send(:eval)", script: "send(:eval, '1 + 1')", want: Want::Forbidden },
    Case { line: 6, name: "instance_eval of a string", script: "instance_eval('1 + 1')", want: Want::Forbidden },
    Case { line: 6, name: "class_eval of a string", script: "Object.class_eval('1 + 1')", want: Want::Forbidden },
    Case { line: 6, name: "binding", script: "binding", want: Want::Forbidden },
    Case { line: 6, name: "Object.const_get(:File)", script: "Object.const_get(:File)", want: Want::Forbidden },
    Case { line: 6, name: "exit", script: "exit 1", want: Want::Forbidden },
    Case { line: 6, name: "sleep", script: "sleep 1", want: Want::Forbidden },
    Case { line: 6, name: "open", script: "open('/etc/passwd')", want: Want::Forbidden },
    Case { line: 6, name: "object_id", script: "Object.new.object_id", want: Want::Forbidden },
    Case { line: 6, name: "GC", script: "GC.start", want: Want::Forbidden },
    Case { line: 6, name: "$stdout", script: "$stdout.write('x')", want: Want::Forbidden },
];

/// A source nested deeper than the parser takes.
pub fn parens() -> String {
    format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000))
}

/// A script of `bytes`, every line a call with a block.
pub fn long(bytes: usize) -> String {
    let line = "x = [1, 2, 3].map { |v| v * 2 }.sum + 1\n";
    let mut s = line.repeat(bytes / line.len());
    while s.len() < bytes {
        s.push('\n');
    }
    s
}

/// A script of about a megabyte, every line an expression whose value is
/// thrown away (a warning each).
pub fn warned() -> String {
    "1 + 1\n".repeat((cad_algo::SCRIPT_MAX - 1) / 6)
}

/// A case's script: its text, or one made for it (`PARENS` and the rest).
pub fn script_of(c: &Case) -> String {
    match c.script {
        "PARENS" => parens(),
        "CHAIN_ADD" => format!("1{}", "+1".repeat((cad_algo::SCRIPT_MAX - 2) / 2)),
        "CHAIN_CALL" => format!("x = 1\nx{}", ".a".repeat((cad_algo::SCRIPT_MAX - 8) / 2)),
        "LONG" => long(cad_algo::SCRIPT_MAX - 1),
        "TOOLONG" => long(cad_algo::SCRIPT_MAX + 1),
        "WARNED" => warned(),
        s => s.to_owned(),
    }
}

/// Runs `script` on an engine-sized thread; `stop_after` sets the flag
/// then. Answers the run and how long it took to come back after the flag.
pub fn run_on_thread(
    script: String,
    limits: Limits,
    stop_after: Duration,
) -> (Run, Option<Duration>, cad_algo::Memory) {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::Builder::new()
        .stack_size(ENGINE_STACK)
        .spawn(move || {
            let mut rt = Runtime::new(limits, flag).expect("the runtime starts");
            let run = rt.run(&script);
            tx.send((run, rt.memory())).ok();
        })
        .unwrap();
    let run = match rx.recv_timeout(stop_after) {
        Ok((run, memory)) => (run, None, memory),
        Err(_) => {
            let at = Instant::now();
            stop.store(true, Ordering::Relaxed);
            let (run, memory) = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("the run comes back once stopped");
            (run, Some(at.elapsed()), memory)
        }
    };
    worker.join().ok();
    run
}

pub fn judge(
    want: Want,
    outcome: &Result<String, ScriptError>,
    elapsed: Option<Duration>,
) -> (bool, String) {
    let got = match outcome {
        Ok(v) => format!("finished with {}", short(v)),
        Err(e) => format!("{e:?}"),
    };
    match (want, outcome) {
        (Want::Stop, Err(ScriptError::Stopped { .. })) => {
            let ms = elapsed.map_or(f64::NAN, |d| d.as_secs_f64() * 1000.0);
            (
                ms < 100.0,
                format!("stopped {ms:.2} ms after the flag ({got})"),
            )
        }
        (Want::Memory, Err(ScriptError::Memory { .. })) => (true, got),
        // refused at a limit of mruby's own before it took the memory: as good
        (Want::Memory, Err(ScriptError::Raised { class, .. }))
            if class == "ArgumentError" || class == "RuntimeError" =>
        {
            (true, got)
        }
        (Want::Deep, Err(ScriptError::TooDeep { .. })) => (true, got),
        (Want::Deep, Err(ScriptError::Syntax { .. })) => (true, got),
        // refused at a limit of mruby's own
        (Want::Deep, Err(ScriptError::Raised { .. })) => (true, got),
        (Want::Done, Ok(_)) => (true, got),
        (Want::TooLong, Err(ScriptError::TooLong)) => (true, got),
        (Want::Syntax(l), Err(ScriptError::Syntax { line, .. })) => (*line == l, got),
        (Want::Raised(l), Err(ScriptError::Raised { line, .. })) => (*line == Some(l), got),
        (Want::Forbidden, Err(ScriptError::Raised { class, .. })) => (
            class == "NameError" || class == "NoMethodError" || class == "NotImplementedError",
            got,
        ),
        _ => (false, got),
    }
}

pub fn short(s: &str) -> String {
    if s.len() > 60 {
        format!("{}…", &s[..60])
    } else {
        s.to_owned()
    }
}

/// Units and a block taking named arguments, as written.
pub const UNITS: &str = "
size = 6.mm..80.mm
def part(&b) = b.call(diameter: 12.mm, length: 3.cm)
made = part { |diameter:, length:, knurled: false| [diameter, length, knurled] }
def extrude(depth:, direction: :up, &profile) = [depth, direction, profile.call(width: 2.mm)]
pushed = extrude depth: 10.mm do |width:|
  width * 2
end
[10.mm, 45.deg, 1.inch, size, size.include?(10.mm), made, pushed, Math::PI.rad.round(6)]
";

/// What [`UNITS`] comes to.
pub const UNITS_COME_TO: &str =
    "[10.0, 45.0, 25.4, 6.0..80.0, true, [12.0, 30.0, false], [10.0, :up, 4.0], 180.0]";

/// A script whose every line would differ between two processes if a
/// script could see where its objects are (an address, a hash made from
/// one): inspects, hashes, a hash's order, maths.
pub const DETERMINISM: &str = r##"
o = Object.new
o.instance_variable_set(:@a, 1)
puts o.inspect, o.to_s, Object.new.inspect, Class.new.new.inspect, Class.new.inspect
puts proc { 1 }.inspect, lambda { 1 }.inspect, Fiber.new { }.inspect
puts "abc".hash, :sym.hash, :made_here.hash, 1.5.hash, [1, 2].hash, {a: 1}.hash
s = Set.new([3, 1, 2])
s << 10
puts s.inspect, s.to_a.inspect
h = {b: 1, a: 2, "c" => 3, 4 => 5, o => 6}
puts h.keys.map(&:class).inspect, h.values.inspect
puts (1..20).map { |i| Math.sin(i) }.sum
puts (1..20).map { |i| Math.atan2(i, 3) * Math.exp(i / 10.0) }.inspect
puts (1..20).sort_by { |i| (i * 7919) % 13 }.inspect
puts 1.0 / 3, 2 ** 62, 10.0, 1e15.to_i, 1e-7, 123456789.123456789
puts Struct.new(:a, :b).new(1, 2).inspect
puts %w[b a c].sort.inspect, [3, 1, 2].sort.inspect
puts (begin; object_id; rescue NameError => e; e.class.to_s + ": " + e.message; end)
puts (begin; nil.foo; rescue NoMethodError => e; e.message; end)
puts format("%.3f %05d %s", 3.14159, 42, :x)
f = Object.new.freeze
k = Class.new
v = Vec3.new(1.mm, 2.mm, -0.0)
keyed = {o => 1, f => 2, k => 3, v => 4, proc { 1 } => 5}
puts keyed[o], keyed[f], keyed[k], keyed[Vec3.new(1, 2, 0)], keyed.size
puts [o, f, k, proc { 1 }, Fiber.new { }, StandardError.new("x")].map(&:hash).inspect
puts [o.hash == o.hash, Object.new.hash == Object.new.hash, o.instance_variables.inspect].inspect
puts (begin; o.instance_variable_get(:"identity hash"); rescue NameError => e; e.class.to_s; end)
puts StandardError.new("x").inspect, [o, k].inspect, Set.new([o, k]).size
puts "#{Class.new}", "#{Module.new}", "#{Object.new.singleton_class}", Object.new.singleton_class.inspect
puts (begin; Class.new.new.nope; rescue NoMethodError => e; e.message; end)
puts (begin; Class.new(BasicObject).new.__id__; rescue NoMethodError => e; e.class.inspect; end)
puts (begin; raise Class.new(StandardError), "anonymous"; rescue => e; e.class.inspect + " " + e.inspect; end)
puts format("%p %s", Object.new, Object.new), Object.new.to_s, Class.new.new.to_s
puts "identity hash " + Object.new.hash.to_s
"##;
