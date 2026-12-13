use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::error::{AppError, AppResult};
use crate::project_discovery::{
    abbreviate_home, clamp_depth, detect_git_repo, display_name, home_dir, normalize_path,
    rank_projects, scan_search_paths, DiscoveredProject, GitRepoKind, ProjectEntry, ProjectMatch,
    SearchPath, DEFAULT_MAX_DEPTH,
};

const LIBRARY_FILE: &str = "repo-library.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RememberedRepo {
    pub path: String,
    pub name: String,
    pub last_opened_at: u64,
    #[serde(default)]
    pub is_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPathEntry {
    pub path: String,
    pub display_path: String,
    pub max_depth: u8,
    pub project_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectLibrary {
    pub recent: Vec<ProjectEntry>,
    pub discovered: Vec<ProjectEntry>,
    pub search_paths: Vec<SearchPathEntry>,
    pub last_scanned_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupProjectsResult {
    pub removed_recent: usize,
    pub removed_discovered: usize,
    pub library: ProjectLibrary,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepoLibrary {
    #[serde(default)]
    repos: Vec<RememberedRepo>,
    #[serde(default)]
    search_paths: Vec<SearchPath>,
    #[serde(default)]
    discovered: Vec<DiscoveredProject>,
    #[serde(default)]
    ignored_paths: Vec<String>,
    #[serde(default)]
    last_scanned_at: Option<u64>,
}

pub fn list(app: &tauri::AppHandle) -> AppResult<Vec<RememberedRepo>> {
    let path = library_path(app)?;
    let mut library = read_library(&path)?;
    sort_repos(&mut library.repos);
    Ok(library.repos)
}

pub fn snapshot(app: &tauri::AppHandle) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    snapshot_from_file(&path, home.as_deref())
}

pub fn search(app: &tauri::AppHandle, query: &str, limit: usize) -> AppResult<Vec<ProjectMatch>> {
    let path = library_path(app)?;
    let home = home_dir();
    search_in_file(&path, query, limit, home.as_deref())
}

pub fn remember(app: &tauri::AppHandle, repo_path: &Path) -> AppResult<Vec<RememberedRepo>> {
    let path = library_path(app)?;
    remember_in_file(&path, repo_path, now_millis())
}

pub fn forget(app: &tauri::AppHandle, repo_path: &Path) -> AppResult<Vec<RememberedRepo>> {
    let path = library_path(app)?;
    forget_in_file(&path, repo_path)
}

pub fn ignore_discovered(app: &tauri::AppHandle, repo_path: &Path) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    ignore_discovered_in_file(&path, repo_path, home.as_deref())
}

pub fn discover(app: &tauri::AppHandle) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    discover_in_file(&path, now_millis(), home.as_deref())
}

pub fn add_search_path(
    app: &tauri::AppHandle,
    root: &Path,
    max_depth: Option<u8>,
) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    add_search_path_in_file(&path, root, max_depth, now_millis(), home.as_deref())
}

pub fn remove_search_path(app: &tauri::AppHandle, root: &Path) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    remove_search_path_in_file(&path, root, now_millis(), home.as_deref())
}

pub fn set_search_path_depth(
    app: &tauri::AppHandle,
    root: &Path,
    max_depth: u8,
) -> AppResult<ProjectLibrary> {
    let path = library_path(app)?;
    let home = home_dir();
    set_search_path_depth_in_file(&path, root, max_depth, now_millis(), home.as_deref())
}

pub fn cleanup(app: &tauri::AppHandle) -> AppResult<CleanupProjectsResult> {
    let path = library_path(app)?;
    let home = home_dir();
    cleanup_in_file(&path, home.as_deref())
}

fn snapshot_from_file(path: &Path, home: Option<&str>) -> AppResult<ProjectLibrary> {
    let library = read_library(path)?;
    Ok(build_snapshot(&library, home))
}

fn search_in_file(
    path: &Path,
    query: &str,
    limit: usize,
    home: Option<&str>,
) -> AppResult<Vec<ProjectMatch>> {
    let snapshot = snapshot_from_file(path, home)?;
    let mut all = Vec::with_capacity(snapshot.recent.len() + snapshot.discovered.len());
    all.extend(snapshot.recent);
    all.extend(snapshot.discovered);
    Ok(rank_projects(&all, query, limit))
}

fn build_snapshot(library: &RepoLibrary, home: Option<&str>) -> ProjectLibrary {
    let mut repos = library.repos.clone();
    sort_repos(&mut repos);

    let discovered_worktree: HashMap<&str, bool> = library
        .discovered
        .iter()
        .map(|d| (d.path.as_str(), d.is_worktree))
        .collect();

    let mut recent_paths: HashSet<String> = HashSet::with_capacity(repos.len());
    let recent: Vec<ProjectEntry> = repos
        .into_iter()
        .map(|repo| {
            let is_worktree = repo.is_worktree
                || discovered_worktree
                    .get(repo.path.as_str())
                    .copied()
                    .unwrap_or(false);
            recent_paths.insert(repo.path.clone());
            ProjectEntry {
                display_path: abbreviate_home(&repo.path, home),
                path: repo.path,
                name: repo.name,
                recent: true,
                last_opened_at: Some(repo.last_opened_at),
                is_worktree,
            }
        })
        .collect();

    let ignored: HashSet<&str> = library.ignored_paths.iter().map(String::as_str).collect();
    let mut discovered_sorted = library.discovered.clone();
    discovered_sorted.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });

    let mut discovered: Vec<ProjectEntry> = Vec::new();
    let mut seen_discovered: HashSet<String> = HashSet::new();
    for item in &discovered_sorted {
        if ignored.contains(item.path.as_str()) || recent_paths.contains(&item.path) {
            continue;
        }
        if seen_discovered.insert(item.path.clone()) {
            discovered.push(ProjectEntry {
                display_path: abbreviate_home(&item.path, home),
                path: item.path.clone(),
                name: item.name.clone(),
                recent: false,
                last_opened_at: None,
                is_worktree: item.is_worktree,
            });
        }
    }

    let search_paths: Vec<SearchPathEntry> = library
        .search_paths
        .iter()
        .map(|root| {
            let root_path = Path::new(&root.path);
            let project_count = discovered_sorted
                .iter()
                .filter(|d| !ignored.contains(d.path.as_str()))
                .filter(|d| Path::new(&d.path).starts_with(root_path))
                .count();
            SearchPathEntry {
                display_path: abbreviate_home(&root.path, home),
                path: root.path.clone(),
                max_depth: clamp_depth(root.max_depth),
                project_count,
            }
        })
        .collect();

    ProjectLibrary {
        recent,
        discovered,
        search_paths,
        last_scanned_at: library.last_scanned_at,
    }
}

fn forget_in_file(path: &Path, repo_path: &Path) -> AppResult<Vec<RememberedRepo>> {
    let mut library = read_library(path)?;
    let normalized = normalize_path(repo_path);
    library
        .repos
        .retain(|repo| normalize_path(Path::new(&repo.path)) != normalized);
    sort_repos(&mut library.repos);
    write_library(path, &library)?;
    Ok(library.repos)
}

fn ignore_discovered_in_file(
    path: &Path,
    repo_path: &Path,
    home: Option<&str>,
) -> AppResult<ProjectLibrary> {
    let mut library = read_library(path)?;
    let normalized = normalize_path(repo_path);
    if !library
        .ignored_paths
        .iter()
        .any(|p| normalize_path(Path::new(p)) == normalized)
    {
        library.ignored_paths.push(normalized.clone());
    }
    library
        .discovered
        .retain(|repo| normalize_path(Path::new(&repo.path)) != normalized);
    write_library(path, &library)?;
    Ok(build_snapshot(&library, home))
}

fn discover_in_file(
    library_path: &Path,
    scanned_at: u64,
    home: Option<&str>,
) -> AppResult<ProjectLibrary> {
    let initial = read_library(library_path)?;
    let ignored: HashSet<String> = initial
        .ignored_paths
        .iter()
        .map(|p| normalize_path(Path::new(p)))
        .collect();
    let scanned = scan_search_paths(&initial.search_paths, &ignored);

    // Re-read before persisting so concurrent `remember` calls aren't overwritten.
    let mut latest = read_library(library_path)?;
    let latest_ignored: HashSet<String> = latest
        .ignored_paths
        .iter()
        .map(|p| normalize_path(Path::new(p)))
        .collect();
    latest.discovered = scanned
        .into_iter()
        .filter(|d| !latest_ignored.contains(&d.path))
        .collect();
    latest.last_scanned_at = Some(scanned_at);
    write_library(library_path, &latest)?;
    Ok(build_snapshot(&latest, home))
}

fn add_search_path_in_file(
    library_path: &Path,
    root: &Path,
    max_depth: Option<u8>,
    scanned_at: u64,
    home: Option<&str>,
) -> AppResult<ProjectLibrary> {
    let canonical = root
        .canonicalize()
        .map_err(|_| AppError::Repo(format!("directory does not exist: {}", root.display())))?;
    if !canonical.is_dir() {
        return Err(AppError::Repo(format!(
            "not a directory: {}",
            canonical.display()
        )));
    }
    let normalized = canonical.to_string_lossy().into_owned();
    let depth = clamp_depth(max_depth.unwrap_or(DEFAULT_MAX_DEPTH));

    let mut library = read_library(library_path)?;
    if let Some(existing) = library
        .search_paths
        .iter_mut()
        .find(|p| normalize_path(Path::new(&p.path)) == normalized)
    {
        existing.path = normalized;
        if max_depth.is_some() {
            existing.max_depth = depth;
        }
    } else {
        library.search_paths.push(SearchPath {
            path: normalized,
            max_depth: depth,
        });
    }
    library
        .search_paths
        .sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
    write_library(library_path, &library)?;
    discover_in_file(library_path, scanned_at, home)
}

fn remove_search_path_in_file(
    library_path: &Path,
    root: &Path,
    scanned_at: u64,
    home: Option<&str>,
) -> AppResult<ProjectLibrary> {
    let mut library = read_library(library_path)?;
    let normalized = normalize_path(root);
    library
        .search_paths
        .retain(|p| normalize_path(Path::new(&p.path)) != normalized);
    write_library(library_path, &library)?;
    discover_in_file(library_path, scanned_at, home)
}

fn set_search_path_depth_in_file(
    library_path: &Path,
    root: &Path,
    max_depth: u8,
    scanned_at: u64,
    home: Option<&str>,
) -> AppResult<ProjectLibrary> {
    let mut library = read_library(library_path)?;
    let normalized = normalize_path(root);
    let depth = clamp_depth(max_depth);
    let Some(entry) = library
        .search_paths
        .iter_mut()
        .find(|p| normalize_path(Path::new(&p.path)) == normalized)
    else {
        return Err(AppError::Repo(format!(
            "search path not configured: {}",
            root.display()
        )));
    };
    entry.max_depth = depth;
    write_library(library_path, &library)?;
    discover_in_file(library_path, scanned_at, home)
}

fn cleanup_in_file(library_path: &Path, home: Option<&str>) -> AppResult<CleanupProjectsResult> {
    let mut library = read_library(library_path)?;
    let removed_recent_paths: HashSet<String> = library
        .repos
        .iter()
        .filter(|repo| detect_git_repo(Path::new(&repo.path)).is_none())
        .map(|repo| repo.path.clone())
        .collect();
    library
        .repos
        .retain(|repo| !removed_recent_paths.contains(&repo.path));
    let removed_recent = removed_recent_paths.len();

    let mut removed_discovered = 0;
    library.discovered.retain(|repo| {
        if detect_git_repo(Path::new(&repo.path)).is_some() {
            true
        } else {
            if !removed_recent_paths.contains(&repo.path) {
                removed_discovered += 1;
            }
            false
        }
    });

    library
        .ignored_paths
        .retain(|path| detect_git_repo(Path::new(path)).is_some());

    sort_repos(&mut library.repos);
    write_library(library_path, &library)?;
    Ok(CleanupProjectsResult {
        removed_recent,
        removed_discovered,
        library: build_snapshot(&library, home),
    })
}

fn library_path(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Repo(format!("failed to resolve app data directory: {e}")))?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(LIBRARY_FILE))
}

fn remember_in_file(
    library_path: &Path,
    repo_path: &Path,
    last_opened_at: u64,
) -> AppResult<Vec<RememberedRepo>> {
    let mut library = read_library(library_path)?;
    let normalized = normalize_path(repo_path);
    let name = display_name(repo_path);
    let is_worktree = detect_git_repo(repo_path) == Some(GitRepoKind::Worktree);
    library
        .repos
        .retain(|repo| normalize_path(Path::new(&repo.path)) != normalized);
    // Explicitly opening a previously ignored project brings it back.
    library
        .ignored_paths
        .retain(|p| normalize_path(Path::new(p)) != normalized);
    library.repos.push(RememberedRepo {
        path: normalized,
        name,
        last_opened_at,
        is_worktree,
    });
    sort_repos(&mut library.repos);
    write_library(library_path, &library)?;
    Ok(library.repos)
}

fn read_library(path: &Path) -> AppResult<RepoLibrary> {
    if !path.exists() {
        return Ok(RepoLibrary::default());
    }
    let json = std::fs::read_to_string(path)?;
    if json.trim().is_empty() {
        return Ok(RepoLibrary::default());
    }
    Ok(serde_json::from_str(&json)?)
}

fn write_library(path: &Path, library: &RepoLibrary) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::storage::write(path, &serde_json::to_vec_pretty(library)?)
}

fn sort_repos(repos: &mut [RememberedRepo]) {
    repos.sort_by(|a, b| {
        b.last_opened_at
            .cmp(&a.last_opened_at)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn make_repo(path: &Path) {
        fs::create_dir_all(path.join(".git")).unwrap();
    }

    #[test]
    fn remembers_repos_most_recent_first() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("repo-library.json");
        remember_in_file(&library, Path::new("/tmp/one"), 10).unwrap();
        let repos = remember_in_file(&library, Path::new("/tmp/two"), 20).unwrap();
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].name, "two");
        assert_eq!(repos[1].name, "one");
    }

    #[test]
    fn updates_existing_repo_instead_of_duplicating() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("repo-library.json");
        remember_in_file(&library, Path::new("/tmp/one"), 10).unwrap();
        let repos = remember_in_file(&library, Path::new("/tmp/one"), 20).unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].last_opened_at, 20);
    }

    #[test]
    fn forgetting_an_entry_preserves_the_other_repositories_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let one = dir.path().join("one");
        let two = dir.path().join("two");
        remember_in_file(&path, &one, 10).unwrap();
        remember_in_file(&path, &two, 20).unwrap();
        let repos = forget_in_file(&path, &one).unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "two");
        let before = std::fs::read(&path).unwrap();
        forget_in_file(&path, &one).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(read_library(&path).unwrap().repos.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_canonical_paths_identify_the_same_recent_repository() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("project");
        std::fs::create_dir(&repo).unwrap();
        let alias = dir.path().join("alias");
        symlink(&repo, &alias).unwrap();
        let path = dir.path().join("library.json");
        remember_in_file(&path, &repo, 10).unwrap();
        let repos = remember_in_file(&path, &alias, 20).unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].path, repo.to_str().unwrap());
        assert!(forget_in_file(&path, &alias).unwrap().is_empty());
    }

    #[test]
    fn absent_and_blank_library_storage_are_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        assert!(read_library(&path).unwrap().repos.is_empty());
        std::fs::write(&path, " \n\t").unwrap();
        assert!(read_library(&path).unwrap().repos.is_empty());
    }

    #[test]
    fn corrupt_libraries_are_reported_and_preserved_by_remember_and_forget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        for json in ["{", "not JSON", "{\"repos\":42}"] {
            std::fs::write(&path, json).unwrap();
            assert!(read_library(&path).is_err());
            assert!(remember_in_file(&path, Path::new("project"), 10).is_err());
            assert!(forget_in_file(&path, Path::new("project")).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), json);
        }
    }

    #[test]
    fn storage_failures_are_errors_and_equal_timestamps_sort_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        remember_in_file(&path, Path::new("zeta"), 10).unwrap();
        let repos = remember_in_file(&path, Path::new("Alpha"), 10).unwrap();
        assert_eq!(
            repos
                .iter()
                .map(|repo| repo.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Alpha", "zeta"]
        );
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "keep").unwrap();
        assert!(remember_in_file(&blocker.join("library.json"), Path::new("project"), 10).is_err());
        assert_eq!(std::fs::read_to_string(blocker).unwrap(), "keep");
    }

    #[test]
    fn legacy_library_json_deserializes_with_empty_search_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo-library.json");
        fs::write(
            &path,
            r#"{"repos":[{"path":"/tmp/alpha","name":"alpha","lastOpenedAt":42}]}"#,
        )
        .unwrap();
        let snap = snapshot_from_file(&path, Some("/tmp")).unwrap();
        assert_eq!(snap.recent.len(), 1);
        assert_eq!(snap.recent[0].display_path, "~/alpha");
        assert!(!snap.recent[0].is_worktree);
        assert!(snap.discovered.is_empty());
        assert!(snap.search_paths.is_empty());
    }

    #[test]
    fn search_paths_discover_dedup_ignore_and_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("repo-library.json");
        let root = dir.path().join("dev");
        let one = root.join("one");
        let two = root.join("sub/two");
        let deep = root.join("a/b/c/deep");
        make_repo(&one);
        make_repo(&two);
        make_repo(&deep);

        // Depth 2 discovers `one` and `two`, not `deep`.
        let snap = add_search_path_in_file(&lib, &root, Some(2), 100, None).unwrap();
        assert_eq!(snap.search_paths.len(), 1);
        assert_eq!(snap.search_paths[0].max_depth, 2);
        assert_eq!(snap.search_paths[0].project_count, 2);
        assert_eq!(
            snap.discovered
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["one", "two"]
        );

        // Remembering `one` moves it from discovered to recent without duplication.
        remember_in_file(&lib, &one, 200).unwrap();
        let snap = snapshot_from_file(&lib, None).unwrap();
        assert_eq!(snap.recent.len(), 1);
        assert_eq!(snap.recent[0].name, "one");
        assert_eq!(
            snap.discovered
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["two"]
        );

        // Ignoring `two` hides it even across rescans.
        ignore_discovered_in_file(&lib, &two, None).unwrap();
        let snap = discover_in_file(&lib, 300, None).unwrap();
        assert!(snap.discovered.is_empty());

        // Increasing depth to 4 discovers `deep`.
        let snap = set_search_path_depth_in_file(&lib, &root, 4, 400, None).unwrap();
        assert_eq!(
            snap.discovered
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["deep"]
        );

        // Fuzzy search finds across recent + discovered.
        let hits = search_in_file(&lib, "deep", 10, None).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "deep");

        // Deleting `one` and running cleanup removes it from recent.
        fs::remove_dir_all(&one).unwrap();
        let cleaned = cleanup_in_file(&lib, None).unwrap();
        assert_eq!(cleaned.removed_recent, 1);
        assert_eq!(cleaned.removed_discovered, 0);
        assert!(cleaned.library.recent.is_empty());

        // Removing the search root clears discovered repos from that root.
        let snap = remove_search_path_in_file(&lib, &root, 500, None).unwrap();
        assert!(snap.search_paths.is_empty());
        assert!(snap.discovered.is_empty());
    }
}
