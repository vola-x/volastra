/*
 * host.c - what the app's engine asks of mruby.
 *
 * Every call into mruby is made here, and Rust (src/lib.rs) sees only plain
 * numbers and strings: mruby raises by longjmp, which must never cross a Rust
 * frame, so whatever can raise runs under mrb_protect_error or inside the VM.
 *
 * A host is one mrb_state with what a script needs and nothing that reaches
 * outside it (mruby-config.rb chooses the gems; forbid() takes away what core
 * still has). It answers for:
 *
 * - memory: every allocation of mruby's is counted against the host running
 *   on this thread (budget.h), and refused past its allowance;
 * - stopping: the code fetch hook asks the engine's flag every 1024
 *   instructions; once a run is stopping (asked to, out of memory or too
 *   deep), the hook raises again before every instruction, so no rescue or
 *   ensure of the script's can run on and the run unwinds to the host;
 * - output: print, puts and p write into the host's buffer, never stdout;
 * - errors: a syntax error's line and column from the parser, a raised
 *   error's line from its backtrace;
 * - the engine's calls: __cad_call(value) writes the
 *   value as JSON, with the script's line it is called from, hands it to the
 *   engine's function and reads its answer back as a value; a refusal is
 *   raised as a RefusedError with the engine's sentence, a stop as the stop.
 */
#include "mruby.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <math.h>

#if defined(__APPLE__)
#include <malloc/malloc.h>
#define usable_size(p) malloc_size(p)
#elif defined(_WIN32)
#include <malloc.h>
#define usable_size(p) _msize(p)
#else
#include <malloc.h>
#define usable_size(p) malloc_usable_size(p)
#endif

#if defined(_MSC_VER)
#define THREAD_LOCAL __declspec(thread)
#else
#define THREAD_LOCAL _Thread_local
#endif

/* mruby's own, from mruby/internal.h, which the amalgamated header leaves
   out: read in C so a script that redefines Exception#message or #backtrace
   is not asked. */
mrb_value mrb_exc_backtrace(mrb_state *mrb, mrb_value exc);
mrb_value mrb_get_backtrace(mrb_state *mrb);
mrb_value mrb_exc_mesg_get(mrb_state *mrb, struct RException *exc);

/* How a run ended; src/lib.rs reads the same numbers. */
enum {
  OUTCOME_DONE = 0,
  OUTCOME_SYNTAX = 1,
  OUTCOME_RAISED = 2,
  OUTCOME_STOPPED = 3,
  OUTCOME_MEMORY = 4,
  OUTCOME_DEPTH = 5,
  OUTCOME_TOO_LONG = 6,
};

/* Room the host takes past a script's allowance once the script is done or
   out of memory: to raise the stop, unwind and read what the script left. */
#define HEADROOM ((size_t)4 << 20)

/* The most Fibers resumed inside one another. Each has its own call levels
   (MRB_CALL_LEVEL_MAX counts one context's), so without this a Fiber
   resuming a Fiber without end was refused by neither limit, and slowed
   with the square of its depth as each collection marked every one: ten
   thousand deep took 19 s. */
#define FIBER_DEPTH_MAX 64

/* The most a script prints; the rest is cut. */
#define OUTPUT_MAX ((size_t)1 << 20)

/* The longest script compiled. Compiling is outside the budget (run_body),
   so its memory is bounded by this instead: about 100 bytes a byte of
   source, and up to 340 where every token is an error (half a million
   unmatched parentheses), so at most about 90 MB. */
#define SCRIPT_MAX ((size_t)256 << 10)

/* The name a script's lines are known by in backtraces. */
#define SCRIPT_NAME "script"

typedef int (*cad_algo_poll)(const void *data);

struct cad_algo;
/* The engine's function for a call: the request's JSON; it answers through
   cad_algo_answer and returns one of CALL_*. */
typedef int (*cad_algo_call)(void *data, struct cad_algo *h, const char *req, size_t len);
#define CALL_ANSWERED 0
#define CALL_REFUSED 1
#define CALL_STOP 2

typedef struct cad_algo {
  mrb_state *mrb;
  size_t used, limit, peak;
  size_t baseline;  /* what the runtime itself took, before any script */
  size_t allowance; /* what a script may take past it */
  cad_algo_poll poll;
  const void *poll_data;
  unsigned steps;
  int stopping; /* 0, or the outcome the run is stopping with */
  struct mrb_context *context; /* the context the hook last ran in */
  struct RObject *stop_exc;
  struct RClass *vec3;
  mrb_int serial;  /* the last identity hash given (kernel_hash) */
  mrb_sym serial_name;
  char *out;
  size_t out_len, out_cap;
  int out_cut;
  cad_algo_call call;
  void *call_data;
  char *answer; /* the engine's last answer, malloc's */
  size_t answer_len;
  struct RClass *refused;
} cad_algo;

typedef struct cad_algo_outcome {
  int kind;
  int line;   /* in the script, from 1; 0 where not known */
  int column; /* a syntax error's, from 1; 0 where not known */
  char *class_name;
  char *message;
  char *backtrace; /* one frame a line */
  char *value;     /* the last expression's inspect, when done */
} cad_algo_outcome;

/* The host whose script runs on this thread: what allocations count to. */
static THREAD_LOCAL cad_algo *current;

/* ---- memory ------------------------------------------------------------ */

static void
count_out(cad_algo *h, size_t size)
{
  h->used = h->used > size ? h->used - size : 0;
}

void *
cad_algo_realloc(void *p, size_t size)
{
  cad_algo *h = current;
  size_t old = p ? usable_size(p) : 0;
  void *q;

  if (size == 0) {
    if (p) {
      if (h) count_out(h, old);
      free(p);
    }
    return NULL;
  }
  if (h && size > old && h->used + (size - old) > h->limit) {
    return NULL;
  }
  q = realloc(p, size);
  if (!q) return NULL;
  if (h) {
    count_out(h, old);
    h->used += usable_size(q);
    if (h->used > h->peak) h->peak = h->used;
  }
  return q;
}

void *
cad_algo_malloc(size_t size)
{
  return cad_algo_realloc(NULL, size ? size : 1);
}

void *
cad_algo_calloc(size_t count, size_t size)
{
  void *p;
  size_t total;

  if (size != 0 && count > (size_t)-1 / size) return NULL;
  total = count * size;
  p = cad_algo_malloc(total);
  if (p) memset(p, 0, total);
  return p;
}

void
cad_algo_free(void *p)
{
  cad_algo_realloc(p, 0);
}

/* ---- text the host keeps (the C library's, not the script's budget) ---- */

static char *
text_of(const char *s, size_t len)
{
  char *t = (char*)malloc(len + 1);
  if (!t) return NULL;
  memcpy(t, s, len);
  t[len] = '\0';
  return t;
}

static char *
text_of_value(mrb_state *mrb, mrb_value v)
{
  if (!mrb_string_p(v)) return NULL;
  return text_of(RSTRING_PTR(v), (size_t)RSTRING_LEN(v));
}

static void
write_out(cad_algo *h, const char *s, size_t len)
{
  if (h->out_cut) return;
  if (h->out_len + len > OUTPUT_MAX) {
    len = OUTPUT_MAX - h->out_len;
    h->out_cut = 1;
  }
  if (h->out_len + len > h->out_cap) {
    size_t cap = h->out_cap ? h->out_cap : 4096;
    char *grown;
    while (cap < h->out_len + len) cap *= 2;
    grown = (char*)realloc(h->out, cap);
    if (!grown) {
      h->out_cut = 1;
      return;
    }
    h->out = grown;
    h->out_cap = cap;
  }
  memcpy(h->out + h->out_len, s, len);
  h->out_len += len;
}

/* ---- stopping ---------------------------------------------------------- */

static void
fetch_hook(mrb_state *mrb, const struct mrb_irep *irep, const mrb_code *pc, mrb_value *regs)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  (void)irep;
  (void)pc;
  (void)regs;

  if (!h->stopping) {
    /* An exception the script is about to rescue (its handler's first
       instruction is about to read it): out of memory and too deep are not
       the script's to rescue. */
    if (mrb->exc && mrb->exc == mrb->nomem_err) {
      h->stopping = OUTCOME_MEMORY;
    }
    else if (mrb->exc && mrb->exc == mrb->stack_err) {
      h->stopping = OUTCOME_DEPTH;
    }
    else if ((++h->steps & 1023u) == 0 && h->poll && h->poll(h->poll_data)) {
      h->stopping = OUTCOME_STOPPED;
    }
    else if (mrb->c != h->context) {
      /* a Fiber resumed or returned: how deep it is, counted once a switch */
      const struct mrb_context *c;
      int depth = 0;
      h->context = mrb->c;
      for (c = mrb->c; c && depth <= FIBER_DEPTH_MAX; c = c->prev) depth++;
      if (depth > FIBER_DEPTH_MAX) h->stopping = OUTCOME_DEPTH;
    }
    if (!h->stopping) return;
    /* room to raise the stop and unwind */
    if (h->stopping == OUTCOME_MEMORY) h->limit = h->used + HEADROOM;
  }
  /* The VM finds a handler by a pc already past the instruction that
     raised (catch_handler_find's `pc > begin && pc <= end`), and the hook is
     called before the instruction is decoded, with pc at its start. Raised
     from there at a handler's first instruction, pc is the protected
     range's end, so the handler would be found again, forever: an ensure
     that follows its body directly looped. Pointing pc into the
     instruction makes it raise as the instruction itself would. */
  mrb->c->ci->pc = pc + 1;
  mrb_exc_raise(mrb, mrb_obj_value(h->stop_exc));
}

/* ---- the script's own functions ---------------------------------------- */

/* print, puts and p, as Kernel's, into the host's buffer */
static mrb_value
kernel_write(mrb_state *mrb, mrb_value self)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  const char *s;
  mrb_int len;
  (void)self;

  mrb_get_args(mrb, "s", &s, &len);
  write_out(h, s, (size_t)len);
  return mrb_nil_value();
}

/* Vec3: three numbers inline in the object (an inline struct, no
   allocation of its own), the type points and directions will be. */
static double *
vec3_data(mrb_state *mrb, mrb_value v)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  if (!mrb_istruct_p(v) || !mrb_obj_is_kind_of(mrb, v, h->vec3)) {
    mrb_raisef(mrb, E_TYPE_ERROR, "%!v is not a Vec3", v);
  }
  return (double*)mrb_istruct_ptr(v);
}

static mrb_value
vec3_new(mrb_state *mrb, double x, double y, double z)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  struct RBasic *o = mrb_obj_alloc(mrb, MRB_TT_ISTRUCT, h->vec3);
  mrb_value v = mrb_obj_value(o);
  double *d = (double*)mrb_istruct_ptr(v);
  d[0] = x;
  d[1] = y;
  d[2] = z;
  return v;
}

static mrb_value
vec3_initialize(mrb_state *mrb, mrb_value self)
{
  mrb_float x, y, z;
  double *d;

  mrb_get_args(mrb, "fff", &x, &y, &z);
  d = vec3_data(mrb, self);
  d[0] = x;
  d[1] = y;
  d[2] = z;
  return self;
}

static mrb_value
vec3_x(mrb_state *mrb, mrb_value self)
{
  return mrb_float_value(mrb, vec3_data(mrb, self)[0]);
}

static mrb_value
vec3_y(mrb_state *mrb, mrb_value self)
{
  return mrb_float_value(mrb, vec3_data(mrb, self)[1]);
}

static mrb_value
vec3_z(mrb_state *mrb, mrb_value self)
{
  return mrb_float_value(mrb, vec3_data(mrb, self)[2]);
}

static mrb_value
vec3_add(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  double *b = vec3_data(mrb, mrb_get_arg1(mrb));
  return vec3_new(mrb, a[0] + b[0], a[1] + b[1], a[2] + b[2]);
}

static mrb_value
vec3_sub(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  double *b = vec3_data(mrb, mrb_get_arg1(mrb));
  return vec3_new(mrb, a[0] - b[0], a[1] - b[1], a[2] - b[2]);
}

/* a Vec3 times a number */
static mrb_value
vec3_mul(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  mrb_float k;

  mrb_get_args(mrb, "f", &k);
  return vec3_new(mrb, a[0] * k, a[1] * k, a[2] * k);
}

static mrb_value
vec3_neg(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  return vec3_new(mrb, -a[0], -a[1], -a[2]);
}

static mrb_value
vec3_dot(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  double *b = vec3_data(mrb, mrb_get_arg1(mrb));
  return mrb_float_value(mrb, a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
}

static mrb_value
vec3_cross(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  double *b = vec3_data(mrb, mrb_get_arg1(mrb));
  return vec3_new(mrb, a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
                  a[0] * b[1] - a[1] * b[0]);
}

static mrb_value
vec3_eq(mrb_state *mrb, mrb_value self)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  mrb_value other = mrb_get_arg1(mrb);
  double *a = vec3_data(mrb, self);
  double *b;

  if (!mrb_istruct_p(other) || !mrb_obj_is_kind_of(mrb, other, h->vec3)) {
    return mrb_false_value();
  }
  b = (double*)mrb_istruct_ptr(other);
  return mrb_bool_value(a[0] == b[0] && a[1] == b[1] && a[2] == b[2]);
}

static mrb_value
vec3_to_a(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  mrb_value v[3];

  v[0] = mrb_float_value(mrb, a[0]);
  v[1] = mrb_float_value(mrb, a[1]);
  v[2] = mrb_float_value(mrb, a[2]);
  return mrb_ary_new_from_values(mrb, 3, v);
}

/* Vec3 is a value, so as a Hash key it is one by its value, as a Float is:
   eql? as ==, and a hash of its coordinates, -0.0 taken as 0.0. */
static mrb_value
vec3_hash(mrb_state *mrb, mrb_value self)
{
  double *a = vec3_data(mrb, self);
  uint64_t hash = 14695981039346656037ull;
  int i;

  for (i = 0; i < 3; i++) {
    double d = a[i] == 0.0 ? 0.0 : a[i];
    uint64_t bits;
    memcpy(&bits, &d, sizeof bits);
    hash = (hash ^ bits) * 1099511628211ull;
  }
  return mrb_int_value(mrb, (mrb_int)(hash >> 2));
}

/* mruby's own (src/variable.c), not in its public header: sets an instance
   variable whether or not the object is frozen. */
void mrb_obj_iv_set_force(mrb_state *mrb, struct RObject *obj, mrb_sym sym, mrb_value v);

/* An object's identity hash. mruby's is the object's address, which differs
   from one process to the next, so a script printing it, or making anything
   of it, gave other output each time. An object that can hold instance
   variables is given the next number the first time it is asked, kept in
   one whose name no script can write (no @, so neither instance_variables
   nor instance_variable_get reaches it); any other (a Proc, a Fiber) hashes
   to its type, which Hash's eql? still tells apart. Immediates
   (nil, true, false, symbols) are hashed by their value, as mruby does. */
static mrb_value
kernel_hash(mrb_state *mrb, mrb_value self)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  struct RObject *o;
  mrb_value serial;

  if (mrb_immediate_p(self)) return mrb_int_value(mrb, mrb_obj_id(self));
  switch (mrb_type(self)) {
  case MRB_TT_OBJECT:
  case MRB_TT_CLASS:
  case MRB_TT_MODULE:
  case MRB_TT_SCLASS:
  case MRB_TT_HASH:
  case MRB_TT_CDATA:
  case MRB_TT_EXCEPTION:
    o = mrb_obj_ptr(self);
    serial = mrb_obj_iv_get(mrb, o, h->serial_name);
    if (!mrb_integer_p(serial)) {
      serial = mrb_int_value(mrb, ++h->serial);
      /* a frozen object is hashed too */
      mrb_obj_iv_set_force(mrb, o, h->serial_name, serial);
    }
    return serial;
  default:
    return mrb_int_value(mrb, (mrb_int)mrb_type(self));
  }
}

/* ---- the prelude ------------------------------------------------------- */

/* Written in the script's own language: printing through the host, and
   the units (a length is millimetres and an angle degrees, as everywhere in
   the app). No inspect writes an address: mruby's C does not
   (mruby-patches/0004). */
static const char PRELUDE[] =
  "module Kernel\n"
  "  def print(*args)\n"
  "    args.each { |a| __cad_write(a.to_s) }\n"
  "    nil\n"
  "  end\n"
  "  def puts(*args)\n"
  "    __cad_write(\"\\n\") if args.empty?\n"
  "    args.each do |a|\n"
  "      if a.is_a?(Array)\n"
  "        a.each { |e| puts(e) }\n"
  "      else\n"
  "        s = a.nil? ? '' : a.to_s\n"
  "        __cad_write(s.end_with?(\"\\n\") ? s : s + \"\\n\")\n"
  "      end\n"
  "    end\n"
  "    nil\n"
  "  end\n"
  "  def p(*args)\n"
  "    args.each { |a| __cad_write(a.inspect + \"\\n\") }\n"
  "    args.size <= 1 ? args.first : args\n"
  "  end\n"
  "end\n"

  "class Numeric\n"
  "  def mm; to_f; end\n"
  "  def cm; to_f * 10.0; end\n"
  "  def m; to_f * 1000.0; end\n"
  "  def inch; to_f * 25.4; end\n"
  "  def deg; to_f; end\n"
  "  def rad; to_f * (180.0 / Math::PI); end\n"
  "end\n"

  "class Vec3\n"
  "  def to_s; \"Vec3(#{x}, #{y}, #{z})\"; end\n"
  "  def inspect; to_s; end\n"
  "  def length; Math.sqrt(dot(self)); end\n"
  "end\n";

/* ---- what is taken away ------------------------------------------------ */

/* What core mruby has that reaches outside a script or differs from one
   process to the next; the gems that would add more are not built
   (mruby-config.rb). */
static const char *const FORBIDDEN_METHODS[] = {
  "`", "exit", "exit!", "abort", "system", "spawn", "exec", "fork", "sleep",
  "rand", "srand", "gets", "open", "require", "require_relative", "load",
  "eval", "binding", "object_id", "__id__", "printf", "warn",
  NULL,
};

static const char *const FORBIDDEN_CONSTANTS[] = {
  "GC", "ObjectSpace", "File", "IO", "Dir", "Socket", "Process", "Time",
  "Random", "ENV", "STDIN", "STDOUT", "STDERR", "ARGV", "RUBY_ENGINE_VERSION",
  /* the computer it runs on: a script gives the same on every one */
  "MRUBY_PLATFORM",
  NULL,
};

struct forbid_args {
  struct RClass *target;
  const char *name;
};

/* Raises NameError where there is no such method, which forbid() lets go. */
static mrb_value
forbid_method(mrb_state *mrb, void *ud)
{
  struct forbid_args *a = (struct forbid_args*)ud;
  mrb_undef_method_id(mrb, a->target, mrb_intern_cstr(mrb, a->name));
  return mrb_nil_value();
}

static mrb_value
forbid_constant(mrb_state *mrb, void *ud)
{
  struct forbid_args *a = (struct forbid_args*)ud;
  mrb_sym s = mrb_intern_cstr(mrb, a->name);
  if (mrb_const_defined_at(mrb, mrb_obj_value(mrb->object_class), s)) {
    mrb_const_remove(mrb, mrb_obj_value(mrb->object_class), s);
  }
  return mrb_nil_value();
}

static void
forbid(mrb_state *mrb)
{
  struct RClass *where[4];
  struct forbid_args a;
  mrb_bool failed;
  const char *const *n;
  int i;

  /* Kernel's methods, called as `exit` and as `Kernel.exit`, and
     BasicObject's (__id__), for a class made from it alone */
  where[0] = mrb->kernel_module;
  where[1] = mrb_class_ptr(mrb_singleton_class(mrb, mrb_obj_value(mrb->kernel_module)));
  where[2] = mrb->object_class;
  where[3] = mrb_class_get(mrb, "BasicObject");
  for (n = FORBIDDEN_METHODS; *n; n++) {
    a.name = *n;
    for (i = 0; i < 4; i++) {
      a.target = where[i];
      mrb_protect_error(mrb, forbid_method, &a, &failed);
    }
  }
  for (n = FORBIDDEN_CONSTANTS; *n; n++) {
    a.name = *n;
    mrb_protect_error(mrb, forbid_constant, &a, &failed);
  }
  mrb->exc = NULL;
}

/* ---- the engine's calls ------------------------------------------------ */

static void
put_text(mrb_state *mrb, mrb_value buf, const char *s, mrb_int n)
{
  static const char hex[] = "0123456789abcdef";
  mrb_int i, run = 0;
  mrb_str_cat_lit(mrb, buf, "\"");
  for (i = 0; i < n; i++) {
    unsigned char c = (unsigned char)s[i];
    if (c == '"' || c == '\\' || c < 0x20) {
      char esc[6] = {'\\', 'u', '0', '0', hex[c >> 4], hex[c & 15]};
      mrb_str_cat(mrb, buf, s + run, i - run);
      if (c == '"' || c == '\\') { esc[1] = (char)c; mrb_str_cat(mrb, buf, esc, 2); }
      else mrb_str_cat(mrb, buf, esc, 6);
      run = i + 1;
    }
  }
  mrb_str_cat(mrb, buf, s + run, n - run);
  mrb_str_cat_lit(mrb, buf, "\"");
}

/* A value as JSON: nil, true and false, numbers (a Float exactly, finite),
   strings and symbols, arrays, hashes keyed by strings or symbols, a Vec3 as
   three numbers. Anything else is refused: the engine reads data only. */
static void
put_value(mrb_state *mrb, mrb_value buf, mrb_value v, int depth)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  char num[40];
  if (depth > 64) mrb_raise(mrb, E_ARGUMENT_ERROR, "the call is nested too deep");
  if (mrb_nil_p(v)) { mrb_str_cat_lit(mrb, buf, "null"); return; }
  if (mrb_false_p(v)) { mrb_str_cat_lit(mrb, buf, "false"); return; }
  if (mrb_true_p(v)) { mrb_str_cat_lit(mrb, buf, "true"); return; }
  if (mrb_integer_p(v)) {
    snprintf(num, sizeof num, "%lld", (long long)mrb_integer(v));
    mrb_str_cat_cstr(mrb, buf, num);
    return;
  }
  if (mrb_float_p(v)) {
    double f = mrb_float(v);
    if (!isfinite(f)) mrb_raise(mrb, E_RANGE_ERROR, "the engine takes finite numbers only");
    snprintf(num, sizeof num, "%.17g", f);
    mrb_str_cat_cstr(mrb, buf, num);
    return;
  }
  if (mrb_string_p(v)) { put_text(mrb, buf, RSTRING_PTR(v), RSTRING_LEN(v)); return; }
  if (mrb_symbol_p(v)) {
    mrb_int n;
    const char *s = mrb_sym_name_len(mrb, mrb_symbol(v), &n);
    put_text(mrb, buf, s, n);
    return;
  }
  if (mrb_array_p(v)) {
    mrb_int i;
    mrb_str_cat_lit(mrb, buf, "[");
    for (i = 0; i < RARRAY_LEN(v); i++) {
      if (i) mrb_str_cat_lit(mrb, buf, ",");
      put_value(mrb, buf, mrb_ary_ref(mrb, v, i), depth + 1);
    }
    mrb_str_cat_lit(mrb, buf, "]");
    return;
  }
  if (mrb_hash_p(v)) {
    mrb_value keys = mrb_hash_keys(mrb, v);
    mrb_int i;
    mrb_str_cat_lit(mrb, buf, "{");
    for (i = 0; i < RARRAY_LEN(keys); i++) {
      mrb_value k = mrb_ary_ref(mrb, keys, i);
      if (!mrb_string_p(k) && !mrb_symbol_p(k)) {
        mrb_raise(mrb, E_TYPE_ERROR, "the engine takes a hash keyed by names only");
      }
      if (i) mrb_str_cat_lit(mrb, buf, ",");
      put_value(mrb, buf, k, depth + 1);
      mrb_str_cat_lit(mrb, buf, ":");
      put_value(mrb, buf, mrb_hash_get(mrb, v, k), depth + 1);
    }
    mrb_str_cat_lit(mrb, buf, "}");
    return;
  }
  if (mrb_obj_is_kind_of(mrb, v, h->vec3)) {
    double *d = vec3_data(mrb, v);
    snprintf(num, sizeof num, "[%.17g,", d[0]);
    mrb_str_cat_cstr(mrb, buf, num);
    snprintf(num, sizeof num, "%.17g,", d[1]);
    mrb_str_cat_cstr(mrb, buf, num);
    snprintf(num, sizeof num, "%.17g]", d[2]);
    mrb_str_cat_cstr(mrb, buf, num);
    return;
  }
  mrb_raisef(mrb, E_TYPE_ERROR, "the engine does not take a %C", mrb_obj_class(mrb, v));
}

/* The engine's answer read back: JSON as serde_json writes it. */
struct reader { const char *p, *end; };

static void
skip_space(struct reader *r)
{
  while (r->p < r->end && (*r->p == ' ' || *r->p == '\n' || *r->p == '\r' || *r->p == '\t')) r->p++;
}

static void
unreadable(mrb_state *mrb)
{
  mrb_raise(mrb, E_RUNTIME_ERROR, "the engine's answer could not be read");
}

static unsigned
hex4(mrb_state *mrb, struct reader *r)
{
  unsigned u = 0;
  int i;
  if (r->end - r->p < 4) unreadable(mrb);
  for (i = 0; i < 4; i++) {
    char c = *r->p++;
    u <<= 4;
    if (c >= '0' && c <= '9') u |= (unsigned)(c - '0');
    else if (c >= 'a' && c <= 'f') u |= (unsigned)(c - 'a' + 10);
    else if (c >= 'A' && c <= 'F') u |= (unsigned)(c - 'A' + 10);
    else unreadable(mrb);
  }
  return u;
}

static mrb_value
read_text(mrb_state *mrb, struct reader *r)
{
  mrb_value s = mrb_str_new(mrb, NULL, 0);
  const char *run;
  r->p++; /* the opening quote */
  run = r->p;
  while (r->p < r->end && *r->p != '"') {
    if (*r->p == '\\') {
      char out[4];
      int n = 1;
      unsigned u;
      mrb_str_cat(mrb, s, run, r->p - run);
      r->p++;
      if (r->p >= r->end) unreadable(mrb);
      switch (*r->p++) {
      case '"': out[0] = '"'; break;
      case '\\': out[0] = '\\'; break;
      case '/': out[0] = '/'; break;
      case 'b': out[0] = '\b'; break;
      case 'f': out[0] = '\f'; break;
      case 'n': out[0] = '\n'; break;
      case 'r': out[0] = '\r'; break;
      case 't': out[0] = '\t'; break;
      case 'u':
        u = hex4(mrb, r);
        if (u >= 0xD800 && u < 0xDC00 && r->end - r->p >= 6 && r->p[0] == '\\' && r->p[1] == 'u') {
          unsigned lo;
          r->p += 2;
          lo = hex4(mrb, r);
          u = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
        }
        if (u < 0x80) { out[0] = (char)u; }
        else if (u < 0x800) { out[0] = (char)(0xC0 | (u >> 6)); out[1] = (char)(0x80 | (u & 63)); n = 2; }
        else if (u < 0x10000) { out[0] = (char)(0xE0 | (u >> 12)); out[1] = (char)(0x80 | ((u >> 6) & 63)); out[2] = (char)(0x80 | (u & 63)); n = 3; }
        else { out[0] = (char)(0xF0 | (u >> 18)); out[1] = (char)(0x80 | ((u >> 12) & 63)); out[2] = (char)(0x80 | ((u >> 6) & 63)); out[3] = (char)(0x80 | (u & 63)); n = 4; }
        break;
      default: unreadable(mrb);
      }
      mrb_str_cat(mrb, s, out, n);
      run = r->p;
    }
    else r->p++;
  }
  if (r->p >= r->end) unreadable(mrb);
  mrb_str_cat(mrb, s, run, r->p - run);
  r->p++; /* the closing quote */
  return s;
}

static mrb_value
read_value_of(mrb_state *mrb, struct reader *r, int depth)
{
  if (depth > 64) unreadable(mrb);
  skip_space(r);
  if (r->p >= r->end) unreadable(mrb);
  switch (*r->p) {
  case '{': {
    mrb_value hash = mrb_hash_new(mrb);
    r->p++;
    skip_space(r);
    if (r->p < r->end && *r->p == '}') { r->p++; return hash; }
    for (;;) {
      int ai = mrb_gc_arena_save(mrb);
      mrb_value k, v;
      skip_space(r);
      if (r->p >= r->end || *r->p != '"') unreadable(mrb);
      k = read_text(mrb, r);
      skip_space(r);
      if (r->p >= r->end || *r->p != ':') unreadable(mrb);
      r->p++;
      v = read_value_of(mrb, r, depth + 1);
      mrb_hash_set(mrb, hash, k, v);
      mrb_gc_arena_restore(mrb, ai);
      skip_space(r);
      if (r->p < r->end && *r->p == ',') { r->p++; continue; }
      if (r->p < r->end && *r->p == '}') { r->p++; return hash; }
      unreadable(mrb);
    }
  }
  case '[': {
    mrb_value ary = mrb_ary_new(mrb);
    r->p++;
    skip_space(r);
    if (r->p < r->end && *r->p == ']') { r->p++; return ary; }
    for (;;) {
      int ai = mrb_gc_arena_save(mrb);
      mrb_ary_push(mrb, ary, read_value_of(mrb, r, depth + 1));
      mrb_gc_arena_restore(mrb, ai);
      skip_space(r);
      if (r->p < r->end && *r->p == ',') { r->p++; continue; }
      if (r->p < r->end && *r->p == ']') { r->p++; return ary; }
      unreadable(mrb);
    }
  }
  case '"': return read_text(mrb, r);
  case 't': if (r->end - r->p >= 4 && !memcmp(r->p, "true", 4)) { r->p += 4; return mrb_true_value(); } break;
  case 'f': if (r->end - r->p >= 5 && !memcmp(r->p, "false", 5)) { r->p += 5; return mrb_false_value(); } break;
  case 'n': if (r->end - r->p >= 4 && !memcmp(r->p, "null", 4)) { r->p += 4; return mrb_nil_value(); } break;
  default: {
    char num[64];
    size_t n = 0;
    int real = 0;
    while (r->p < r->end && n < sizeof num - 1 && strchr("+-0123456789.eE", *r->p)) {
      if (*r->p == '.' || *r->p == 'e' || *r->p == 'E') real = 1;
      num[n++] = *r->p++;
    }
    num[n] = '\0';
    if (!n) break;
    if (real) return mrb_float_value(mrb, strtod(num, NULL));
    return mrb_int_value(mrb, (mrb_int)strtoll(num, NULL, 10));
  }
  }
  unreadable(mrb);
  return mrb_nil_value();
}

static int line_of_frame(const char *frame, size_t len);

/* __cad_call(value): the engine's answer to it, as a value. */
static mrb_value
kernel_call(mrb_state *mrb, mrb_value self)
{
  cad_algo *h = (cad_algo*)mrb->ud;
  mrb_value req, buf, bt, answer;
  struct reader r;
  int line = 0, status;
  char num[24];
  (void)self;

  mrb_get_args(mrb, "o", &req);
  if (!h->call) mrb_raise(mrb, E_RUNTIME_ERROR, "this script runs without an engine");
  /* the script's own line it is called from, past the functions' */
  bt = mrb_get_backtrace(mrb);
  if (mrb_array_p(bt)) {
    mrb_int i;
    for (i = 0; i < RARRAY_LEN(bt) && !line; i++) {
      mrb_value f = mrb_ary_ref(mrb, bt, i);
      if (mrb_string_p(f)) line = line_of_frame(RSTRING_PTR(f), (size_t)RSTRING_LEN(f));
    }
  }
  buf = mrb_str_new_capa(mrb, 256);
  snprintf(num, sizeof num, "{\"line\":%d,\"call\":", line);
  mrb_str_cat_cstr(mrb, buf, num);
  put_value(mrb, buf, req, 0);
  mrb_str_cat_lit(mrb, buf, "}");

  free(h->answer);
  h->answer = NULL;
  h->answer_len = 0;
  status = h->call(h->call_data, h, RSTRING_PTR(buf), (size_t)RSTRING_LEN(buf));
  if (status == CALL_STOP) {
    /* the engine was stopped inside the call: the run stops, as at any
       instruction, and no rescue of the script's holds it */
    h->stopping = OUTCOME_STOPPED;
    mrb_exc_raise(mrb, mrb_obj_value(h->stop_exc));
  }
  answer = mrb_str_new(mrb, h->answer ? h->answer : "", (mrb_int)h->answer_len);
  free(h->answer);
  h->answer = NULL;
  h->answer_len = 0;
  if (status == CALL_REFUSED) {
    mrb_exc_raise(mrb, mrb_exc_new_str(mrb, h->refused, answer));
  }
  r.p = RSTRING_PTR(answer);
  r.end = r.p + RSTRING_LEN(answer);
  return read_value_of(mrb, &r, 0);
}

/* The engine's answer to the call in flight, copied. */
void
cad_algo_answer(cad_algo *h, const char *s, size_t len)
{
  free(h->answer);
  h->answer = (char*)malloc(len ? len : 1);
  h->answer_len = h->answer ? len : 0;
  if (h->answer && len) memcpy(h->answer, s, len);
}

/* Where the script's calls go; none: a call raises. */
void
cad_algo_set_call(cad_algo *h, cad_algo_call call, void *data)
{
  h->call = call;
  h->call_data = data;
}

/* ---- opening and closing ----------------------------------------------- */

static mrb_value
define_all(mrb_state *mrb, void *ud)
{
  cad_algo *h = (cad_algo*)ud;
  struct RClass *vec3;
  struct RClass *stop;
  mrb_value prelude;

  mrb_define_method(mrb, mrb->kernel_module, "__cad_write", kernel_write, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, mrb->kernel_module, "__cad_call", kernel_call, MRB_ARGS_REQ(1));
  /* what a call the engine refuses raises, with the engine's sentence */
  h->refused = mrb_define_class(mrb, "RefusedError", E_STANDARD_ERROR);
  mrb_gc_register(mrb, mrb_obj_value(h->refused));

  vec3 = mrb_define_class(mrb, "Vec3", mrb->object_class);
  MRB_SET_INSTANCE_TT(vec3, MRB_TT_ISTRUCT);
  h->vec3 = vec3;
  /* kept from the collector whatever a script does with the constant */
  mrb_gc_register(mrb, mrb_obj_value(vec3));
  mrb_define_method(mrb, vec3, "initialize", vec3_initialize, MRB_ARGS_REQ(3));
  mrb_define_method(mrb, vec3, "x", vec3_x, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "y", vec3_y, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "z", vec3_z, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "+", vec3_add, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "-", vec3_sub, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "*", vec3_mul, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "-@", vec3_neg, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "dot", vec3_dot, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "cross", vec3_cross, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "==", vec3_eq, MRB_ARGS_REQ(1));
  mrb_define_method(mrb, vec3, "to_a", vec3_to_a, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "hash", vec3_hash, MRB_ARGS_NONE());
  mrb_define_method(mrb, vec3, "eql?", vec3_eq, MRB_ARGS_REQ(1));

  h->serial_name = mrb_intern_lit(mrb, "identity hash");
  mrb_define_method(mrb, mrb->kernel_module, "hash", kernel_hash, MRB_ARGS_NONE());
  /* mruby's Proc#hash is made of its code's and its variables' addresses */
  mrb_define_method(mrb, mrb->proc_class, "hash", kernel_hash, MRB_ARGS_NONE());

  /* The stop: of a class no script can name, made once, so raising it
     takes no memory. */
  stop = mrb_class_new(mrb, E_EXCEPTION);
  h->stop_exc = mrb_obj_ptr(mrb_exc_new_lit(mrb, stop, "stopped"));
  mrb_gc_register(mrb, mrb_obj_value(h->stop_exc));

  {
    mrb_ccontext *cxt = mrb_ccontext_new(mrb);
    mrb_ccontext_filename(mrb, cxt, "prelude");
    cxt->capture_errors = TRUE;
    prelude = mrb_load_string_cxt(mrb, PRELUDE, cxt);
    mrb_ccontext_free(mrb, cxt);
  }
  (void)prelude;
  if (mrb->exc) {
    /* the prelude is ours: a fault in it is a bug of the host */
    return mrb_obj_value(mrb->exc);
  }
  forbid(mrb);
  return mrb_true_value();
}

void cad_algo_close(cad_algo *h);

cad_algo *
cad_algo_open(size_t allowance, cad_algo_poll poll, const void *poll_data)
{
  cad_algo *h = (cad_algo*)calloc(1, sizeof(cad_algo));
  cad_algo *was = current;
  mrb_bool failed = FALSE;
  mrb_value done;

  if (!h) return NULL;
  h->limit = (size_t)-1;
  h->allowance = allowance;
  h->poll = poll;
  h->poll_data = poll_data;
  current = h;
  h->mrb = mrb_open();
  if (MRB_OPEN_FAILURE(h->mrb)) {
    current = was;
    if (h->mrb) mrb_close(h->mrb);
    free(h);
    return NULL;
  }
  h->mrb->ud = h;
  h->mrb->code_fetch_hook = fetch_hook;
  done = mrb_protect_error(h->mrb, define_all, h, &failed);
  if (failed || !mrb_true_p(done)) {
    current = was;
    cad_algo_close(h);
    return NULL;
  }
  mrb_full_gc(h->mrb);
  h->baseline = h->used;
  current = was;
  return h;
}

void
cad_algo_close(cad_algo *h)
{
  cad_algo *was = current;
  if (!h) return;
  current = h;
  mrb_close(h->mrb);
  current = was;
  free(h->out);
  free(h->answer);
  free(h);
}

/* ---- running ----------------------------------------------------------- */

struct run_args {
  const char *src;
  size_t len;
  mrb_ccontext *cxt;
  cad_algo_outcome *out;
};

static mrb_value
run_body(mrb_state *mrb, void *ud)
{
  struct run_args *a = (struct run_args*)ud;
  cad_algo *h = (cad_algo*)mrb->ud;
  struct mrb_parser_state *p;
  struct RProc *proc;
  mrb_value compiled;

  /* Compiled outside the budget: Prism aborts the process when an
     allocation fails (pm_node_alloc), and mruby's code generator does not
     look at what libc's allocator answers. What compiling takes grows with
     the source, which SCRIPT_MAX bounds. */
  h->limit = (size_t)-1;
  p = mrb_parse_nstring(mrb, a->src, a->len, a->cxt);
  if (!p) return mrb_undef_value();
  if (p->nerr > 0) {
    const char *m = p->error_buffer[0].message ? p->error_buffer[0].message : "syntax error";
    a->out->kind = OUTCOME_SYNTAX;
    a->out->line = p->error_buffer[0].lineno;
    a->out->column = p->error_buffer[0].column + 1;
    a->out->message = text_of(m, strlen(m));
    mrb_parser_free(p);
    return mrb_undef_value();
  }
  a->cxt->no_exec = TRUE;
  compiled = mrb_load_exec(mrb, p, a->cxt);
  if (!mrb_proc_p(compiled)) return mrb_undef_value();

  /* run as mrb_load_exec would have, inside the budget */
  h->limit = h->baseline + h->allowance;
  proc = mrb_proc_ptr(compiled);
  MRB_PROC_SET_TARGET_CLASS(proc, mrb->object_class);
  if (mrb->c->ci) mrb_vm_ci_target_class_set(mrb->c->ci, mrb->object_class);
  return mrb_top_run(mrb, proc, mrb_top_self(mrb), 0);
}

/* The script's line a backtrace's frame names ("script:12:in foo"), or 0. */
static int
line_of_frame(const char *frame, size_t len)
{
  size_t n = sizeof(SCRIPT_NAME) - 1;
  int line = 0;
  size_t i;

  if (len <= n || memcmp(frame, SCRIPT_NAME ":", n + 1) != 0) return 0;
  for (i = n + 1; i < len && frame[i] >= '0' && frame[i] <= '9'; i++) {
    line = line * 10 + (frame[i] - '0');
  }
  return line;
}

struct read_args {
  mrb_value exc;
  cad_algo_outcome *out;
  int with_message;
};

/* What an exception says: its class, message, backtrace and the innermost
   frame in the script. Read with the stop off and room to spare, under
   mrb_protect_error, and the engine's Stop still heard. */
static mrb_value
read_exception(mrb_state *mrb, void *ud)
{
  struct read_args *a = (struct read_args*)ud;
  struct RException *e = mrb_exc_ptr(a->exc);
  mrb_value bt = mrb_exc_backtrace(mrb, a->exc);
  const char *cname;

  if (mrb_array_p(bt)) {
    mrb_int i, n = RARRAY_LEN(bt);
    size_t total = 0, at = 0;
    char *text;
    for (i = 0; i < n; i++) {
      mrb_value f = mrb_ary_ref(mrb, bt, i);
      if (mrb_string_p(f)) {
        total += (size_t)RSTRING_LEN(f) + 1;
        if (!a->out->line) a->out->line = line_of_frame(RSTRING_PTR(f), (size_t)RSTRING_LEN(f));
      }
    }
    text = (char*)malloc(total + 1);
    if (text) {
      for (i = 0; i < n; i++) {
        mrb_value f = mrb_ary_ref(mrb, bt, i);
        if (mrb_string_p(f)) {
          memcpy(text + at, RSTRING_PTR(f), (size_t)RSTRING_LEN(f));
          at += (size_t)RSTRING_LEN(f);
          text[at++] = '\n';
        }
      }
      text[at] = '\0';
      a->out->backtrace = text;
    }
  }
  if (a->with_message) {
    mrb_value m = mrb_exc_mesg_get(mrb, e);
    cname = mrb_obj_classname(mrb, a->exc);
    a->out->class_name = text_of(cname, strlen(cname));
    if (!mrb_string_p(m) && !mrb_nil_p(m)) m = mrb_obj_as_string(mrb, m);
    a->out->message = text_of_value(mrb, m);
  }
  return mrb_nil_value();
}

static mrb_value
read_value(mrb_state *mrb, void *ud)
{
  struct read_args *a = (struct read_args*)ud;
  a->out->value = text_of_value(mrb, mrb_inspect(mrb, a->exc));
  return mrb_nil_value();
}

void cad_algo_run_as(cad_algo *h, const char *src, size_t len, const char *name, cad_algo_outcome *out);

void
cad_algo_run(cad_algo *h, const char *src, size_t len, cad_algo_outcome *out)
{
  cad_algo_run_as(h, src, len, SCRIPT_NAME, out);
}

/* Runs `src` known as `name` in backtraces: the script as SCRIPT_NAME, the
   engine's functions for it under a name of their own, so an error's line is
   always the script's. */
void
cad_algo_run_as(cad_algo *h, const char *src, size_t len, const char *name, cad_algo_outcome *out)
{
  cad_algo *was = current;
  mrb_state *mrb = h->mrb;
  struct run_args args;
  struct read_args read;
  mrb_bool failed = FALSE;
  mrb_value v, exc;
  int ai;

  memset(out, 0, sizeof(*out));
  if (len > SCRIPT_MAX) {
    out->kind = OUTCOME_TOO_LONG;
    return;
  }
  current = h;
  h->stopping = 0;
  h->steps = 0;
  h->context = NULL;
  h->limit = h->baseline + h->allowance;
  /* where the last stop was raised: this run's is its own */
  mrb_exc_ptr(mrb_obj_value(h->stop_exc))->backtrace = NULL;
  ai = mrb_gc_arena_save(mrb);

  args.src = src;
  args.len = len;
  args.out = out;
  args.cxt = mrb_ccontext_new(mrb);
  mrb_ccontext_filename(mrb, args.cxt, name);
  args.cxt->capture_errors = TRUE;
  v = mrb_protect_error(mrb, run_body, &args, &failed);
  exc = failed ? v : (mrb->exc ? mrb_obj_value(mrb->exc) : mrb_nil_value());
  mrb->exc = NULL;

  /* the script is done: what follows is the host's */
  read.exc = exc;
  read.out = out;
  read.with_message = 1;
  if (out->kind == OUTCOME_SYNTAX) {
    /* the parser said where */
  }
  else if (h->stopping) {
    out->kind = h->stopping;
    h->stopping = 0;
    h->limit = h->used + HEADROOM;
    read.exc = mrb_obj_value(h->stop_exc);
    read.with_message = 0;
    mrb_protect_error(mrb, read_exception, &read, &failed);
  }
  else if (!mrb_nil_p(exc) && mrb_obj_ptr(exc) == mrb->nomem_err) {
    /* out of memory with no handler on the way out to see it */
    out->kind = OUTCOME_MEMORY;
    h->limit = h->used + HEADROOM;
    read.with_message = 0;
    mrb_protect_error(mrb, read_exception, &read, &failed);
  }
  else if (!mrb_nil_p(exc) && mrb_obj_ptr(exc) == mrb->stack_err) {
    out->kind = OUTCOME_DEPTH;
    h->limit = h->used + HEADROOM;
    read.with_message = 0;
    mrb_protect_error(mrb, read_exception, &read, &failed);
  }
  else if (!mrb_nil_p(exc) && mrb_exception_p(exc)) {
    out->kind = OUTCOME_RAISED;
    h->limit = h->used + HEADROOM;
    mrb_protect_error(mrb, read_exception, &read, &failed);
  }
  else {
    out->kind = OUTCOME_DONE;
    h->limit = h->used + HEADROOM;
    read.exc = v;
    if (!mrb_undef_p(v)) mrb_protect_error(mrb, read_value, &read, &failed);
  }
  mrb->exc = NULL;
  h->stopping = 0;
  mrb_ccontext_free(mrb, args.cxt);
  mrb_gc_arena_restore(mrb, ai);
  current = was;
}

void
cad_algo_outcome_free(cad_algo_outcome *out)
{
  free(out->class_name);
  free(out->message);
  free(out->backtrace);
  free(out->value);
  memset(out, 0, sizeof(*out));
}

/* What the script printed, valid until the next call on the host. */
const char *
cad_algo_printed(cad_algo *h, size_t *len, int *cut)
{
  *len = h->out_len;
  *cut = h->out_cut;
  return h->out ? h->out : "";
}

/* The most the script and the runtime held at once, and what the runtime
   holds before any script. */
void
cad_algo_memory(cad_algo *h, size_t *peak, size_t *baseline)
{
  *peak = h->peak;
  *baseline = h->baseline;
}
