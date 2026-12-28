//! The names a script gives of its own: its arguments, what it sets, what its
//! blocks take and its functions, read from its text without running it. The
//! Script panel offers them as a name is typed, and an error for a name that is
//! no name says which was meant.

/// A name a script gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub name: String,
    /// Declared with `arg`, so set where the part is used.
    pub argument: bool,
}

/// Whether `c` may be in a name.
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The name `text` starts with, which starts with no capital and no digit.
fn name_at(text: &str) -> Option<&str> {
    let end = text.find(|c| !in_name(c)).unwrap_or(text.len());
    let name = &text[..end];
    name.starts_with(|c: char| c.is_lowercase() || c == '_')
        .then_some(name)
}

/// The names in `list`, separated by commas: all of them names, or none.
fn names_in(list: &str) -> Option<Vec<&str>> {
    list.split(',')
        .map(|n| {
            let n = n.trim();
            name_at(n).filter(|name| name.len() == n.len())
        })
        .collect()
}

/// Every name `source` gives, in the order it first does.
pub fn given(source: &str) -> Vec<Given> {
    let mut out: Vec<Given> = vec![];
    let mut give = |name: &str, argument: bool| {
        if !out.iter().any(|g| g.name == name) {
            out.push(Given {
                name: name.to_owned(),
                argument,
            });
        }
    };
    for line in source.lines() {
        let line = line.trim_start();
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("arg") {
            let rest = rest.trim_start_matches([' ', '(']);
            if let Some(name) = rest.strip_prefix(':').and_then(name_at) {
                give(name, true);
            }
        }
        if let Some(name) = line
            .strip_prefix("def ")
            .and_then(|r| name_at(r.trim_start()))
        {
            give(name, false);
        }
        // `a = `, `a, b = `; not `==`, `=>` or `=~`
        if let Some((names, after)) = line.split_once('=')
            && !after.starts_with(['=', '>', '~'])
            && let Some(names) = names_in(names)
        {
            names.into_iter().for_each(|n| give(n, false));
        }
        // a block's own: `do |s|`, `{ |a, b|`
        if let Some((before, rest)) = line.split_once('|')
            && (before.trim_end().ends_with("do") || before.trim_end().ends_with('{'))
            && let Some((names, _)) = rest.split_once('|')
            && let Some(names) = names_in(names)
        {
            names.into_iter().for_each(|n| give(n, false));
        }
    }
    out
}

/// How many letters are to be put in, taken out, changed or swapped with the
/// next for `a` to be `b`.
fn apart(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    rows[0] = (0..=b.len()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let change = usize::from(a[i - 1] != b[j - 1]);
            let mut least = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + change);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = least;
        }
    }
    rows[a.len()][b.len()]
}

/// Which of `names` was meant by `typed`: the nearest, a letter in three apart
/// at most and two in all; the first of those as near. None: nothing is like it.
pub fn meant<'a>(typed: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let most = (typed.chars().count() / 3).min(2);
    names
        .into_iter()
        .filter(|n| *n != typed)
        .map(|n| (apart(typed, n), n))
        .filter(|(d, _)| *d <= most)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripts_own_names_are_read_from_its_text() {
        let script = "# arg :no, 1\narg :height, 10.mm\narg(:bore, 3.mm)\nargs = 2\n\
                      a, b = 1, 2\nring = sketch(:xy, name: \"Ring\") do |s|\n  \
                      s.circle([0, 0], radius: bore / 2)\nend\nif ring == 3\nend\n\
                      def wall(x)\nend\n[1].each { |i| puts i }\nx.y = 3\nextrude ring, height\n";
        let given = given(script);
        let names = |argument| {
            given
                .iter()
                .filter(|g| g.argument == argument)
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(true), ["height", "bore"]);
        assert_eq!(names(false), ["args", "a", "b", "ring", "s", "wall", "i"]);
    }

    #[test]
    fn a_misspelt_name_is_the_nearest_or_none() {
        let names = ["height", "bore", "extrude", "hole", "s"];
        assert_eq!(meant("hieght", names), Some("height"));
        assert_eq!(meant("extrud", names), Some("extrude"));
        assert_eq!(meant("bor", names), Some("bore"));
        assert_eq!(meant("width", names), None);
        assert_eq!(meant("t", names), None, "nothing is like one letter");
        assert_eq!(meant("height", names), None, "it is the name itself");
    }
}
