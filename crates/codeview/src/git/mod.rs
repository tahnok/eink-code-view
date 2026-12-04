pub mod config;
pub mod diff;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use anyhow::{Error, Context, anyhow};
use gix::bstr::ByteSlice;

pub use config::{ReposConfig, RepoEntry};
pub use diff::{FileDiff, DiffStatus, Hunk, DiffLine, LineKind};

/// A commit as shown in the log and commit detail screens.
#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub id: String,
    pub summary: String,
    pub message: String,
    pub author: String,
    /// Author time, seconds since the epoch, for display.
    pub time: i64,
}

impl CommitInfo {
    pub fn short_id(&self) -> &str {
        &self.id[..self.id.len().min(8)]
    }
}

/// One entry of a tree listing, used by the file browser.
#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

/// A named reference the user can pick as a branch or diff base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRef {
    /// Display name, e.g. `main` or `origin/main`.
    pub name: String,
    /// Full ref name, e.g. `refs/heads/main`.
    pub full_name: String,
    pub is_remote: bool,
}

/// An opened repository. Objects are read directly, so no worktree is
/// checked out; clones are bare to save space and time on the device.
pub struct Repo {
    pub name: String,
    repo: gix::Repository,
}

impl Repo {
    pub fn open<P: AsRef<Path>>(name: &str, path: P) -> Result<Repo, Error> {
        let repo = gix::open(path.as_ref())
            .with_context(|| format!("can't open repository at {}", path.as_ref().display()))?;
        Ok(Repo { name: name.to_string(), repo })
    }

    /// Clones `url` into `path` as a bare repository. `should_interrupt` lets
    /// the caller cancel a long clone from another thread.
    pub fn clone<P: AsRef<Path>>(url: &str, path: P, should_interrupt: &AtomicBool)
                                 -> Result<PathBuf, Error> {
        let path = path.as_ref();
        if path.exists() {
            return Err(anyhow!("{} already exists", path.display()));
        }
        std::fs::create_dir_all(path)
            .with_context(|| format!("can't create {}", path.display()))?;

        let mut prepare = gix::prepare_clone_bare(url, path)
            .with_context(|| format!("can't prepare clone of {}", url))?;
        let (repo, _outcome) = prepare
            .fetch_only(gix::progress::Discard, should_interrupt)
            .with_context(|| format!("can't clone {}", url))?;

        // A bare clone leaves no default branch configured; remember the
        // remote's HEAD so the app has a branch to open.
        if let Ok(Some(name)) = remote_head_branch(&repo) {
            set_head_symbolic(&repo, &name).ok();
        }

        Ok(path.to_path_buf())
    }

    /// Fetches all refs from `origin`, updating remote-tracking branches.
    pub fn fetch(&self, should_interrupt: &AtomicBool) -> Result<(), Error> {
        let remote = self.repo
            .find_default_remote(gix::remote::Direction::Fetch)
            .ok_or_else(|| anyhow!("{} has no remote to fetch from", self.name))?
            .context("can't resolve the default remote")?;

        remote.connect(gix::remote::Direction::Fetch)
            .context("can't connect to the remote")?
            .prepare_fetch(gix::progress::Discard, Default::default())
            .context("can't prepare the fetch")?
            .receive(gix::progress::Discard, should_interrupt)
            .context("can't receive objects from the remote")?;

        Ok(())
    }

    /// Lists local and remote-tracking branches, local ones first.
    pub fn branches(&self) -> Result<Vec<BranchRef>, Error> {
        let platform = self.repo.references().context("can't read references")?;
        let mut locals = Vec::new();
        let mut remotes = Vec::new();

        for reference in platform.prefixed("refs/heads/").context("can't list local branches")?.flatten() {
            let full_name = reference.name().as_bstr().to_str_lossy().into_owned();
            let name = full_name.trim_start_matches("refs/heads/").to_string();
            locals.push(BranchRef { name, full_name, is_remote: false });
        }

        for reference in platform.prefixed("refs/remotes/").context("can't list remote branches")?.flatten() {
            let full_name = reference.name().as_bstr().to_str_lossy().into_owned();
            let name = full_name.trim_start_matches("refs/remotes/").to_string();
            // `origin/HEAD` is a pointer, not a branch the user can pick.
            if name.ends_with("/HEAD") {
                continue;
            }
            remotes.push(BranchRef { name, full_name, is_remote: true });
        }

        locals.sort_by(|a, b| a.name.cmp(&b.name));
        remotes.sort_by(|a, b| a.name.cmp(&b.name));
        locals.extend(remotes);
        Ok(locals)
    }

    /// The branch HEAD points at, falling back to the first branch available.
    pub fn head_branch(&self) -> Result<String, Error> {
        if let Ok(Some(name)) = self.repo.head_name() {
            return Ok(name.as_bstr().to_str_lossy().trim_start_matches("refs/heads/").to_string());
        }
        self.branches()?
            .into_iter()
            .next()
            .map(|b| b.name)
            .ok_or_else(|| anyhow!("{} has no branches", self.name))
    }

    /// Resolves a revision (branch name, tag, or hex id) to a commit id.
    pub fn resolve(&self, rev: &str) -> Result<gix::ObjectId, Error> {
        let id = self.repo.rev_parse_single(rev)
            .with_context(|| format!("can't resolve {}", rev))?;
        let commit = id.object().context("can't read object")?
            .peel_to_commit().with_context(|| format!("{} is not a commit", rev))?;
        Ok(commit.id)
    }

    /// Walks history from `rev`, newest first, returning at most `limit`
    /// commits starting at `skip`.
    pub fn log(&self, rev: &str, skip: usize, limit: usize) -> Result<Vec<CommitInfo>, Error> {
        let start = self.resolve(rev)?;
        let walk = self.repo.rev_walk([start])
            .all().context("can't walk history")?;

        let mut commits = Vec::with_capacity(limit);
        for info in walk.skip(skip).take(limit) {
            let info = info.context("can't read commit while walking history")?;
            let commit = self.repo.find_commit(info.id).context("can't find commit")?;
            commits.push(commit_info(&commit)?);
        }
        Ok(commits)
    }

    pub fn commit(&self, rev: &str) -> Result<CommitInfo, Error> {
        let id = self.resolve(rev)?;
        let commit = self.repo.find_commit(id).context("can't find commit")?;
        commit_info(&commit)
    }

    /// Lists the entries of `path` (empty for the root) at `rev`, directories
    /// first, then files, each alphabetically.
    pub fn list_tree(&self, rev: &str, path: &str) -> Result<Vec<TreeEntry>, Error> {
        let id = self.resolve(rev)?;
        let commit = self.repo.find_commit(id).context("can't find commit")?;
        let root = commit.tree().context("can't read the commit's tree")?;

        let tree = if path.is_empty() {
            root
        } else {
            let entry = root.lookup_entry_by_path(path)
                .with_context(|| format!("can't look up {}", path))?
                .ok_or_else(|| anyhow!("{} does not exist at {}", path, rev))?;
            entry.object().context("can't read object")?
                 .try_into_tree().map_err(|_| anyhow!("{} is not a directory", path))?
        };

        let mut entries = Vec::new();
        for entry in tree.iter() {
            let entry = entry.context("can't decode tree entry")?;
            let name = entry.filename().to_str_lossy().into_owned();
            let child_path = if path.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", path, name)
            };
            entries.push(TreeEntry {
                name,
                path: child_path,
                is_dir: entry.mode().is_tree(),
            });
        }

        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(entries)
    }

    /// Reads a blob at `rev`. Returns `None` when the content is binary.
    pub fn file_content(&self, rev: &str, path: &str) -> Result<Option<String>, Error> {
        let id = self.resolve(rev)?;
        let commit = self.repo.find_commit(id).context("can't find commit")?;
        let tree = commit.tree().context("can't read the commit's tree")?;
        let entry = tree.lookup_entry_by_path(path)
            .with_context(|| format!("can't look up {}", path))?
            .ok_or_else(|| anyhow!("{} does not exist at {}", path, rev))?;
        let blob = entry.object().context("can't read object")?
            .try_into_blob().map_err(|_| anyhow!("{} is not a file", path))?;
        Ok(decode_text(&blob.data))
    }

    /// Changed files between two commits, as `git diff a b` would report them.
    pub fn diff_commits(&self, old_rev: &str, new_rev: &str) -> Result<Vec<FileDiff>, Error> {
        let old_id = self.resolve(old_rev)?;
        let new_id = self.resolve(new_rev)?;
        self.diff_ids(old_id, new_id)
    }

    /// Changed files a branch introduces relative to `base`, comparing against
    /// their merge base so commits landed on `base` since the branch forked
    /// are not reported as changes (what a pull request shows).
    pub fn diff_against_base(&self, base_rev: &str, branch_rev: &str) -> Result<Vec<FileDiff>, Error> {
        let base_id = self.resolve(base_rev)?;
        let branch_id = self.resolve(branch_rev)?;
        let merge_base = self.repo.merge_base(base_id, branch_id)
            .map(|id| id.detach())
            // Unrelated histories have no merge base; fall back to a plain diff.
            .unwrap_or(base_id);
        self.diff_ids(merge_base, branch_id)
    }

    /// Changes a commit introduced relative to its first parent. The root
    /// commit diffs against the empty tree, so every file reads as added.
    pub fn diff_commit(&self, rev: &str) -> Result<Vec<FileDiff>, Error> {
        let id = self.resolve(rev)?;
        let commit = self.repo.find_commit(id).context("can't find commit")?;
        let parent = commit.parent_ids().next().map(|p| p.detach());
        match parent {
            Some(parent) => self.diff_ids(parent, id),
            None => self.diff_to_empty(id),
        }
    }

    fn diff_ids(&self, old_id: gix::ObjectId, new_id: gix::ObjectId) -> Result<Vec<FileDiff>, Error> {
        let old_tree = self.repo.find_commit(old_id).context("can't find commit")?
            .tree().context("can't read tree")?;
        let new_tree = self.repo.find_commit(new_id).context("can't find commit")?
            .tree().context("can't read tree")?;
        let changes = self.repo.diff_tree_to_tree(&old_tree, &new_tree, None)
            .context("can't diff trees")?;
        diff::build_file_diffs(&self.repo, changes)
    }

    fn diff_to_empty(&self, new_id: gix::ObjectId) -> Result<Vec<FileDiff>, Error> {
        let new_tree = self.repo.find_commit(new_id).context("can't find commit")?
            .tree().context("can't read tree")?;
        let changes = self.repo.diff_tree_to_tree(None, &new_tree, None)
            .context("can't diff trees")?;
        diff::build_file_diffs(&self.repo, changes)
    }
}

fn commit_info(commit: &gix::Commit<'_>) -> Result<CommitInfo, Error> {
    let message = commit.message_raw()
        .map(|m| m.to_str_lossy().into_owned())
        .unwrap_or_default();
    let summary = message.lines().next().unwrap_or("").trim().to_string();
    let author = commit.author()
        .map(|a| a.name.to_str_lossy().into_owned())
        .unwrap_or_default();
    let time = commit.time().map(|t| t.seconds).unwrap_or(0);
    Ok(CommitInfo {
        id: commit.id().to_hex().to_string(),
        summary,
        message,
        author,
        time,
    })
}

/// The branch `origin/HEAD` points at, discovered during a bare clone.
fn remote_head_branch(repo: &gix::Repository) -> Result<Option<String>, Error> {
    let platform = repo.references()?;
    for reference in platform.prefixed("refs/remotes/origin/")?.flatten() {
        let name = reference.name().as_bstr().to_str_lossy().into_owned();
        if name.ends_with("/HEAD") {
            if let Some(target) = reference.target().try_name() {
                let target = target.as_bstr().to_str_lossy().into_owned();
                if let Some(branch) = target.rsplit('/').next() {
                    return Ok(Some(branch.to_string()));
                }
            }
        }
    }
    Ok(None)
}

fn set_head_symbolic(repo: &gix::Repository, branch: &str) -> Result<(), Error> {
    let head_path = repo.path().join("HEAD");
    std::fs::write(head_path, format!("ref: refs/heads/{}\n", branch))?;
    Ok(())
}

/// Decodes blob data as UTF-8, treating content with NUL bytes as binary.
pub fn decode_text(data: &[u8]) -> Option<String> {
    if data.contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(data).into_owned())
}
