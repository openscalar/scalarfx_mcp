//! Live Agent Skills registry.
//!
//! The scalarfx Agent Skills (`SKILL.md` documents) live in a public GitHub
//! repo (default `openscalar/scalarfx_skills`). The `list_skills` /
//! `get_skill` tools fetch them live with a TTL cache, so MCP clients can
//! browse and load skills without installing anything locally. No scalarfx
//! API key is involved — skills are public documentation, not user data.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One skill as advertised by `list_skills`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SkillMeta {
    /// Skill directory name, e.g. `scalarfx-setup`.
    pub name: String,
    /// One-line description from the SKILL.md frontmatter.
    pub description: String,
}

/// One skill document as returned by `get_skill`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SkillContent {
    /// Skill directory name.
    pub name: String,
    /// Repo-relative path of the served file.
    pub path: String,
    /// Raw file content (markdown).
    pub content: String,
}

/// One indexed skill.
#[derive(Clone)]
struct Entry {
    name: String,
    description: String,
}

/// The last successfully fetched index, with its age.
struct Cache {
    fetched_at: Instant,
    entries: Vec<Entry>,
}

/// Fetches skill documents from a GitHub repo, caching the index for `ttl`.
pub struct SkillRegistry {
    repo: String,
    /// Explicit git ref; `None` resolves the repo's default branch.
    git_ref: Option<String>,
    ttl: Duration,
    http: reqwest::Client,
    cache: Mutex<Option<Cache>>,
}

impl SkillRegistry {
    pub fn new(repo: &str, git_ref: Option<&str>, ttl: Duration) -> Self {
        Self {
            repo: repo.to_string(),
            git_ref: git_ref.map(str::to_string),
            ttl,
            http: reqwest::Client::builder()
                .user_agent("scalarfx_mcp")
                .timeout(Duration::from_secs(20))
                .build()
                .expect("reqwest client"),
            cache: Mutex::new(None),
        }
    }

    /// The git ref to serve: the configured one, or the repo's default branch.
    async fn current_ref(&self) -> anyhow::Result<String> {
        if let Some(r) = &self.git_ref {
            return Ok(r.clone());
        }
        let url = format!("https://api.github.com/repos/{}", self.repo);
        let meta: serde_json::Value = self
            .http
            .get(url)
            .send()
            .await
            .context("GitHub repo metadata request failed")?
            .error_for_status()
            .context("GitHub repo metadata returned an error status")?
            .json()
            .await
            .context("GitHub repo metadata unreadable")?;
        meta["default_branch"]
            .as_str()
            .map(String::from)
            .context("repo metadata has no default_branch")
    }

    /// The skill index (name + description). Refreshed from GitHub when the
    /// cache is stale; a fetch failure serves the stale cache when one
    /// exists, otherwise propagates the error.
    pub async fn list(&self) -> anyhow::Result<Vec<SkillMeta>> {
        if let Some(metas) = self.fresh() {
            return Ok(metas);
        }
        match self.fetch_index().await {
            Ok(entries) => {
                *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cache {
                    fetched_at: Instant::now(),
                    entries,
                });
                Ok(to_metas(&self.entries()))
            }
            Err(e) => match self.stale() {
                Some(entries) => Ok(to_metas(&entries)),
                None => Err(e),
            },
        }
    }

    /// Fetch one file of a skill: `SKILL.md` (`path` = None) or a file inside
    /// the skill directory (e.g. `references/indicators.md`). The skill must
    /// exist in the index; the path is validated (no traversal, skill
    /// directories only).
    pub async fn get(&self, name: &str, path: Option<&str>) -> anyhow::Result<SkillContent> {
        let repo_path = join_path(name, path)?;
        if !self.list().await?.iter().any(|m| m.name == name) {
            bail!("unknown skill {name:?} — call list_skills for the available names");
        }
        let git_ref = self.current_ref().await?;
        let content = self.fetch_raw(&repo_path, &git_ref).await?;
        Ok(SkillContent {
            name: name.to_string(),
            path: repo_path,
            content,
        })
    }

    /// Cached entries when fresh enough to serve.
    fn fresh(&self) -> Option<Vec<SkillMeta>> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let cache = cache.as_ref()?;
        if cache.fetched_at.elapsed() < self.ttl {
            Some(to_metas(&cache.entries))
        } else {
            None
        }
    }

    /// Cached entries regardless of age (fallback when a refresh fails).
    fn stale(&self) -> Option<Vec<Entry>> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|c| c.entries.clone())
    }

    fn entries(&self) -> Vec<Entry> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|c| c.entries.clone())
            .unwrap_or_default()
    }

    /// The repo tree filtered to `skills/*/SKILL.md`, each with its
    /// frontmatter parsed.
    async fn fetch_index(&self) -> anyhow::Result<Vec<Entry>> {
        let git_ref = self.current_ref().await?;
        let url = format!(
            "https://api.github.com/repos/{}/git/trees/{}?recursive=1",
            self.repo, git_ref
        );
        let tree: serde_json::Value = self
            .http
            .get(url)
            .send()
            .await
            .context("GitHub API request failed")?
            .error_for_status()
            .context("GitHub API returned an error status")?
            .json()
            .await
            .context("GitHub API returned unreadable JSON")?;

        let mut paths: Vec<&str> = tree["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|node| node["path"].as_str())
            .filter(|p| p.starts_with("skills/") && p.ends_with("/SKILL.md"))
            .collect();
        paths.sort();

        let mut entries = Vec::with_capacity(paths.len());
        for path in paths {
            let raw = self.fetch_raw(path, &git_ref).await?;
            let (name, description) = parse_frontmatter(&raw)
                .with_context(|| format!("{path}: missing or malformed frontmatter"))?;
            entries.push(Entry { name, description });
        }
        Ok(entries)
    }

    async fn fetch_raw(&self, repo_path: &str, git_ref: &str) -> anyhow::Result<String> {
        let url = format!(
            "https://raw.githubusercontent.com/{}/{}/{}",
            self.repo, git_ref, repo_path
        );
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .with_context(|| format!("fetching {repo_path} from GitHub"))?;
        if !resp.status().is_success() {
            bail!("GitHub returned {} for {repo_path}", resp.status());
        }
        resp.text().await.context("unreadable response body")
    }
}

fn to_metas(entries: &[Entry]) -> Vec<SkillMeta> {
    entries
        .iter()
        .map(|e| SkillMeta {
            name: e.name.clone(),
            description: e.description.clone(),
        })
        .collect()
}

/// Validate a skill name: a plain slug (`scalarfx-setup`). Rejects anything
/// with path separators, dots, or uppercase — the name is only ever used to
/// build a repo path, so this is the traversal guard.
pub fn validate_name(name: &str) -> anyhow::Result<()> {
    let ok = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(anyhow!(
            "invalid skill name {name:?}: expected a slug like `scalarfx-setup`"
        ))
    }
}

/// Build the repo path for a skill file. `path` (when given) must be a
/// relative in-skill path (`references/indicators.md`); traversal, absolute
/// paths, and empty segments are rejected.
pub fn join_path(name: &str, path: Option<&str>) -> anyhow::Result<String> {
    validate_name(name)?;
    let mut full = format!("skills/{name}/");
    if let Some(p) = path {
        let segments: Vec<&str> = p.split('/').collect();
        let clean = !p.is_empty()
            && !p.starts_with('/')
            && !p.contains('\\')
            && !p.contains(':')
            && segments
                .iter()
                .all(|s| !s.is_empty() && *s != "." && *s != "..");
        if !clean {
            bail!("invalid path {p:?}: expected a relative path like `references/indicators.md`");
        }
        full.push_str(p);
    } else {
        full.push_str("SKILL.md");
    }
    Ok(full)
}

/// Parse the YAML frontmatter of a SKILL.md: `---\nname: ...\n...description: ...\n---\n`.
/// Returns `(name, description)`; `None` when the frontmatter is missing or
/// lacks either field. Values are single-line (the skills keep descriptions
/// on one line); surrounding quotes are stripped.
pub fn parse_frontmatter(md: &str) -> Option<(String, String)> {
    let rest = md.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let block = rest.get(1..end)?;
    let mut name: Option<String> = None;
    let mut description: Option<String> = None;
    for line in block.lines() {
        if let Some(v) = line.strip_prefix("name:")
            && name.is_none()
        {
            name = Some(unquote(v));
        } else if let Some(v) = line.strip_prefix("description:")
            && description.is_none()
        {
            description = Some(unquote(v));
        }
    }
    Some((name?, description?))
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '"' || c == '\'').to_string()
}
