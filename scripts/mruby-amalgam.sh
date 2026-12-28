#!/bin/sh
# Makes mruby's amalgamation, crates/cad-algo/amalgam/{mruby.h, mruby.c,
# mruby_compiler.c}, from the source kept in crates/cad-algo/mruby and the
# gems crates/cad-algo/mruby-config.rb names. The crate's
# build compiles those three files and needs no Ruby. This script needs Ruby
# and rake (macOS's own Ruby 2.6 has both) and clang. Run it again only after
# mruby's source or the config changes.
#
# mruby/ is mruby 4.1.0 (mruby/.revision) with Prism at the commit in
# mruby/mrbgems/mruby-compiler/lib/prism/.revision, trimmed to what the build
# reads, and with the app's patches applied, each kept as a diff in
# crates/cad-algo/mruby-patches.
#
#     scripts/mruby-amalgam.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
crate=$root/crates/cad-algo
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Built outside this repository: mruby's build names the revision it is from
# by asking git, and inside it would name this repository's commit instead of
# the one in mruby/.revision.
cp -R "$crate/mruby" "$work/mruby"

# Two fixes to mruby's build tools in the copy, never to mruby itself:
#
# - Ruby before 2.7 reads a hash passed last as keywords, which the build
#   helper refuses ("unknown keywords: flags, ..."): take the directory from
#   an options hash instead, as 2.7 and later would read it anyway.
# - mruby 4.1.0 writes Prism's generated files (ast.h, diagnostic.h, node.c
#   and the rest) under the build folder (mruby#7462), where the amalgamator
#   does not look, so mruby_compiler.c named headers it did not carry and
#   lacked their code: let it take them from there, named as Prism names them.
ruby -pi -e 'sub("def _run(options, params={}, chdir: nil)") { "def _run(options, params={}, opts={}); chdir = opts[:chdir]" }' \
  "$work/mruby/lib/mruby/build/command.rb"
ruby -pi -e '
  gen = %q{File.expand_path(@build.build_root) + "/prism/"}
  sub(%q{.select { |d| d.start_with?("#{gem_root}/") }}) { %Q{.select { |d| d.start_with?("\#{gem_root}/") || d.start_with?(#{gen}) }} }
  sub(%q{next unless src.start_with?(gem_prefix)}) { %Q{next unless src.start_with?(gem_prefix) || src.start_with?(#{gen})} }
  sub(%q{rel_path = path.sub("#{File.expand_path(gem.dir)}/", "")}) { %Q{rel_path = path.sub("\#{File.expand_path(gem.dir)}/", "").sub(#{gen}, "lib/prism/")} }
' "$work/mruby/lib/mruby/amalgam.rb"

(cd "$work/mruby" && MRUBY_CONFIG="$crate/mruby-config.rb" rake amalgam)
for f in mruby.h mruby.c mruby_compiler.c; do
  cp "$work/mruby/build/host/amalgam/$f" "$crate/amalgam/$f"
done
echo "wrote $crate/amalgam"
