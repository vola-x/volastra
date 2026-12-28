// Work on each of many things, side by side.

#pragma once

#include <algorithm>
#include <exception>
#include <vector>

#include <OSD_Parallel.hxx>

namespace cad_occt {

// `work(k)` for each k under `count`, `run` of them after one another on one
// thread: as many as make starting a thread worth it. What the first that
// fails, in order, threw is thrown here, once all are done: as one after
// another would, but that those after it ran too. `work` writes only what is
// the k-th's own.
template<class Work>
void each_apart(int count, int run, const Work& work)
{
    if (count <= run) {
        for (int k = 0; k < count; ++k) {
            work(k);
        }
        return;
    }
    const int runs = (count + run - 1) / run;
    std::vector<std::exception_ptr> failed(static_cast<size_t>(runs));
    OSD_Parallel::For(0, runs, [&](int r) {
        try {
            for (int k = r * run; k < std::min(count, (r + 1) * run); ++k) {
                work(k);
            }
        }
        catch (...) {
            failed[static_cast<size_t>(r)] = std::current_exception();
        }
    });
    for (const std::exception_ptr& f : failed) {
        if (f) {
            std::rethrow_exception(f);
        }
    }
}

}  // namespace cad_occt
