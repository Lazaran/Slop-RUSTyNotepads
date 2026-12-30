//! Find & replace (plain text, whole word, match case, regular expressions).
//! Positions are character indices, matching egui's cursor model.

use regex::{Regex, RegexBuilder};

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct SearchOpts {
    pub query: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub use_regex: bool,
}

impl SearchOpts {
    pub fn build(&self) -> Result<Regex, String> {
        if self.query.is_empty() {
            return Err("empty".into());
        }
        let mut pat = if self.use_regex { self.query.clone() } else { regex::escape(&self.query) };
        if self.whole_word {
            pat = format!(r"\b(?:{pat})\b");
        }
        RegexBuilder::new(&pat)
            .case_insensitive(!self.match_case)
            .multi_line(true)
            .build()
            .map_err(|e| e.to_string())
    }
}

/// Byte offset → char index.
fn b2c(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Char index → byte offset.
fn c2b(text: &str, ch: usize) -> usize {
    text.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(text.len())
}

/// Next match starting at or after char index `from` (wrapping to the top when `wrap`).
pub fn find_next(text: &str, re: &Regex, from: usize, wrap: bool) -> Option<(usize, usize)> {
    let fb = c2b(text, from);
    let found = re
        .find_at(text, fb)
        .filter(|m| !(m.start() == m.end() && m.start() < fb))
        .or_else(|| if wrap { re.find(text) } else { None })?;
    Some((b2c(text, found.start()), b2c(text, found.end())))
}

/// Previous match that ends at or before char index `before` (wrapping to the bottom).
pub fn find_prev(text: &str, re: &Regex, before: usize, wrap: bool) -> Option<(usize, usize)> {
    let limit = c2b(text, before);
    let mut best: Option<(usize, usize)> = None;
    let mut last: Option<(usize, usize)> = None;
    for m in re.find_iter(text) {
        last = Some((m.start(), m.end()));
        if m.end() <= limit {
            best = Some((m.start(), m.end()));
        } else {
            break;
        }
    }
    // Drain the rest only if we need the wrap-around match.
    if best.is_none() && wrap {
        best = re.find_iter(text).last().map(|m| (m.start(), m.end())).or(last);
    }
    best.map(|(a, b)| (b2c(text, a), b2c(text, b)))
}

pub fn count_matches(text: &str, re: &Regex) -> usize {
    re.find_iter(text).filter(|m| m.end() > m.start()).count()
}

/// 1-based index of the match that starts at `char_start`, if any.
pub fn match_index_at(text: &str, re: &Regex, char_start: usize) -> Option<usize> {
    let sb = c2b(text, char_start);
    re.find_iter(text).filter(|m| m.end() > m.start()).position(|m| m.start() == sb).map(|i| i + 1)
}

/// Replace the match at `[start, end)` (char indices); returns the new text and caret position.
pub fn replace_range(text: &str, re: &Regex, start: usize, end: usize, repl: &str, regex_mode: bool) -> (String, usize) {
    let sb = c2b(text, start);
    let eb = c2b(text, end);
    let slice = &text[sb..eb];
    let replaced = if regex_mode {
        // Expand `$1`-style groups against the matched slice only.
        re.replace(slice, repl).into_owned()
    } else {
        repl.to_string()
    };
    let mut out = String::with_capacity(text.len() + replaced.len());
    out.push_str(&text[..sb]);
    out.push_str(&replaced);
    out.push_str(&text[eb..]);
    (out, start + replaced.chars().count())
}

pub fn replace_all(text: &str, re: &Regex, repl: &str, regex_mode: bool) -> (String, usize) {
    let n = count_matches(text, re);
    if n == 0 {
        return (text.to_string(), 0);
    }
    let out = if regex_mode {
        re.replace_all(text, repl).into_owned()
    } else {
        re.replace_all(text, regex::NoExpand(repl)).into_owned()
    };
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(q: &str) -> SearchOpts {
        SearchOpts { query: q.into(), ..Default::default() }
    }

    #[test]
    fn find_next_prev_wrap() {
        let re = o("ab").build().unwrap();
        let t = "xx ab yy AB zz";
        assert_eq!(find_next(t, &re, 0, true), Some((3, 5)));
        assert_eq!(find_next(t, &re, 4, true), Some((9, 11)));
        assert_eq!(find_next(t, &re, 10, true), Some((3, 5)));
        assert_eq!(find_next(t, &re, 10, false), None);
        assert_eq!(find_prev(t, &re, 14, true), Some((9, 11)));
        assert_eq!(find_prev(t, &re, 9, true), Some((3, 5)));
        assert_eq!(find_prev(t, &re, 3, true), Some((9, 11)));
        assert_eq!(find_prev(t, &re, 3, false), None);
    }

    #[test]
    fn options() {
        let mut s = o("ab");
        s.match_case = true;
        assert_eq!(count_matches("ab AB aB", &s.build().unwrap()), 1);
        let mut s = o("cat");
        s.whole_word = true;
        assert_eq!(count_matches("cat concat cat.", &s.build().unwrap()), 2);
        let mut s = o("a.c");
        assert_eq!(count_matches("abc a.c", &s.build().unwrap()), 1);
        s.use_regex = true;
        assert_eq!(count_matches("abc a.c", &s.build().unwrap()), 2);
        s.query = "(".into();
        assert!(s.build().is_err());
    }

    #[test]
    fn unicode_positions_are_chars() {
        let re = o("é").build().unwrap();
        assert_eq!(find_next("日本é語", &re, 0, true), Some((2, 3)));
    }

    #[test]
    fn replacing() {
        let re = o("foo").build().unwrap();
        let (t, n) = replace_all("foo bar Foo", &re, "baz", false);
        assert_eq!((t.as_str(), n), ("baz bar baz", 2));
        // literal `$` in non-regex mode
        let (t, _) = replace_all("foo", &re, "$1", false);
        assert_eq!(t, "$1");
        let mut s = o(r"(\w+)@(\w+)");
        s.use_regex = true;
        let re = s.build().unwrap();
        let (t, _) = replace_all("me@host", &re, "$2:$1", true);
        assert_eq!(t, "host:me");
        let re = o("b").build().unwrap();
        let (t, caret) = replace_range("abc", &re, 1, 2, "XYZ", false);
        assert_eq!((t.as_str(), caret), ("aXYZc", 4));
        assert_eq!(match_index_at("b a b", &re, 4), Some(2));
    }
}
