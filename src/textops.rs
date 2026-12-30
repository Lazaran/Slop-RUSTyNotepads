//! Pure text-editing operations ported from Notepads' `TextEditorCore.*` partial classes.
//!
//! All positions are **character** indices (not bytes) into `\n`-normalised text, which is
//! what egui's `TextEdit` cursor uses. Every operation returns the new text and the new
//! selection `(start, end)`.

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Edit {
    pub text: String,
    pub sel: (usize, usize),
}

fn to_chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn from_chars(c: &[char]) -> String {
    c.iter().collect()
}

/// Index of the first char of the line containing `pos`.
fn line_start(c: &[char], pos: usize) -> usize {
    let mut i = pos.min(c.len());
    while i > 0 && c[i - 1] != '\n' {
        i -= 1;
    }
    i
}

/// Index of the `\n` ending the line containing `pos` (or `len` for the last line).
fn line_end(c: &[char], pos: usize) -> usize {
    let mut i = pos.min(c.len());
    while i < c.len() && c[i] != '\n' {
        i += 1;
    }
    i
}

/// Span `[first_line_start, last_line_end)` of all lines touched by the selection.
/// A selection that ends exactly at the start of a line does not include that line.
fn line_span(c: &[char], s: usize, e: usize) -> (usize, usize) {
    let ls = line_start(c, s);
    let eff_end = if e > s && e > 0 && c.get(e - 1) == Some(&'\n') { e - 1 } else { e };
    (ls, line_end(c, eff_end))
}

/// 1-based (line, column) of a character position.
pub fn line_col(text: &str, pos: usize) -> (usize, usize) {
    let mut line = 1;
    let mut col = 1;
    for (i, ch) in text.chars().enumerate() {
        if i >= pos {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Number of lines (an empty document has one line).
pub fn line_count(text: &str) -> usize {
    text.chars().filter(|c| *c == '\n').count() + 1
}

/// Character index of the start of 1-based `line` (clamped to the document).
pub fn line_start_index(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut seen = 1;
    for (i, ch) in text.chars().enumerate() {
        if ch == '\n' {
            seen += 1;
            if seen == line {
                return i + 1;
            }
        }
    }
    // Past the end: clamp to the start of the last line.
    let c = to_chars(text);
    line_start(&c, c.len())
}

/// Ctrl+D: duplicate the current line (no selection) or the selected text.
pub fn duplicate(text: &str, s: usize, e: usize) -> Edit {
    let mut c = to_chars(text);
    if s == e {
        let ls = line_start(&c, s);
        let le = line_end(&c, s);
        let mut ins: Vec<char> = vec!['\n'];
        ins.extend_from_slice(&c[ls..le]);
        let len = ins.len();
        c.splice(le..le, ins);
        // Caret keeps its column, on the new (lower) line.
        let caret = s + len;
        Edit { text: from_chars(&c), sel: (caret, caret) }
    } else {
        let sel: Vec<char> = c[s..e].to_vec();
        let n = sel.len();
        c.splice(e..e, sel);
        Edit { text: from_chars(&c), sel: (e, e + n) }
    }
}

/// Ctrl+J: join the selected lines with a single space.
pub fn join_lines(text: &str, s: usize, e: usize) -> Option<Edit> {
    let mut c = to_chars(text);
    let (ls, le) = line_span(&c, s, e);
    if !c[ls..le].contains(&'\n') {
        return None;
    }
    for ch in &mut c[ls..le] {
        if *ch == '\n' {
            *ch = ' ';
        }
    }
    Some(Edit { text: from_chars(&c), sel: (s, e) })
}

/// Tab: indent. `unit` is `"\t"` or N spaces.
pub fn indent(text: &str, s: usize, e: usize, unit: &str) -> Edit {
    let mut c = to_chars(text);
    let ulen = unit.chars().count();
    let (ls, le) = line_span(&c, s, e);
    if !c[ls..le].contains(&'\n') {
        // Single line: behave like typing the indent over the selection.
        let ins: Vec<char> = unit.chars().collect();
        c.splice(s..e, ins);
        let caret = s + ulen;
        return Edit { text: from_chars(&c), sel: (caret, caret) };
    }
    // Insert from the bottom up so earlier indices stay valid.
    let mut starts = vec![ls];
    for (i, ch) in c[ls..le].iter().enumerate() {
        if *ch == '\n' {
            starts.push(ls + i + 1);
        }
    }
    let n = starts.len();
    for &st in starts.iter().rev() {
        c.splice(st..st, unit.chars());
    }
    Edit { text: from_chars(&c), sel: (s + ulen, e + ulen * n) }
}

/// Shift+Tab: outdent. `tab_size` is used for the space grid (4 when the user indents with tabs).
pub fn outdent(text: &str, s: usize, e: usize, tab_size: usize) -> Option<Edit> {
    let tab_size = tab_size.max(1);
    let c = to_chars(text);
    let (ls, le) = line_span(&c, s, e);

    // (absolute line start, number of leading chars to remove) for every selected line.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut st = ls;
    loop {
        let en = line_end(&c, st);
        let line = &c[st..en];
        let remove = if line.first() == Some(&'\t') {
            1
        } else {
            let spaces = line.iter().take_while(|ch| **ch == ' ').count();
            if spaces == 0 {
                0
            } else {
                let rem = spaces % tab_size;
                if rem > 0 { rem } else { tab_size }
            }
        };
        lines.push((st, remove));
        if en >= le {
            break;
        }
        st = en + 1;
    }
    if lines.iter().all(|(_, r)| *r == 0) {
        return None;
    }

    let mut out: Vec<char> = Vec::with_capacity(c.len());
    out.extend_from_slice(&c[..ls]);
    for (i, &(st, rm)) in lines.iter().enumerate() {
        let en = line_end(&c, st);
        out.extend_from_slice(&c[st + rm..en]);
        if i + 1 < lines.len() {
            out.push('\n');
        }
    }
    out.extend_from_slice(&c[le..]);

    // A position shifts left by the chars removed before it (clamped per line).
    let map = |p: usize| -> usize {
        p - lines.iter().map(|&(st, rm)| p.saturating_sub(st).min(rm)).sum::<usize>()
    };
    Some(Edit { text: from_chars(&out), sel: (map(s), map(e)) })
}

/// Alt+Up / Alt+Down: move the selected lines one line up or down.
pub fn move_lines(text: &str, s: usize, e: usize, up: bool) -> Option<Edit> {
    let c = to_chars(text);
    let (ls, le) = line_span(&c, s, e);
    let block: Vec<char> = c[ls..le].to_vec();
    if up {
        if ls == 0 {
            return None;
        }
        let prev_start = line_start(&c, ls - 1);
        let prev: Vec<char> = c[prev_start..ls - 1].to_vec();
        let mut out: Vec<char> = Vec::with_capacity(c.len());
        out.extend_from_slice(&c[..prev_start]);
        out.extend_from_slice(&block);
        out.push('\n');
        out.extend_from_slice(&prev);
        out.extend_from_slice(&c[le..]);
        let shift = prev.len() + 1;
        Some(Edit { text: from_chars(&out), sel: (s - shift, e - shift) })
    } else {
        if le >= c.len() {
            return None;
        }
        let next_start = le + 1;
        let next_end = line_end(&c, next_start);
        let next: Vec<char> = c[next_start..next_end].to_vec();
        let mut out: Vec<char> = Vec::with_capacity(c.len());
        out.extend_from_slice(&c[..ls]);
        out.extend_from_slice(&next);
        out.push('\n');
        out.extend_from_slice(&block);
        out.extend_from_slice(&c[next_end..]);
        let shift = next.len() + 1;
        Some(Edit { text: from_chars(&out), sel: (s + shift, e + shift) })
    }
}

/// Enter: insert a newline that keeps the current line's leading whitespace.
pub fn enter_with_indent(text: &str, s: usize, e: usize) -> Edit {
    let mut c = to_chars(text);
    let ls = line_start(&c, s);
    let indent: Vec<char> = c[ls..s].iter().take_while(|ch| **ch == ' ' || **ch == '\t').copied().collect();
    let mut ins = vec!['\n'];
    ins.extend_from_slice(&indent);
    let n = ins.len();
    c.splice(s..e, ins);
    Edit { text: from_chars(&c), sel: (s + n, s + n) }
}

/// Remove the line containing `pos` (including its newline). Used by "smart cut".
pub fn delete_line(text: &str, pos: usize) -> Edit {
    let mut c = to_chars(text);
    let ls = line_start(&c, pos);
    let le = line_end(&c, pos);
    let end = if le < c.len() { le + 1 } else { le };
    // Deleting the last line also removes the newline before it, so no blank line is left behind.
    let start = if end == c.len() && ls > 0 && le == c.len() { ls - 1 } else { ls };
    c.drain(start..end);
    Edit { text: from_chars(&c), sel: (start.min(c.len()), start.min(c.len())) }
}

/// The text of the line containing `pos`, including its trailing newline when present
/// (used by "smart copy").
pub fn current_line_with_newline(text: &str, pos: usize) -> String {
    let c = to_chars(text);
    let ls = line_start(&c, pos);
    let le = line_end(&c, pos);
    let end = if le < c.len() { le + 1 } else { le };
    from_chars(&c[ls..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_math() {
        assert_eq!(line_col("ab\ncd", 0), (1, 1));
        assert_eq!(line_col("ab\ncd", 2), (1, 3));
        assert_eq!(line_col("ab\ncd", 4), (2, 2));
        assert_eq!(line_count("a\nb\n"), 3);
        assert_eq!(line_start_index("ab\ncd\nef", 2), 3);
        assert_eq!(line_start_index("ab\ncd\nef", 3), 6);
        assert_eq!(line_start_index("ab\ncd", 99), 3);
    }

    #[test]
    fn duplicate_line_and_selection() {
        let e = duplicate("one\ntwo\nthree", 5, 5);
        assert_eq!(e.text, "one\ntwo\ntwo\nthree");
        assert_eq!(e.sel, (9, 9));
        let e = duplicate("hello world", 0, 5);
        assert_eq!(e.text, "hellohello world");
        assert_eq!(e.sel, (5, 10));
        let e = duplicate("only", 2, 2);
        assert_eq!(e.text, "only\nonly");
    }

    #[test]
    fn join() {
        // Selection reaching into line 3 joins three lines.
        let e = join_lines("a\nb\nc\nd", 0, 5).unwrap();
        assert_eq!(e.text, "a b c\nd");
        // Selection ending exactly at the start of line 3 leaves line 3 alone.
        let e = join_lines("a\nb\nc\nd", 0, 4).unwrap();
        assert_eq!(e.text, "a b\nc\nd");
        assert!(join_lines("a\nb", 0, 1).is_none());
    }

    #[test]
    fn indent_single_and_multi() {
        let e = indent("abc", 1, 1, "    ");
        assert_eq!(e.text, "a    bc");
        assert_eq!(e.sel, (5, 5));
        let e = indent("a\nb\nc", 0, 3, "\t");
        assert_eq!(e.text, "\ta\n\tb\nc");
        // Selection ending at column 0 does not indent that last line.
        let e = indent("a\nb\nc", 0, 4, "  ");
        assert_eq!(e.text, "  a\n  b\nc");
    }

    #[test]
    fn outdent_tabs_and_spaces() {
        let e = outdent("\ta\n\tb", 0, 5, 4).unwrap();
        assert_eq!(e.text, "a\nb");
        let e = outdent("    a\n  b\nc", 0, 11, 4).unwrap();
        assert_eq!(e.text, "a\nb\nc");
        assert!(outdent("a\nb", 0, 3, 4).is_none());
        // Caret in the indentation of a single line.
        let e = outdent("    x", 6, 6, 4).unwrap();
        assert_eq!(e.text, "x");
        assert_eq!(e.sel, (2, 2));
    }

    #[test]
    fn move_up_and_down() {
        let e = move_lines("a\nb\nc", 2, 2, true).unwrap();
        assert_eq!(e.text, "b\na\nc");
        assert_eq!(e.sel, (0, 0));
        let e = move_lines("a\nb\nc", 0, 0, false).unwrap();
        assert_eq!(e.text, "b\na\nc");
        assert_eq!(e.sel, (2, 2));
        assert!(move_lines("a\nb", 0, 0, true).is_none());
        assert!(move_lines("a\nb", 2, 2, false).is_none());
        // Multi-line block
        let e = move_lines("a\nb\nc\nd", 2, 5, false).unwrap();
        assert_eq!(e.text, "a\nd\nb\nc");
    }

    #[test]
    fn auto_indent_on_enter() {
        let e = enter_with_indent("    foo", 7, 7);
        assert_eq!(e.text, "    foo\n    ");
        assert_eq!(e.sel, (12, 12));
        let e = enter_with_indent("\tx y", 2, 3);
        assert_eq!(e.text, "\tx\n\ty");
    }

    #[test]
    fn delete_line_cases() {
        assert_eq!(delete_line("a\nb\nc", 2).text, "a\nc");
        assert_eq!(delete_line("a\nb\nc", 4).text, "a\nb");
        assert_eq!(delete_line("only", 1).text, "");
        assert_eq!(delete_line("a\nb", 0).text, "b");
    }

    #[test]
    fn smart_copy_line() {
        assert_eq!(current_line_with_newline("ab\ncd", 1), "ab\n");
        assert_eq!(current_line_with_newline("ab\ncd", 4), "cd");
    }
}
