# The mruby a script runs on: the language and its
# standard classes, and nothing that reaches outside the script. Left out on
# purpose: files, IO, directories, sockets, processes, the environment, time,
# random numbers, sleep, exit, eval of a string, ObjectSpace, Method objects
# and regular expressions. mruby-metaprog is reflection on the script's own
# objects (send, instance_variable_get, constants) and reaches nothing else. scripts/mruby-amalgam.sh builds the amalgamation
# in amalgam/ from it; run it again after a change here.
MRuby::Build.new do |conf|
  conf.toolchain :clang
  # The engine stops a script through the code fetch hook (src/host.c).
  conf.cc.defines << 'MRB_USE_DEBUG_HOOK'
  %w[
    mruby-compiler mruby-error
    mruby-compar-ext mruby-enum-ext mruby-string-ext mruby-numeric-ext
    mruby-array-ext mruby-hash-ext mruby-range-ext mruby-proc-ext
    mruby-symbol-ext mruby-object-ext mruby-set mruby-fiber mruby-enumerator
    mruby-enum-lazy mruby-enum-chain mruby-toplevel-ext mruby-kernel-ext
    mruby-class-ext mruby-catch mruby-sprintf mruby-struct mruby-data
    mruby-math mruby-metaprog
  ].each { |g| conf.gem core: g }
end
