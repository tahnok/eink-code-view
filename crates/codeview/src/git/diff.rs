//! Turns tree-level changes into a line-oriented model that both the unified
//! and the side-by-side renderers consume.

use anyhow::{Error, Context};
use gix::bstr::ByteSlice;
use imara_diff::{Algorithm, Diff, InternedInput};
use gix::object::tree::diff::ChangeDetached;

/// Context lines kept around each change, as in `git diff -U3`.
pub const CONTEXT_LINES: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Added,
    Deleted,
    Modified,
    Renamed,
}

impl DiffStatus {
    pub fn letter(self) -> char {
        match self {
            DiffStatus::Added => 'A',
            DiffStatus::Deleted => 'D',
            DiffStatus::Modified => 'M',
            DiffStatus::Renamed => 'R',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

/// A single line of a hunk. Line numbers are 1-based and only present on the
/// side the line exists in.
#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_number: Option<u32>,
    pub new_number: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// The `@@ -a,b +c,d @@` header shown above the hunk.
    pub fn header(&self) -> String {
        format!("@@ -{},{} +{},{} @@",
                self.old_start, self.old_count,
                self.new_start, self.new_count)
    }
}

/// Everything the diff views need about one changed file.
#[derive(Debug, Clone)]
pub struct FileDiff {
    pub path: String,
    /// Set only for renames: where the file came from.
    pub old_path: Option<String>,
    pub status: DiffStatus,
    pub hunks: Vec<Hunk>,
    pub additions: u32,
    pub deletions: u32,
    /// Binary files, and files too large to diff, carry no hunks.
    pub is_binary: bool,
}

impl FileDiff {
    pub fn display_path(&self) -> String {
        match &self.old_path {
            Some(old) => format!("{} → {}", old, self.path),
            None => self.path.clone(),
        }
    }
}

pub fn build_file_diffs(repo: &gix::Repository, changes: Vec<ChangeDetached>)
                        -> Result<Vec<FileDiff>, Error> {
    let mut diffs = Vec::with_capacity(changes.len());

    for change in changes {
        let diff = match change {
            ChangeDetached::Addition { location, entry_mode, id, .. } => {
                if entry_mode.is_tree() {
                    continue;
                }
                let path = location.to_str_lossy().into_owned();
                let new = blob_text(repo, id)?;
                file_diff(path, None, DiffStatus::Added, None, new)
            },
            ChangeDetached::Deletion { location, entry_mode, id, .. } => {
                if entry_mode.is_tree() {
                    continue;
                }
                let path = location.to_str_lossy().into_owned();
                let old = blob_text(repo, id)?;
                file_diff(path, None, DiffStatus::Deleted, old, None)
            },
            ChangeDetached::Modification { location, entry_mode, previous_id, id, .. } => {
                if entry_mode.is_tree() {
                    continue;
                }
                let path = location.to_str_lossy().into_owned();
                let old = blob_text(repo, previous_id)?;
                let new = blob_text(repo, id)?;
                file_diff(path, None, DiffStatus::Modified, old, new)
            },
            ChangeDetached::Rewrite { source_location, location, source_id, id, entry_mode, .. } => {
                if entry_mode.is_tree() {
                    continue;
                }
                let path = location.to_str_lossy().into_owned();
                let old_path = source_location.to_str_lossy().into_owned();
                let old = blob_text(repo, source_id)?;
                let new = blob_text(repo, id)?;
                file_diff(path, Some(old_path), DiffStatus::Renamed, old, new)
            },
        };
        diffs.push(diff);
    }

    diffs.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(diffs)
}

/// Reads a blob, returning `None` for binary content.
fn blob_text(repo: &gix::Repository, id: gix::ObjectId) -> Result<Option<String>, Error> {
    let object = repo.find_object(id).context("can't read blob")?;
    Ok(super::decode_text(&object.data))
}

fn file_diff(path: String, old_path: Option<String>, status: DiffStatus,
             old: Option<String>, new: Option<String>) -> FileDiff {
    // A missing side means binary content on that side.
    let is_binary = match status {
        DiffStatus::Added => new.is_none(),
        DiffStatus::Deleted => old.is_none(),
        _ => old.is_none() || new.is_none(),
    };

    if is_binary {
        return FileDiff {
            path, old_path, status,
            hunks: Vec::new(),
            additions: 0,
            deletions: 0,
            is_binary: true,
        };
    }

    let old = old.unwrap_or_default();
    let new = new.unwrap_or_default();
    let hunks = compute_hunks(&old, &new);
    let additions = hunks.iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == LineKind::Added)
        .count() as u32;
    let deletions = hunks.iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.kind == LineKind::Removed)
        .count() as u32;

    FileDiff { path, old_path, status, hunks, additions, deletions, is_binary: false }
}

fn strip_terminator(line: &str) -> &str {
    line.strip_suffix('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .unwrap_or(line)
}

/// Runs the line diff and groups the changes into hunks with context, the way
/// `git diff` presents them.
pub fn compute_hunks(old: &str, new: &str) -> Vec<Hunk> {
    let input = InternedInput::new(old, new);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);

    // Same splitting as the interner, so indices line up, but without the
    // line terminators, which would otherwise be rendered.
    let old_lines: Vec<&str> = imara_diff::sources::lines(old).map(strip_terminator).collect();
    let new_lines: Vec<&str> = imara_diff::sources::lines(new).map(strip_terminator).collect();

    // Merge changes whose context windows touch, so adjacent edits share a hunk.
    let mut groups: Vec<Vec<imara_diff::Hunk>> = Vec::new();
    for hunk in diff.hunks() {
        match groups.last_mut() {
            Some(group) => {
                let previous = group.last().expect("groups are never empty");
                let gap_in_old = hunk.before.start.saturating_sub(previous.before.end);
                let gap_in_new = hunk.after.start.saturating_sub(previous.after.end);
                if gap_in_old <= 2 * CONTEXT_LINES && gap_in_new <= 2 * CONTEXT_LINES {
                    group.push(hunk);
                } else {
                    groups.push(vec![hunk]);
                }
            },
            None => groups.push(vec![hunk]),
        }
    }

    groups.into_iter()
        .map(|group| build_hunk(&group, &old_lines, &new_lines))
        .collect()
}

fn build_hunk(group: &[imara_diff::Hunk], old_lines: &[&str], new_lines: &[&str]) -> Hunk {
    let first = group.first().expect("groups are never empty");
    let last = group.last().expect("groups are never empty");

    let old_start = first.before.start.saturating_sub(CONTEXT_LINES);
    let new_start = first.after.start.saturating_sub(CONTEXT_LINES);
    let old_end = (last.before.end + CONTEXT_LINES).min(old_lines.len() as u32);
    let new_end = (last.after.end + CONTEXT_LINES).min(new_lines.len() as u32);

    let mut lines = Vec::new();
    let mut old_cursor = old_start;
    let mut new_cursor = new_start;

    for change in group {
        // Context before the change, present in both sides.
        while old_cursor < change.before.start {
            lines.push(DiffLine {
                kind: LineKind::Context,
                old_number: Some(old_cursor + 1),
                new_number: Some(new_cursor + 1),
                text: old_lines[old_cursor as usize].to_string(),
            });
            old_cursor += 1;
            new_cursor += 1;
        }
        for index in change.before.clone() {
            lines.push(DiffLine {
                kind: LineKind::Removed,
                old_number: Some(index + 1),
                new_number: None,
                text: old_lines[index as usize].to_string(),
            });
        }
        for index in change.after.clone() {
            lines.push(DiffLine {
                kind: LineKind::Added,
                old_number: None,
                new_number: Some(index + 1),
                text: new_lines[index as usize].to_string(),
            });
        }
        old_cursor = change.before.end;
        new_cursor = change.after.end;
    }

    // Trailing context after the last change.
    while old_cursor < old_end && new_cursor < new_end {
        lines.push(DiffLine {
            kind: LineKind::Context,
            old_number: Some(old_cursor + 1),
            new_number: Some(new_cursor + 1),
            text: old_lines[old_cursor as usize].to_string(),
        });
        old_cursor += 1;
        new_cursor += 1;
    }

    Hunk {
        // Git numbers hunks from 1; an empty side stays at 0.
        old_start: if old_end > old_start { old_start + 1 } else { 0 },
        old_count: old_cursor - old_start,
        new_start: if new_end > new_start { new_start + 1 } else { 0 },
        new_count: new_cursor - new_start,
        lines,
    }
}

/// Pairs removed and added lines into rows for the side-by-side view. Removed
/// and added runs within a hunk line up; leftovers get an empty counterpart.
pub fn side_by_side_rows(hunk: &Hunk) -> Vec<(Option<DiffLine>, Option<DiffLine>)> {
    let mut rows = Vec::new();
    let mut index = 0;

    while index < hunk.lines.len() {
        match hunk.lines[index].kind {
            LineKind::Context => {
                let line = hunk.lines[index].clone();
                rows.push((Some(line.clone()), Some(line)));
                index += 1;
            },
            LineKind::Removed | LineKind::Added => {
                let start = index;
                while index < hunk.lines.len() && hunk.lines[index].kind == LineKind::Removed {
                    index += 1;
                }
                let removed = &hunk.lines[start..index];
                let added_start = index;
                while index < hunk.lines.len() && hunk.lines[index].kind == LineKind::Added {
                    index += 1;
                }
                let added = &hunk.lines[added_start..index];

                for offset in 0..removed.len().max(added.len()) {
                    rows.push((removed.get(offset).cloned(), added.get(offset).cloned()));
                }
            },
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_a_single_changed_line() {
        let old = "one\ntwo\nthree\n";
        let new = "one\nTWO\nthree\n";
        let hunks = compute_hunks(old, new);

        assert_eq!(hunks.len(), 1);
        let removed: Vec<_> = hunks[0].lines.iter()
            .filter(|l| l.kind == LineKind::Removed).collect();
        let added: Vec<_> = hunks[0].lines.iter()
            .filter(|l| l.kind == LineKind::Added).collect();
        assert_eq!(removed.len(), 1);
        assert_eq!(added.len(), 1);
        assert_eq!(removed[0].text, "two");
        assert_eq!(added[0].text, "TWO");
        assert_eq!(removed[0].old_number, Some(2));
        assert_eq!(added[0].new_number, Some(2));
    }

    #[test]
    fn keeps_context_around_a_change() {
        let old: String = (1..=20).map(|n| format!("line {}\n", n)).collect();
        let new = old.replace("line 10\n", "changed\n");
        let hunks = compute_hunks(&old, &new);

        assert_eq!(hunks.len(), 1);
        let context = hunks[0].lines.iter()
            .filter(|l| l.kind == LineKind::Context).count();
        assert_eq!(context, 2 * CONTEXT_LINES as usize);
    }

    #[test]
    fn splits_distant_changes_into_separate_hunks() {
        let old: String = (1..=60).map(|n| format!("line {}\n", n)).collect();
        let new = old.replace("line 5\n", "changed 5\n")
                     .replace("line 50\n", "changed 50\n");
        let hunks = compute_hunks(&old, &new);
        assert_eq!(hunks.len(), 2);
    }

    #[test]
    fn merges_nearby_changes_into_one_hunk() {
        let old: String = (1..=30).map(|n| format!("line {}\n", n)).collect();
        let new = old.replace("line 10\n", "changed 10\n")
                     .replace("line 12\n", "changed 12\n");
        let hunks = compute_hunks(&old, &new);
        assert_eq!(hunks.len(), 1);
    }

    #[test]
    fn line_numbers_stay_consistent_after_insertions() {
        let old = "a\nb\nc\n";
        let new = "a\ninserted\nb\nc\n";
        let hunks = compute_hunks(old, new);

        let added: Vec<_> = hunks[0].lines.iter()
            .filter(|l| l.kind == LineKind::Added).collect();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].new_number, Some(2));
        assert!(added[0].old_number.is_none());

        // Context after an insertion keeps both sides' numbering.
        let trailing = hunks[0].lines.iter()
            .filter(|l| l.kind == LineKind::Context && l.text == "c")
            .next().expect("trailing context is present");
        assert_eq!(trailing.old_number, Some(3));
        assert_eq!(trailing.new_number, Some(4));
    }

    #[test]
    fn pairs_rows_for_side_by_side() {
        let old = "same\nold one\nold two\ntail\n";
        let new = "same\nnew one\ntail\n";
        let hunks = compute_hunks(old, new);
        let rows = side_by_side_rows(&hunks[0]);

        // The unmatched removal keeps a row with an empty right side.
        let unbalanced = rows.iter()
            .filter(|(left, right)| left.is_some() && right.is_none())
            .count();
        assert_eq!(unbalanced, 1);

        for (left, right) in &rows {
            if let (Some(l), Some(r)) = (left, right) {
                if l.kind == LineKind::Context {
                    assert_eq!(l.text, r.text);
                }
            }
        }
    }

    #[test]
    fn treats_content_with_nul_bytes_as_binary() {
        assert!(super::super::decode_text(b"text\n").is_some());
        assert!(super::super::decode_text(b"\x00\x01binary").is_none());
    }
}
