use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};

pub const DEFAULT_MAX_DEPTH: u8 = 3;
pub const MIN_MAX_DEPTH: u8 = 1;
pub const MAX_MAX_DEPTH: u8 = 8;

/// Directory names skipped while walking search roots so discovery stays fast
/// even when a broad folder is added.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "venv",
    "__pycache__",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPath {
    pub path: String,
    #[serde(default = "default_max_depth")]
    pub max_depth: u8,
}

fn default_max_depth() -> u8 {
    DEFAULT_MAX_DEPTH
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredProject {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub is_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEntry {
    pub path: String,
    pub name: String,
    pub display_path: String,
    pub recent: bool,
    pub last_opened_at: Option<u64>,
    pub is_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMatch {
    pub path: String,
    pub name: String,
    pub display_path: String,
    pub recent: bool,
    pub last_opened_at: Option<u64>,
    pub is_worktree: bool,
    pub score: u32,
    /// Char indices in `display_path` that matched the query.
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitRepoKind {
    Standard,
    Worktree,
}

pub fn clamp_depth(depth: u8) -> u8 {
    depth.clamp(MIN_MAX_DEPTH, MAX_MAX_DEPTH)
}

/// Detect whether `dir` is a git working tree (standard `.git/` directory or a
/// linked worktree `.git` file pointing at a gitdir). Bare repositories do not
/// have a `.git` entry and return `None`.
pub fn detect_git_repo(dir: &Path) -> Option<GitRepoKind> {
    let git_path = dir.join(".git");
    let meta = fs::metadata(&git_path).ok()?;
    if meta.is_dir() {
        return Some(GitRepoKind::Standard);
    }
    if meta.is_file() {
        let file = File::open(&git_path).ok()?;
        let mut line = String::new();
        let mut reader = BufReader::new(file);
        if reader.read_line(&mut line).ok()? > 0 && line.trim_start().starts_with("gitdir:") {
            return Some(GitRepoKind::Worktree);
        }
    }
    None
}

/// Canonicalize `path` when it exists on disk, falling back to the raw path.
pub fn normalize_path(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

pub fn display_name(repo_path: &Path) -> String {
    repo_path
        .file_name()
        .or_else(|| repo_path.file_stem())
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("repo")
        .to_string()
}

/// Abbreviate `home` prefix to `~` for compact display and path-aware fuzzy matching.
pub fn abbreviate_home(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty()) else {
        return path.to_string();
    };
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return path.to_string();
    }
    if path == home {
        return "~".to_string();
    }
    if let Some(rest) = path.strip_prefix(home) {
        if rest.starts_with('/') {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

pub fn home_dir() -> Option<String> {
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| normalize_path(Path::new(&h)))
}

/// Scan every configured search root up to its `max_depth`, stopping recursion at
/// the first `.git` directory/file (standard Projectile behavior). Returns
/// deduplicated, name-sorted projects excluding `ignored_paths`.
pub fn scan_search_paths(
    search_paths: &[SearchPath],
    ignored_paths: &HashSet<String>,
) -> Vec<DiscoveredProject> {
    let mut found: Vec<DiscoveredProject> = Vec::new();
    let mut seen_repos: HashSet<String> = HashSet::new();

    for root in search_paths {
        let root_path = PathBuf::from(&root.path);
        let Ok(canonical_root) = root_path.canonicalize() else {
            continue;
        };
        if !canonical_root.is_dir() {
            continue;
        }
        let max_depth = clamp_depth(root.max_depth);
        let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
        walk_dir(
            &canonical_root,
            0,
            max_depth,
            &mut visited_dirs,
            &mut seen_repos,
            ignored_paths,
            &mut found,
        );
    }

    found.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    found
}

fn walk_dir(
    dir: &Path,
    depth: u8,
    max_depth: u8,
    visited_dirs: &mut HashSet<PathBuf>,
    seen_repos: &mut HashSet<String>,
    ignored_paths: &HashSet<String>,
    found: &mut Vec<DiscoveredProject>,
) {
    let canonical = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    if !visited_dirs.insert(canonical.clone()) {
        return;
    }

    if let Some(kind) = detect_git_repo(&canonical) {
        let path = canonical.to_string_lossy().into_owned();
        if !ignored_paths.contains(&path) && seen_repos.insert(path.clone()) {
            found.push(DiscoveredProject {
                name: display_name(&canonical),
                path,
                is_worktree: kind == GitRepoKind::Worktree,
            });
        }
        // Standard Projectile behavior: stop descending once a nested git repo is found.
        // At depth 0 (the explicitly configured search root itself), keep descending so a
        // `.git` at the root (e.g. an umbrella repo or stray `git init`) never hides the
        // repositories inside it.
        if depth > 0 {
            return;
        }
    }

    if depth >= max_depth {
        return;
    }

    let Ok(read_dir) = fs::read_dir(&canonical) else {
        return;
    };

    for entry in read_dir.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with('.') || SKIP_DIRS.contains(&name_str) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let is_dir = if file_type.is_symlink() {
            entry.path().metadata().map(|m| m.is_dir()).unwrap_or(false)
        } else {
            file_type.is_dir()
        };
        if !is_dir {
            continue;
        }
        walk_dir(
            &entry.path(),
            depth + 1,
            max_depth,
            visited_dirs,
            seen_repos,
            ignored_paths,
            found,
        );
    }
}

/// Small boost for recently opened projects so close fuzzy scores prefer repos the
/// user actively works in without overriding clearly stronger filename matches.
const RECENT_SCORE_BOOST: u32 = 24;

/// Fuzzy-rank all known projects (`recent` + `discovered`) against `query` using
/// nucleo's path matcher over `display_path`. An empty query returns recent repos
/// first (in recency order) followed by discovered repos (alphabetical).
pub fn rank_projects(entries: &[ProjectEntry], query: &str, limit: usize) -> Vec<ProjectMatch> {
    let query = query.trim();
    if query.is_empty() {
        return entries
            .iter()
            .take(limit)
            .map(|entry| ProjectMatch {
                path: entry.path.clone(),
                name: entry.name.clone(),
                display_path: entry.display_path.clone(),
                recent: entry.recent,
                last_opened_at: entry.last_opened_at,
                is_worktree: entry.is_worktree,
                score: 0,
                indices: Vec::new(),
            })
            .collect();
    }

    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut haystack_buf: Vec<char> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut matches: Vec<(u32, ProjectMatch)> = Vec::new();

    for entry in entries {
        indices.clear();
        let haystack = Utf32Str::new(&entry.display_path, &mut haystack_buf);
        if let Some(score) = pattern.indices(haystack, &mut matcher, &mut indices) {
            let mut idx = indices.clone();
            idx.sort_unstable();
            idx.dedup();
            let sort_score = if entry.recent {
                score.saturating_add(RECENT_SCORE_BOOST)
            } else {
                score
            };
            matches.push((
                sort_score,
                ProjectMatch {
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    display_path: entry.display_path.clone(),
                    recent: entry.recent,
                    last_opened_at: entry.last_opened_at,
                    is_worktree: entry.is_worktree,
                    score,
                    indices: idx,
                },
            ));
        }
    }

    matches.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| b.recent.cmp(&a.recent))
            .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
            .then_with(|| a.name.len().cmp(&b.name.len()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    matches.truncate(limit);
    matches.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_git_dir(path: &Path) {
        fs::create_dir_all(path.join(".git")).unwrap();
    }

    fn make_worktree(path: &Path, gitdir: &str) {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join(".git"), format!("gitdir: {gitdir}\n")).unwrap();
    }

    #[test]
    fn discovers_repos_and_worktrees_and_stops_at_first_git() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // Depth 1 standard repo with a nested git repo inside (must be pruned).
        let alpha = root.join("alpha");
        make_git_dir(&alpha);
        make_git_dir(&alpha.join("nested-sub"));

        // Depth 2 linked worktree.
        let wt = root.join("work/alpha-wt");
        make_worktree(&wt, "/tmp/main/.git/worktrees/alpha-wt");

        // Hidden dir, noise dirs, bare repo, invalid .git file — all skipped.
        make_git_dir(&root.join(".hidden/secret"));
        make_git_dir(&root.join("node_modules/pkg"));
        make_git_dir(&root.join("target/cached-repo"));
        fs::create_dir_all(root.join("bare.git/objects")).unwrap();
        fs::write(root.join("bare.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::create_dir_all(root.join("not-a-repo")).unwrap();
        fs::write(root.join("not-a-repo/.git"), "not a gitdir pointer\n").unwrap();

        let search = vec![SearchPath {
            path: root.to_string_lossy().into_owned(),
            max_depth: 3,
        }];
        let found = scan_search_paths(&search, &HashSet::new());

        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "alpha");
        assert!(!found[0].is_worktree);
        assert_eq!(found[1].name, "alpha-wt");
        assert!(found[1].is_worktree);
    }

    #[test]
    fn descends_into_search_root_even_when_root_has_git() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // The search root itself has a `.git` dir, plus child repos (one with a nested repo).
        make_git_dir(root);
        let alpha = root.join("projects/alpha");
        make_git_dir(&alpha);
        make_git_dir(&alpha.join("nested-sub"));
        let beta = root.join("beta");
        make_git_dir(&beta);

        let search = vec![SearchPath {
            path: root.to_string_lossy().into_owned(),
            max_depth: 3,
        }];
        let found = scan_search_paths(&search, &HashSet::new());
        let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"alpha"), "expected alpha in {names:?}");
        assert!(names.contains(&"beta"), "expected beta in {names:?}");
        assert!(
            !names.contains(&"nested-sub"),
            "nested repo inside discovered project must still be pruned: {names:?}"
        );
        assert_eq!(found.len(), 3);

        // Ignoring the root itself still discovers child repositories inside it.
        let mut ignored = HashSet::new();
        ignored.insert(normalize_path(root));
        let found_without_root = scan_search_paths(&search, &ignored);
        assert_eq!(
            found_without_root
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha", "beta"]
        );
    }

    #[test]
    fn respects_max_depth_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        make_git_dir(&root.join("d1"));
        make_git_dir(&root.join("a/d2"));
        make_git_dir(&root.join("a/b/d3"));

        let depth1 = scan_search_paths(
            &[SearchPath {
                path: root.to_string_lossy().into_owned(),
                max_depth: 1,
            }],
            &HashSet::new(),
        );
        assert_eq!(
            depth1.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["d1"]
        );

        let depth2 = scan_search_paths(
            &[SearchPath {
                path: root.to_string_lossy().into_owned(),
                max_depth: 2,
            }],
            &HashSet::new(),
        );
        assert_eq!(
            depth2.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["d1", "d2"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn deduplicates_symlinks_and_avoids_cycles() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let repo = root.join("real/project");
        make_git_dir(&repo);
        symlink(&repo, root.join("alias")).unwrap();
        symlink(root, root.join("real/loop")).unwrap();

        let found = scan_search_paths(
            &[SearchPath {
                path: root.to_string_lossy().into_owned(),
                max_depth: 4,
            }],
            &HashSet::new(),
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "project");
    }

    #[test]
    fn excludes_ignored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("keep");
        let skip = dir.path().join("skip");
        make_git_dir(&keep);
        make_git_dir(&skip);

        let mut ignored = HashSet::new();
        ignored.insert(normalize_path(&skip));
        let found = scan_search_paths(
            &[SearchPath {
                path: dir.path().to_string_lossy().into_owned(),
                max_depth: 2,
            }],
            &ignored,
        );
        assert_eq!(
            found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["keep"]
        );
    }

    #[test]
    fn fuzzy_ranking_matches_name_and_path_and_preserves_empty_order() {
        let entries = vec![
            ProjectEntry {
                path: "/home/u/dev/review-me".into(),
                name: "review-me".into(),
                display_path: "~/dev/review-me".into(),
                recent: true,
                last_opened_at: Some(200),
                is_worktree: false,
            },
            ProjectEntry {
                path: "/home/u/work/billing-api".into(),
                name: "billing-api".into(),
                display_path: "~/work/billing-api".into(),
                recent: false,
                last_opened_at: None,
                is_worktree: false,
            },
            ProjectEntry {
                path: "/home/u/dev/revenue-service".into(),
                name: "revenue-service".into(),
                display_path: "~/dev/revenue-service".into(),
                recent: false,
                last_opened_at: None,
                is_worktree: false,
            },
        ];

        let empty = rank_projects(&entries, "", 10);
        assert_eq!(
            empty.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            vec!["review-me", "billing-api", "revenue-service"]
        );

        let by_name = rank_projects(&entries, "rev", 10);
        assert_eq!(by_name[0].name, "review-me");
        assert!(!by_name[0].indices.is_empty());

        let by_path = rank_projects(&entries, "work bill", 10);
        assert_eq!(
            by_path.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            vec!["billing-api"]
        );
    }

    #[test]
    fn abbreviates_home_prefix_cleanly() {
        assert_eq!(abbreviate_home("/home/u", Some("/home/u")), "~");
        assert_eq!(
            abbreviate_home("/home/u/dev/app", Some("/home/u")),
            "~/dev/app"
        );
        assert_eq!(
            abbreviate_home("/home/user2/app", Some("/home/u")),
            "/home/user2/app"
        );
    }
}
