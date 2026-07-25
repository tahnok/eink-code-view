//! Exercises the git layer against a fixture repository built with the real
//! `git` binary, so the model is checked against git's own behavior.

use std::path::Path;
use std::process::Command;
use codeview::git::{Repo, DiffStatus, LineKind};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .status()
        .expect("git is available");
    assert!(status.success(), "git {:?} failed", args);
}

/// Builds a repository with a `main` branch and a `feature` branch that forked
/// from it, plus a commit landed on `main` after the fork.
fn fixture(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--initial-branch=main", "--quiet"]);

    std::fs::write(dir.join("alpha.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-m", "Initial commit", "--quiet"]);

    git(dir, &["checkout", "-b", "feature", "--quiet"]);
    std::fs::write(dir.join("alpha.txt"), "one\nTWO\nthree\n").unwrap();
    std::fs::write(dir.join("added.txt"), "brand new\n").unwrap();
    std::fs::remove_file(dir.join("src/main.rs")).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-m", "Feature work\n\nWith a body.", "--quiet"]);

    // A commit only on main, after the fork point.
    git(dir, &["checkout", "main", "--quiet"]);
    std::fs::write(dir.join("only-on-main.txt"), "main moved on\n").unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-m", "Main moves on", "--quiet"]);
}

fn open_fixture(name: &str) -> (tempdir::TempDir, Repo) {
    let tmp = tempdir::TempDir::new(name).unwrap();
    let path = tmp.path().join("repo");
    fixture(&path);
    let repo = Repo::open("fixture", &path).unwrap();
    (tmp, repo)
}

#[test]
fn lists_branches_and_head() {
    let (_tmp, repo) = open_fixture("branches");

    let names: Vec<String> = repo.branches().unwrap().into_iter().map(|b| b.name).collect();
    assert!(names.contains(&"main".to_string()), "got {:?}", names);
    assert!(names.contains(&"feature".to_string()), "got {:?}", names);
    assert_eq!(repo.head_branch().unwrap(), "main");
}

#[test]
fn walks_commit_log_newest_first() {
    let (_tmp, repo) = open_fixture("log");

    let commits = repo.log("main", 0, 10).unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].summary, "Main moves on");
    assert_eq!(commits[1].summary, "Initial commit");
    assert_eq!(commits[0].author, "Test");

    // Paging skips from the newest end.
    let page = repo.log("main", 1, 10).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].summary, "Initial commit");
}

#[test]
fn browses_trees_at_a_commit() {
    let (_tmp, repo) = open_fixture("tree");

    let root = repo.list_tree("main", "").unwrap();
    let names: Vec<&str> = root.iter().map(|e| e.name.as_str()).collect();
    // Directories sort before files.
    assert_eq!(names.first(), Some(&"src"));
    assert!(root.iter().find(|e| e.name == "src").unwrap().is_dir);
    assert!(names.contains(&"alpha.txt"));

    let src = repo.list_tree("main", "src").unwrap();
    assert_eq!(src.len(), 1);
    assert_eq!(src[0].path, "src/main.rs");
    assert!(!src[0].is_dir);

    // The file deleted on `feature` is still present on `main`.
    let content = repo.file_content("main", "src/main.rs").unwrap();
    assert_eq!(content.as_deref(), Some("fn main() {}\n"));
    assert!(repo.file_content("feature", "src/main.rs").is_err());
}

#[test]
fn diffs_a_branch_against_its_merge_base() {
    let (_tmp, repo) = open_fixture("branch-diff");

    let diffs = repo.diff_against_base("main", "feature").unwrap();
    let paths: Vec<&str> = diffs.iter().map(|d| d.path.as_str()).collect();

    // Only what the feature branch changed; the commit landed on main after
    // the fork must not appear.
    assert!(!paths.contains(&"only-on-main.txt"),
            "merge-base diff leaked a base-only change: {:?}", paths);
    assert_eq!(paths, vec!["added.txt", "alpha.txt", "src/main.rs"]);

    let added = diffs.iter().find(|d| d.path == "added.txt").unwrap();
    assert_eq!(added.status, DiffStatus::Added);
    assert_eq!(added.additions, 1);

    let deleted = diffs.iter().find(|d| d.path == "src/main.rs").unwrap();
    assert_eq!(deleted.status, DiffStatus::Deleted);
    assert_eq!(deleted.deletions, 1);

    let modified = diffs.iter().find(|d| d.path == "alpha.txt").unwrap();
    assert_eq!(modified.status, DiffStatus::Modified);
    assert_eq!(modified.additions, 1);
    assert_eq!(modified.deletions, 1);

    let lines = &modified.hunks[0].lines;
    let removed = lines.iter().find(|l| l.kind == LineKind::Removed).unwrap();
    let inserted = lines.iter().find(|l| l.kind == LineKind::Added).unwrap();
    assert_eq!(removed.text, "two");
    assert_eq!(inserted.text, "TWO");
}

#[test]
fn diffs_two_branches_directly() {
    let (_tmp, repo) = open_fixture("two-branch-diff");

    // A direct diff, unlike the merge-base one, does report the base-only file.
    let diffs = repo.diff_commits("main", "feature").unwrap();
    let paths: Vec<&str> = diffs.iter().map(|d| d.path.as_str()).collect();
    assert!(paths.contains(&"only-on-main.txt"), "got {:?}", paths);
}

#[test]
fn diffs_a_single_commit_against_its_parent() {
    let (_tmp, repo) = open_fixture("commit-diff");

    let diffs = repo.diff_commit("feature").unwrap();
    let paths: Vec<&str> = diffs.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(paths, vec!["added.txt", "alpha.txt", "src/main.rs"]);
}

#[test]
fn diffs_the_root_commit_as_all_additions() {
    let (_tmp, repo) = open_fixture("root-commit");

    let commits = repo.log("main", 0, 10).unwrap();
    let root = commits.last().unwrap();
    let diffs = repo.diff_commit(&root.id).unwrap();

    assert!(!diffs.is_empty());
    assert!(diffs.iter().all(|d| d.status == DiffStatus::Added),
            "root commit should be all additions");
}
