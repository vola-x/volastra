/*
 * The memory a script may take. Included before mruby's
 * amalgamation in the two files that compile it (mruby_unit.c,
 * compiler_unit.c): every malloc, calloc, realloc and free in mruby and its
 * compiler goes to host.c, which counts it against the budget of the script
 * running on this thread and refuses what goes over. mruby then collects
 * garbage and asks again, and raises NoMemoryError when it is refused twice.
 *
 * A macro and not mruby's own way (redefining mrb_basic_alloc_func): the
 * amalgamation defines that function itself, so a second definition would
 * not link. The C library's headers are included first, so their
 * declarations keep their own names.
 */
#ifndef CAD_ALGO_BUDGET_H
#define CAD_ALGO_BUDGET_H

#include <stdlib.h>
#include <string.h>
#include <stdio.h>

void *cad_algo_malloc(size_t size);
void *cad_algo_calloc(size_t count, size_t size);
void *cad_algo_realloc(void *p, size_t size);
void cad_algo_free(void *p);

#define malloc cad_algo_malloc
#define calloc cad_algo_calloc
#define realloc cad_algo_realloc
#define free cad_algo_free

#endif
