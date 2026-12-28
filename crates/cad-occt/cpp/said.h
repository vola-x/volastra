// SPDX-License-Identifier: LGPL-2.1-or-later
//
// A failure in the user's words: a message of the catalogue
// (cad-words' locales/en-GB/occt) by its id and arguments, thrown as
// "cad: {json}", which the Rust side reads by its id
// (cad_occt::surfaces::said), so the app shows it in the user's
// language. The bridge's sentences for the user (capitalised) go this way; a
// lowercase "cad-occt: …" is a diagnostic for the log and Details, kept
// in English.
#pragma once

#include <Standard_Failure.hxx>

#include <initializer_list>
#include <string>

namespace cad_said {

// One argument of a message, as JSON.
struct Arg {
    const char* name;
    std::string json;
};

// A word or a number already formatted, sent as text.
inline Arg text(const char* name, const std::string& value)
{
    std::string out = "\"";
    for (const char c : value) {
        if (c == '"' || c == '\\') {
            out += '\\';
        }
        out += c;
    }
    return {name, out + "\""};
}

// A count, sent as a number so the catalogue picks its plural.
inline Arg count(const char* name, long long value)
{
    return {name, std::to_string(value)};
}

// The message `id` of the catalogue with `args`.
inline std::string words(const char* id, std::initializer_list<Arg> args = {})
{
    std::string message = std::string("{\"id\":\"") + id + "\"";
    if (args.size() > 0) {
        message += ",\"args\":{";
        bool first = true;
        for (const Arg& a : args) {
            message += (first ? "\"" : ",\"") + std::string(a.name) + "\":" + a.json;
            first = false;
        }
        message += "}";
    }
    return message + "}";
}

// A failure in the user's words: a message from `words`.
[[noreturn]] inline void said(const std::string& message)
{
    throw Standard_Failure(("cad: " + message).c_str());
}

}  // namespace cad_said
