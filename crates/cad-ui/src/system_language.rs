//! The language this computer's user prefers, for Settings' System: the operating system's own list, best first, of which the
//! app shows the first it has (`cad_words::Language::preferred`); and its
//! region, for how numbers are written (`cad_words::set_region`).

use cad_words::Language;

/// The app's language for this computer: English where the system prefers none
/// the app has, or does not say.
pub(crate) fn preferred() -> Language {
    Language::preferred(tags())
}

/// Tells the words where this computer is: a region where a language is
/// written with another decimal mark.
pub(crate) fn tell_region() {
    cad_words::set_region(&region());
}

/// The region System Settings has, as a locale (`de_CH`).
#[cfg(target_os = "macos")]
fn region() -> String {
    objc2_foundation::NSLocale::currentLocale()
        .localeIdentifier()
        .to_string()
}

/// The locale Windows formats numbers by (`de-CH`).
#[cfg(target_os = "windows")]
fn region() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    // the longest a name may be, its closing zero among them
    // (LOCALE_NAME_MAX_LENGTH)
    let mut name = [0u16; 85];
    // SAFETY: the buffer outlives the call, which writes no more than it holds
    let length = unsafe { GetUserDefaultLocaleName(&mut name) };
    let length = usize::try_from(length).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&name[..length])
}

/// The locale programs write numbers by.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn region() -> String {
    ["LC_ALL", "LC_NUMERIC", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

/// The languages System Settings lists, one set for the app alone there first.
#[cfg(target_os = "macos")]
fn tags() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|l| l.to_string())
        .collect()
}

/// Windows' display languages, as names (`de-DE`).
#[cfg(target_os = "windows")]
fn tags() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: asked for the length alone, it writes to the two numbers, which
    // outlive the call
    let asked =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if asked.is_err() || length == 0 {
        return vec![];
    }
    let mut names = vec![0u16; length as usize];
    // SAFETY: the buffer is as long as `length` says, and outlives the call
    let read = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(names.as_mut_ptr())),
            &mut length,
        )
    };
    if read.is_err() {
        return vec![];
    }
    // each name ends in a zero, the list in one more
    names
        .split(|c| *c == 0)
        .filter(|n| !n.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The environment's, in the order programs read them: `LANGUAGE` is a list.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn tags() -> Vec<String> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let list = set("LANGUAGE").unwrap_or_default();
    let one = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    list.split(':').map(str::to_owned).chain(one).collect()
}
