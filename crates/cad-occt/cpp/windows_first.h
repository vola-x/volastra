// SPDX-License-Identifier: LGPL-2.1-or-later
// Windows' own headers, first in every source of the bridge (build.rs gives
// MSVC /FI for it). <windows.h>, which OCCT includes itself, defines `near` and
// `far` as empty macros (16-bit Windows' pointer qualifiers) and, through
// rpcndr.h, `small` as `char`; here they are variables' names. Included once
// and first, with those macros taken out again, its include guards keep any
// later include of it from defining them anew.
#pragma once
#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX // as OCCT's Standard_Macro.hxx: no min() and max() macros
#endif
#include <windows.h>
#undef near
#undef far
#undef small
#endif
