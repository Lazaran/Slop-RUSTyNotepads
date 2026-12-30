//! Side-by-side diff model for the "Before your changes / After your changes" viewer.

use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Equal,
    Deleted,
    Inserted,
    Modified,
}

/// A run of text inside a line; `changed` runs get an extra highlight (intra-line diff).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub changed: bool,
}

#[derive(Clone, Debug)]
pub struct Side {
    #[allow(dead_code)] // kept for tests / a future line-number gutter
    pub line_no: usize,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub kind: Kind,
    pub left: Option<Side>,
    pub right: Option<Side>,
}

fn plain(line_no: usize, text: &str) -> Side {
    Side { line_no, pieces: vec![Piece { text: text.to_string(), changed: false }] }
}

fn trim_nl(s: &str) -> &str {
    s.strip_suffix('\n').unwrap_or(s)
}

/// Character-level diff of two lines → the pieces for each side.
fn inline(old: &str, new: &str) -> (Vec<Piece>, Vec<Piece>) {
    let diff = TextDiff::from_chars(old, new);
    let (mut l, mut r): (Vec<Piece>, Vec<Piece>) = (Vec::new(), Vec::new());
    fn push(v: &mut Vec<Piece>, s: &str, changed: bool) {
        match v.last_mut() {
            Some(p) if p.changed == changed => p.text.push_str(s),
            _ => v.push(Piece { text: s.to_string(), changed }),
        }
    }
    for ch in diff.iter_all_changes() {
        let v = ch.value();
        match ch.tag() {
            ChangeTag::Equal => {
                push(&mut l, v, false);
                push(&mut r, v, false);
            }
            ChangeTag::Delete => push(&mut l, v, true),
            ChangeTag::Insert => push(&mut r, v, true),
        }
    }
    (l, r)
}

/// Build aligned rows comparing `old` (the file as last saved) with `new` (current buffer).
pub fn side_by_side(old: &str, new: &str) -> Vec<Row> {
    let diff = TextDiff::from_lines(old, new);
    // `from_lines` splits on '\n' and keeps the terminator, exactly like split_inclusive.
    let old_all: Vec<&str> = old.split_inclusive('\n').collect();
    let new_all: Vec<&str> = new.split_inclusive('\n').collect();
    let mut rows = Vec::new();
    for op in diff.ops() {
        let old_range = op.old_range();
        let new_range = op.new_range();
        let old_lines: Vec<&str> = old_all[old_range.clone()].to_vec();
        let new_lines: Vec<&str> = new_all[new_range.clone()].to_vec();
        match op.tag() {
            similar::DiffTag::Equal => {
                for (i, (o, n)) in old_lines.iter().zip(new_lines.iter()).enumerate() {
                    rows.push(Row {
                        kind: Kind::Equal,
                        left: Some(plain(old_range.start + i + 1, trim_nl(o))),
                        right: Some(plain(new_range.start + i + 1, trim_nl(n))),
                    });
                }
            }
            similar::DiffTag::Delete => {
                for (i, o) in old_lines.iter().enumerate() {
                    rows.push(Row {
                        kind: Kind::Deleted,
                        left: Some(plain(old_range.start + i + 1, trim_nl(o))),
                        right: None,
                    });
                }
            }
            similar::DiffTag::Insert => {
                for (i, n) in new_lines.iter().enumerate() {
                    rows.push(Row {
                        kind: Kind::Inserted,
                        left: None,
                        right: Some(plain(new_range.start + i + 1, trim_nl(n))),
                    });
                }
            }
            similar::DiffTag::Replace => {
                let common = old_lines.len().min(new_lines.len());
                for i in 0..common {
                    let (lp, rp) = inline(trim_nl(old_lines[i]), trim_nl(new_lines[i]));
                    rows.push(Row {
                        kind: Kind::Modified,
                        left: Some(Side { line_no: old_range.start + i + 1, pieces: lp }),
                        right: Some(Side { line_no: new_range.start + i + 1, pieces: rp }),
                    });
                }
                for i in common..old_lines.len() {
                    rows.push(Row {
                        kind: Kind::Deleted,
                        left: Some(plain(old_range.start + i + 1, trim_nl(old_lines[i]))),
                        right: None,
                    });
                }
                for i in common..new_lines.len() {
                    rows.push(Row {
                        kind: Kind::Inserted,
                        left: None,
                        right: Some(plain(new_range.start + i + 1, trim_nl(new_lines[i]))),
                    });
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_is_all_equal() {
        let rows = side_by_side("a\nb\n", "a\nb\n");
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.kind == Kind::Equal));
    }

    #[test]
    fn insert_delete_modify() {
        let rows = side_by_side("a\nb\nc\n", "a\nB\nc\nd\n");
        let kinds: Vec<Kind> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, vec![Kind::Equal, Kind::Modified, Kind::Equal, Kind::Inserted]);
        let m = &rows[1];
        assert!(m.left.as_ref().unwrap().pieces.iter().any(|p| p.changed));
        let rows = side_by_side("x\ny\n", "x\n");
        assert_eq!(rows[1].kind, Kind::Deleted);
        assert!(rows[1].right.is_none());
    }

    #[test]
    fn missing_trailing_newline_is_fine() {
        let rows = side_by_side("a\nb", "a\nb\n");
        assert!(rows.iter().all(|r| r.kind == Kind::Equal || r.kind == Kind::Modified));
    }
}
