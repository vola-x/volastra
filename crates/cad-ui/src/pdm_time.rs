//! Times as the PDM's views say them: a clock time today ("10:42"),
//! "Yesterday", a day this year ("12 Oct"), a day in another ("12 Oct
//! 2025"). The server says milliseconds since the epoch; these are the
//! user's local times, the offset from the C library's `localtime_r` (the
//! app has no time-zone database). No GPUI.

use cad_words::ui::pdm_time as words;
use std::sync::atomic::{AtomicBool, Ordering};

/// Scripted runs keep times in UTC, so a capture does not depend on where
/// the machine is (`AppState::fixed_clock`).
static UTC: AtomicBool = AtomicBool::new(false);

pub fn use_utc(on: bool) {
    UTC.store(on, Ordering::Relaxed);
}

/// Scripted runs show every time as one fixed day and time (the server's
/// are the run's own), so a capture is the same every run: the visual
/// tests' the PDM.
static FIXED: AtomicBool = AtomicBool::new(false);

pub fn use_fixed(on: bool) {
    FIXED.store(on, Ordering::Relaxed);
}

/// Milliseconds since the epoch, now.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Seconds east of UTC at `secs` (summer time included), here.
fn offset(secs: i64) -> i64 {
    if UTC.load(Ordering::Relaxed) {
        return 0;
    }
    #[cfg(unix)]
    {
        let t = secs as libc::time_t;
        // SAFETY: localtime_r writes into `tm`, which outlives the call;
        // a null result leaves it unread
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::localtime_r(&t, &mut tm) };
        if !r.is_null() {
            return tm.tm_gmtoff;
        }
    }
    let _ = secs;
    0
}

/// A local day and time: (year, month 1-12, day, hour, minute).
fn civil(ms: i64) -> (i64, u32, u32, u32, u32) {
    if FIXED.load(Ordering::Relaxed) {
        return (2026, 10, 11, 12, 0);
    }
    let secs = ms.div_euclid(1000);
    let local = secs + offset(secs);
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    // civil from days (Howard Hinnant's algorithm), as `system_now`
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        m as u32,
        d as u32,
        (rem / 3600) as u32,
        ((rem % 3600) / 60) as u32,
    )
}

const MONTHS: [cad_words::Msg; 12] = [
    words::JAN,
    words::FEB,
    words::MAR,
    words::APR,
    words::MAY,
    words::JUN,
    words::JUL,
    words::AUG,
    words::SEP,
    words::OCT,
    words::NOV,
    words::DEC,
];

/// "10:42".
pub fn clock(ms: i64) -> String {
    let (_, _, _, h, m) = civil(ms);
    format!("{h:02}:{m:02}")
}

/// "12 Oct", or "12 Oct 2025" in another year than `now`'s.
pub fn day(ms: i64, now: i64) -> String {
    let (y, mo, d, _, _) = civil(ms);
    let (ny, ..) = civil(now);
    let month = MONTHS[(mo as usize).saturating_sub(1).min(11)];
    if y == ny {
        format!("{d} {month}")
    } else {
        format!("{d} {month} {y}")
    }
}

/// "2026-10-12": a date on a drawing.
pub fn iso_day(ms: i64) -> String {
    let (y, mo, d, _, _) = civil(ms);
    format!("{y}-{mo:02}-{d:02}")
}

/// "2026-10-12 09.45": a folder's name, sorting by its time, with no
/// character a file system refuses.
pub fn stamp(ms: i64) -> String {
    let (y, mo, d, h, m) = civil(ms);
    format!("{y}-{mo:02}-{d:02} {h:02}.{m:02}")
}

/// "12 Oct 2026", always with its year (a release's date).
pub fn date(ms: i64) -> String {
    let (y, mo, d, _, _) = civil(ms);
    format!(
        "{d} {} {y}",
        MONTHS[(mo as usize).saturating_sub(1).min(11)]
    )
}

/// When something happened, as a list says it: today's clock time,
/// "Yesterday", else its day.
pub fn when(ms: i64, now: i64) -> String {
    let (y, mo, d, _, _) = civil(ms);
    let (ny, nmo, nd, _, _) = civil(now);
    if (y, mo, d) == (ny, nmo, nd) {
        return clock(ms);
    }
    let (yy, ymo, yd, _, _) = civil(now - 86_400_000);
    if (y, mo, d) == (yy, ymo, yd) {
        return words::YESTERDAY.text().into();
    }
    day(ms, now)
}

/// "today 11:48", "yesterday 17:05", "12 Oct": when a review was
/// submitted, as its card says.
pub fn when_lower(ms: i64, now: i64) -> String {
    match when(ms, now) {
        w if w == words::YESTERDAY.text() => words::yesterday_ms(&clock(ms)).to_string(),
        w if w.contains(':') => words::today_w(&w).to_string(),
        w => w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_lists_say_them() {
        use_utc(true);
        // 2026-10-21 10:42 UTC
        let now = 1_792_579_320_000;
        assert_eq!(clock(now), "10:42");
        assert_eq!(when(now - 60_000, now), "10:41");
        assert_eq!(when(now - 86_400_000, now), "Yesterday");
        assert_eq!(when(now - 9 * 86_400_000, now), "12 Oct");
        assert_eq!(day(now - 400 * 86_400_000, now), "16 Sep 2025");
        assert_eq!(date(now), "21 Oct 2026");
        assert_eq!(when_lower(now - 86_400_000, now), "yesterday 10:42");
        assert_eq!(when_lower(now, now), "today 10:42");
    }
}
