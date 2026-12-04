use std::path::{Path, PathBuf};
use anyhow::{Error, Context};
use serde::{Serialize, Deserialize};

pub const REPOS_CONFIG_PATH: &str = "repos.toml";
pub const REPOS_DIRNAME: &str = "repos";

/// The on-disk repository list, editable over USB as `repos.toml` and written
/// back when a repository is added from the device.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ReposConfig {
    #[serde(rename = "repo")]
    pub repos: Vec<RepoEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct RepoEntry {
    /// Directory name under `repos/` and the label shown in the app.
    pub name: String,
    pub url: String,
    /// Branch a diff is taken against when none is chosen explicitly.
    pub default_base_branch: Option<String>,
}

impl Default for RepoEntry {
    fn default() -> Self {
        RepoEntry {
            name: String::new(),
            url: String::new(),
            default_base_branch: None,
        }
    }
}

impl ReposConfig {
    pub fn load<P: AsRef<Path>>(path: P) -> Result<ReposConfig, Error> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(ReposConfig::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("can't read {}", path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("can't parse {}", path.display()))
    }

    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<(), Error> {
        let path = path.as_ref();
        let text = toml::to_string(self).context("can't serialize repository list")?;
        std::fs::write(path, text)
            .with_context(|| format!("can't write {}", path.display()))?;
        Ok(())
    }

    pub fn find(&self, name: &str) -> Option<&RepoEntry> {
        self.repos.iter().find(|r| r.name == name)
    }

    /// Adds `entry`, replacing any existing repository with the same name.
    pub fn upsert(&mut self, entry: RepoEntry) {
        match self.repos.iter_mut().find(|r| r.name == entry.name) {
            Some(existing) => *existing = entry,
            None => self.repos.push(entry),
        }
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let len = self.repos.len();
        self.repos.retain(|r| r.name != name);
        self.repos.len() != len
    }
}

/// Derives a directory name from a clone URL: the last path segment without
/// its `.git` suffix, sanitized to stay a single path component. Returns
/// `None` when the URL carries no repository path.
pub fn name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');

    // Drop the scheme so the host can't be mistaken for a path segment.
    let after_scheme = trimmed.split_once("://").map(|(_, rest)| rest).unwrap_or(trimmed);

    // scp-style `git@host:owner/repo`; everything else needs a `/` path.
    let path = match after_scheme.split_once(':') {
        Some((_, rest)) => rest,
        None => after_scheme.split_once('/')?.1,
    };
    if path.is_empty() {
        return None;
    }

    let last = path.rsplit('/').next()?;
    let stem = last.strip_suffix(".git").unwrap_or(last);
    let name: String = stem.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    // `.` and `..` would escape or collide with the repositories directory.
    let name = name.trim_matches('.').to_string();
    if name.is_empty() { None } else { Some(name) }
}

pub fn repo_path(repos_dir: &Path, name: &str) -> PathBuf {
    repos_dir.join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_name_from_url() {
        assert_eq!(name_from_url("https://github.com/tahnok/eink-code-view.git").as_deref(),
                   Some("eink-code-view"));
        assert_eq!(name_from_url("https://github.com/tahnok/eink-code-view").as_deref(),
                   Some("eink-code-view"));
        assert_eq!(name_from_url("https://example.com/deep/path/repo.git/").as_deref(),
                   Some("repo"));
        assert_eq!(name_from_url("git@github.com:tahnok/eink-code-view.git").as_deref(),
                   Some("eink-code-view"));
    }

    #[test]
    fn rejects_names_that_would_escape_the_repos_directory() {
        assert_eq!(name_from_url("https://example.com/.."), None);
        assert_eq!(name_from_url("https://example.com/"), None);
    }

    #[test]
    fn upsert_replaces_by_name() {
        let mut config = ReposConfig::default();
        config.upsert(RepoEntry { name: "a".into(), url: "u1".into(), default_base_branch: None });
        config.upsert(RepoEntry { name: "a".into(), url: "u2".into(), default_base_branch: None });
        assert_eq!(config.repos.len(), 1);
        assert_eq!(config.repos[0].url, "u2");
    }

    #[test]
    fn round_trips_through_toml() {
        let mut config = ReposConfig::default();
        config.upsert(RepoEntry {
            name: "eink-code-view".into(),
            url: "https://github.com/tahnok/eink-code-view.git".into(),
            default_base_branch: Some("main".into()),
        });
        let text = toml::to_string(&config).unwrap();
        let parsed: ReposConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed.repos.len(), 1);
        assert_eq!(parsed.repos[0].default_base_branch.as_deref(), Some("main"));
    }
}
