//! Builds the app's list screens from git data.

use plato_core::geom::Rectangle;
use plato_core::view::RenderQueue;

use crate::git::{BranchRef, CommitInfo, TreeEntry, FileDiff};
use crate::nav::{NavEvent, NavHub, BranchPurpose, DiffSpec};
use super::list::ListItem;
use super::listscreen::{ListScreen, Row};

/// The branch picker, used both for switching branches and for choosing the
/// base a branch is reviewed against.
pub fn branches(rect: Rectangle, repo: String, branches: Vec<BranchRef>, current: &str,
                purpose: BranchPurpose, nav: NavHub, rq: &mut RenderQueue) -> ListScreen {
    let title = repo.clone();
    let subtitle = match purpose {
        BranchPurpose::Checkout => "Switch branch".to_string(),
        BranchPurpose::DiffBase => format!("Review {} against…", current),
    };

    let rows = branches.into_iter().map(|branch| {
        let mut item = ListItem::new(branch.name.clone());
        if branch.name == current {
            item = item.secondary("current");
        } else if branch.is_remote {
            item = item.secondary("remote");
        }
        Row::new(item, NavEvent::BranchChosen {
            repo: repo.clone(),
            branch: branch.name,
            purpose: purpose.clone(),
        })
    }).collect();

    ListScreen::new(rect, title, Some(subtitle), placeholder(rows, "No branches"), nav, rq)
}

/// The file browser for one directory of a tree.
pub fn browser(rect: Rectangle, repo: String, rev: String, path: String,
               entries: Vec<TreeEntry>, nav: NavHub, rq: &mut RenderQueue) -> ListScreen {
    let subtitle = if path.is_empty() {
        format!("{} · /", rev)
    } else {
        format!("{} · /{}", rev, path)
    };

    let rows = entries.into_iter().map(|entry| {
        let item = ListItem::new(entry.name.clone())
            .marker(if entry.is_dir { "▸" } else { " " });
        let event = if entry.is_dir {
            NavEvent::Browse { repo: repo.clone(), rev: rev.clone(), path: entry.path }
        } else {
            NavEvent::OpenFile { repo: repo.clone(), rev: rev.clone(), path: entry.path }
        };
        Row::new(item, event)
    }).collect();

    ListScreen::new(rect, repo, Some(subtitle), placeholder(rows, "Empty directory"), nav, rq)
}

/// The commit log for a branch.
pub fn log(rect: Rectangle, repo: String, rev: String, commits: Vec<CommitInfo>,
           nav: NavHub, rq: &mut RenderQueue) -> ListScreen {
    let rows = commits.into_iter().map(|commit| {
        let item = ListItem::new(commit.summary.clone())
            .secondary(format!("{} · {}", commit.short_id(), short_date(commit.time)));
        Row::new(item, NavEvent::ShowCommit { repo: repo.clone(), id: commit.id })
    }).collect();

    ListScreen::new(rect, repo, Some(format!("Commits on {}", rev)),
                    placeholder(rows, "No commits"), nav, rq)
}

/// One commit: its message, then the files it touched.
pub fn commit(rect: Rectangle, repo: String, commit: CommitInfo, diffs: Vec<FileDiff>,
              nav: NavHub, rq: &mut RenderQueue) -> ListScreen {
    let spec = DiffSpec::Commit { id: commit.id.clone() };
    let mut rows = Vec::new();

    // The message body, if any, above the file list.
    let body: Vec<&str> = commit.message.lines().skip(1)
        .skip_while(|l| l.trim().is_empty())
        .collect();
    for line in body {
        if !line.trim().is_empty() {
            rows.push(Row::inert(ListItem::new(line.trim()).dimmed(true)));
        }
    }

    rows.extend(file_rows(&repo, &spec, diffs));

    let subtitle = format!("{} · {} · {}", commit.short_id(), commit.author,
                           short_date(commit.time));
    ListScreen::new(rect, commit.summary.clone(), Some(subtitle),
                    placeholder(rows, "No changes"), nav, rq)
}

/// The changed-file list of a diff.
pub fn diff_files(rect: Rectangle, repo: String, spec: DiffSpec, title: String,
                  subtitle: String, diffs: Vec<FileDiff>, nav: NavHub,
                  rq: &mut RenderQueue) -> ListScreen {
    let rows = file_rows(&repo, &spec, diffs);
    ListScreen::new(rect, title, Some(subtitle),
                    placeholder(rows, "No changes"), nav, rq)
}

fn file_rows(repo: &str, spec: &DiffSpec, diffs: Vec<FileDiff>) -> Vec<Row> {
    diffs.into_iter().enumerate().map(|(index, diff)| {
        let counts = if diff.is_binary {
            "binary".to_string()
        } else {
            format!("+{} -{}", diff.additions, diff.deletions)
        };
        let item = ListItem::new(diff.display_path())
            .marker(diff.status.letter().to_string())
            .secondary(counts);
        Row::new(item, NavEvent::OpenFileDiff {
            repo: repo.to_string(),
            spec: spec.clone(),
            index,
        })
    }).collect()
}

/// Substitutes a single inert row when a list would otherwise be empty, so
/// the screen explains itself instead of showing a blank page.
fn placeholder(rows: Vec<Row>, message: &str) -> Vec<Row> {
    if rows.is_empty() {
        vec![Row::inert(ListItem::new(message).dimmed(true))]
    } else {
        rows
    }
}

/// Formats a commit timestamp as `YYYY-MM-DD`.
fn short_date(seconds: i64) -> String {
    use plato_core::chrono::{TimeZone, Local};
    Local.timestamp_opt(seconds, 0).single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "unknown".to_string())
}
