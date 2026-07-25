//! Navigation between screens.
//!
//! Screens send a [`NavEvent`] on their own channel rather than going through
//! the core `Event` enum, which keeps the vendored UI core free of any
//! knowledge about this app's screens.

use std::sync::mpsc::Sender;

pub type NavHub = Sender<NavEvent>;

/// What a branch picker is being opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchPurpose {
    /// Change the branch the repository screen is looking at.
    Checkout,
    /// Pick the base a branch is reviewed against.
    DiffBase,
}

/// What a diff screen should show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffSpec {
    /// Everything `branch` changes relative to `base`, via their merge base.
    Branch { base: String, branch: String },
    /// What a single commit changed relative to its first parent.
    Commit { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavEvent {
    /// Open a repository, cloning it first when it isn't on disk yet.
    OpenRepo(String),
    /// Show the branch picker for `repo`.
    ShowBranches { repo: String, purpose: BranchPurpose },
    /// A branch was chosen in the picker.
    BranchChosen { repo: String, branch: String, purpose: BranchPurpose },
    ShowLog { repo: String, rev: String },
    /// Show one commit's message and the files it touched.
    ShowCommit { repo: String, id: String },
    /// Browse the tree of `rev` at `path` (empty for the repository root).
    Browse { repo: String, rev: String, path: String },
    /// Open a file's contents at `rev`.
    OpenFile { repo: String, rev: String, path: String },
    /// Show the changed-file list for a diff.
    ShowDiff { repo: String, spec: DiffSpec },
    /// Open one file's diff, `index` into that diff's file list.
    OpenFileDiff { repo: String, spec: DiffSpec, index: usize },
    /// Fetch `repo` from its remote.
    Fetch(String),
    /// Add a repository from a URL typed on the device.
    AddRepo(String),
    Remove(String),
    /// Report progress or an error to the user.
    Notify(String),
    Back,
}
