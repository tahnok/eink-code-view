//! Navigation state shared by the device binary and the emulator: it owns the
//! repository store and turns [`NavEvent`]s into screens.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use anyhow::Error;

use plato_core::geom::Rectangle;
use plato_core::view::{View, RenderQueue};
use plato_core::context::Context;

use crate::git::{Repo, ReposConfig, RepoEntry, FileDiff};
use crate::git::config::{REPOS_CONFIG_PATH, REPOS_DIRNAME, name_from_url, repo_path};
use crate::nav::{NavEvent, NavHub, BranchPurpose, DiffSpec};
use crate::views::home::Home;
use crate::views::repo::RepoScreen;
use crate::views::file::FileView;
use crate::views::diff::DiffView;
use crate::views::screens;

/// Where repository data lives, relative to the app's working directory.
pub struct Store {
    pub config_path: PathBuf,
    pub repos_dir: PathBuf,
    pub config: ReposConfig,
    /// The branch each repository is currently looking at.
    checked_out: std::collections::HashMap<String, String>,
}

impl Store {
    pub fn load<P: AsRef<Path>>(root: P) -> Result<Store, Error> {
        let root = root.as_ref();
        let config_path = root.join(REPOS_CONFIG_PATH);
        let repos_dir = root.join(REPOS_DIRNAME);
        let config = ReposConfig::load(&config_path)?;
        Ok(Store {
            config_path,
            repos_dir,
            config,
            checked_out: std::collections::HashMap::new(),
        })
    }

    pub fn path_of(&self, name: &str) -> PathBuf {
        repo_path(&self.repos_dir, name)
    }

    pub fn is_cloned(&self, name: &str) -> bool {
        self.path_of(name).exists()
    }

    /// Which repositories exist on disk, in `config` order.
    pub fn cloned_flags(&self) -> Vec<bool> {
        self.config.repos.iter().map(|r| self.is_cloned(&r.name)).collect()
    }

    pub fn open(&self, name: &str) -> Result<Repo, Error> {
        Repo::open(name, self.path_of(name))
    }

    /// The branch a repository is looking at: the last one chosen this
    /// session, otherwise its HEAD.
    pub fn branch_of(&mut self, name: &str) -> Result<String, Error> {
        if let Some(branch) = self.checked_out.get(name) {
            return Ok(branch.clone());
        }
        let branch = self.open(name)?.head_branch()?;
        self.checked_out.insert(name.to_string(), branch.clone());
        Ok(branch)
    }

    pub fn set_branch(&mut self, name: &str, branch: String) {
        self.checked_out.insert(name.to_string(), branch);
    }

    pub fn default_base_of(&self, name: &str) -> Option<String> {
        self.config.find(name).and_then(|e| e.default_base_branch.clone())
    }

    /// Registers a URL and returns the entry's name.
    pub fn add(&mut self, url: &str) -> Result<String, Error> {
        let name = name_from_url(url)
            .ok_or_else(|| anyhow::anyhow!("can't derive a repository name from {}", url))?;
        self.config.upsert(RepoEntry {
            name: name.clone(),
            url: url.to_string(),
            default_base_branch: None,
        });
        self.config.save(&self.config_path)?;
        Ok(name)
    }

    pub fn clone_repo(&self, name: &str, should_interrupt: &AtomicBool) -> Result<(), Error> {
        let entry = self.config.find(name)
            .ok_or_else(|| anyhow::anyhow!("{} is not in repos.toml", name))?;
        std::fs::create_dir_all(&self.repos_dir)?;
        Repo::clone(&entry.url, self.path_of(name), should_interrupt)?;
        Ok(())
    }
}

/// Resolves the files a diff covers.
pub fn diff_files(repo: &Repo, spec: &DiffSpec) -> Result<Vec<FileDiff>, Error> {
    match spec {
        DiffSpec::Branch { base, branch } => repo.diff_against_base(base, branch),
        DiffSpec::Commit { id } => repo.diff_commit(id),
    }
}

fn diff_title(spec: &DiffSpec) -> (String, String) {
    match spec {
        DiffSpec::Branch { base, branch } =>
            (branch.clone(), format!("against {}", base)),
        DiffSpec::Commit { id } =>
            ("Commit".to_string(), id[..id.len().min(8)].to_string()),
    }
}

/// What handling a navigation event produced.
pub enum Transition {
    /// Push a new screen onto the history.
    Push(Box<dyn View>),
    /// Replace the current screen without growing the history, used when a
    /// choice re-renders the screen that asked for it.
    Replace(Box<dyn View>),
    /// Pop back to the previous screen.
    Back,
    /// Show a message; the current screen stays.
    Notify(String),
    Nothing,
}

/// Turns one navigation event into a screen transition. Errors become
/// notifications so a bad repository can't take the app down.
pub fn handle_nav(event: NavEvent, rect: Rectangle, store: &mut Store, nav: &NavHub,
                  rq: &mut RenderQueue, context: &mut Context) -> Transition {
    match try_handle_nav(event, rect, store, nav, rq, context) {
        Ok(transition) => transition,
        Err(error) => Transition::Notify(format!("{:#}", error)),
    }
}

fn try_handle_nav(event: NavEvent, rect: Rectangle, store: &mut Store, nav: &NavHub,
                  rq: &mut RenderQueue, context: &mut Context) -> Result<Transition, Error> {
    match event {
        NavEvent::OpenRepo(name) => {
            // The first tap clones: Fetch lives on the screen below this one,
            // so there is nowhere else to start the initial clone from.
            if !store.is_cloned(&name) {
                store.clone_repo(&name, &AtomicBool::new(false))?;
            }
            let branch = store.branch_of(&name)?;
            let base = store.default_base_of(&name);
            Ok(Transition::Push(Box::new(RepoScreen::new(
                rect, name, branch, base, nav.clone(), rq))))
        },

        NavEvent::ShowBranches { repo, purpose } => {
            let handle = store.open(&repo)?;
            let branches = handle.branches()?;
            let current = store.branch_of(&repo)?;
            Ok(Transition::Push(Box::new(screens::branches(
                rect, repo, branches, &current, purpose, nav.clone(), rq))))
        },

        NavEvent::BranchChosen { repo, branch, purpose } => match purpose {
            BranchPurpose::Checkout => {
                store.set_branch(&repo, branch.clone());
                let base = store.default_base_of(&repo);
                // Replace the picker so Back returns to the repository screen.
                Ok(Transition::Replace(Box::new(RepoScreen::new(
                    rect, repo, branch, base, nav.clone(), rq))))
            },
            BranchPurpose::DiffBase => {
                let current = store.branch_of(&repo)?;
                let spec = DiffSpec::Branch { base: branch, branch: current };
                let handle = store.open(&repo)?;
                let diffs = diff_files(&handle, &spec)?;
                let (title, subtitle) = diff_title(&spec);
                Ok(Transition::Replace(Box::new(screens::diff_files(
                    rect, repo, spec, title, subtitle, diffs, nav.clone(), rq))))
            },
        },

        NavEvent::ShowLog { repo, rev } => {
            let handle = store.open(&repo)?;
            // One screenful is plenty deep for review on a device this size.
            let commits = handle.log(&rev, 0, 200)?;
            Ok(Transition::Push(Box::new(screens::log(
                rect, repo, rev, commits, nav.clone(), rq))))
        },

        NavEvent::ShowCommit { repo, id } => {
            let handle = store.open(&repo)?;
            let commit = handle.commit(&id)?;
            let diffs = handle.diff_commit(&id)?;
            Ok(Transition::Push(Box::new(screens::commit(
                rect, repo, commit, diffs, nav.clone(), rq))))
        },

        NavEvent::Browse { repo, rev, path } => {
            let handle = store.open(&repo)?;
            let entries = handle.list_tree(&rev, &path)?;
            Ok(Transition::Push(Box::new(screens::browser(
                rect, repo, rev, path, entries, nav.clone(), rq))))
        },

        NavEvent::OpenFile { repo, rev, path } => {
            let handle = store.open(&repo)?;
            match handle.file_content(&rev, &path)? {
                Some(content) => Ok(Transition::Push(Box::new(FileView::new(
                    rect, repo, rev, path, content, rq, context)))),
                None => Ok(Transition::Notify(format!("{} is a binary file", path))),
            }
        },

        NavEvent::ShowDiff { repo, spec } => {
            let handle = store.open(&repo)?;
            let diffs = diff_files(&handle, &spec)?;
            let (title, subtitle) = diff_title(&spec);
            Ok(Transition::Push(Box::new(screens::diff_files(
                rect, repo, spec, title, subtitle, diffs, nav.clone(), rq))))
        },

        NavEvent::OpenFileDiff { repo, spec, index } => {
            let handle = store.open(&repo)?;
            let mut diffs = diff_files(&handle, &spec)?;
            if index >= diffs.len() {
                return Ok(Transition::Notify("That file is no longer in the diff".to_string()));
            }
            let diff = diffs.remove(index);
            Ok(Transition::Push(Box::new(DiffView::new(
                rect, repo, diff, rq, context))))
        },

        NavEvent::Fetch(name) => {
            let interrupt = AtomicBool::new(false);
            if store.is_cloned(&name) {
                store.open(&name)?.fetch(&interrupt)?;
                Ok(Transition::Notify(format!("Fetched {}", name)))
            } else {
                store.clone_repo(&name, &interrupt)?;
                Ok(Transition::Notify(format!("Cloned {}", name)))
            }
        },

        NavEvent::AddRepo(url) => {
            let name = store.add(&url)?;
            Ok(Transition::Notify(format!("Added {} — tap it to clone", name)))
        },

        NavEvent::Remove(name) => {
            let path = store.path_of(&name);
            if path.exists() {
                std::fs::remove_dir_all(&path)?;
            }
            store.config.remove(&name);
            store.config.save(&store.config_path)?;
            Ok(Transition::Notify(format!("Removed {}", name)))
        },

        NavEvent::Notify(message) => Ok(Transition::Notify(message)),
        NavEvent::Back => Ok(Transition::Back),
    }
}

/// Builds the first screen.
pub fn home(rect: Rectangle, store: &Store, nav: &NavHub, rq: &mut RenderQueue) -> Home {
    Home::new(rect, store.config.repos.clone(), store.cloned_flags(), nav.clone(), rq)
}
