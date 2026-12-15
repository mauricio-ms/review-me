# Projects: recent and discovered

> `C-x p p` switches to any repository you've opened or that review-me found in the
> folders you told it to watch, as Projectile does. Search folders are scanned for git
> repositories and worktrees in the background. The project list is kept in one file in
> the app's data folder, never inside a repository.

## What happens

- **`C-x p p`** (`M-x projects`) opens a fuzzy search over every known project: recent
  ones first, most recent at the top, then discovered ones in alphabetical order. Typing
  matches the path (`rev me` finds `~/projects/review-me`), with recent projects ranked a
  little higher. `RET` opens the project.
- **`C-d`** forgets a recent project, or hides a discovered one so later scans skip it.
  **`M-r`** rescans the search folders.
- **`M-x project-paths`** lists the search folders, each with its depth and how many
  projects it holds. `+` / `-` change the depth (1 to 8, 3 by default), `C-d` removes a
  folder, `M-r` rescans, and `RET` adds one through the [folder
  browser](start-screen.md).
- **Discovery** walks each search folder down to its depth and stops at the first `.git`
  it meets (a repository's own subfolders aren't searched), except at the search folder
  itself. A `.git` there, such as an umbrella repository, doesn't hide the repositories
  inside. Linked worktrees count, marked `worktree`. Hidden folders and `node_modules`,
  `target`, `dist`, `build`, `vendor`, `venv` and `__pycache__` are skipped. Symlinks
  are followed once, so a link loop doesn't trap the scan, and a repository reached two
  ways is listed once.
- **`M-x discover-projects`** rescans. Opening `C-x p p` or the start screen also
  rescans quietly in the background, after showing the cached list at once.
- **`M-x cleanup-projects`** removes the repositories that no longer exist from the
  recent and discovered lists, and says how many it removed.
- **Where it's kept:** `repo-library.json` in the app's data folder
  (`~/.local/share/io.github.mauricio-ms.review-me/`). A corrupt file is reported and left
  as it is, never overwritten.

## How it works

1. **The library.** `repo_library.rs` reads and writes `RepoLibrary`: `repos` (recent,
   with when each was last opened), `searchPaths` (folder and `maxDepth`), the cached
   `discovered` projects, `ignoredPaths`, and `lastScannedAt`. Each operation reads the
   file, changes it and writes it back atomically (`storage::write`).
2. **Remembering.** `open_repo` calls `repo_library::remember` with the repository's
   root. A failure to remember is logged and doesn't stop the repository from opening.
   Paths are canonical, so a symlinked path and its target are one entry.
3. **Scanning.** `project_discovery::scan_search_paths` walks each root with `walk_dir`,
   detecting `.git` directories and worktree `.git` files (`detect_git_repo`), skipping
   `SKIP_DIRS`, and tracking visited canonical folders. The scans run on a blocking
   worker.
4. **Ranking.** `rank_projects` matches the query against each project's displayed path
   with nucleo's path matcher (smart case), adds `RECENT_SCORE_BOOST` to recent ones, and
   returns match indices for highlighting.
5. **The pickers.** `RecentReposHost` (`C-x p p`) shows the cached library at once,
   searches as you type (`search_projects`, up to 80 rows), and rescans in the
   background. `ProjectPathsHost` edits the search folders. Both update the shared
   `useRecentStore`, which the start screen reads.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The switcher | [`src/components/RecentReposHost.tsx`](../../src/components/RecentReposHost.tsx) | `RecentReposHost`, `SEARCH_LIMIT` |
| Search folders | [`src/components/ProjectPathsHost.tsx`](../../src/components/ProjectPathsHost.tsx) | `ProjectPathsHost` |
| The library file | [`src-tauri/src/repo_library.rs:15`](../../src-tauri/src/repo_library.rs#L15) | `LIBRARY_FILE`, `RepoLibrary`, `remember`, `forget`, `ignore_discovered`, `discover`, `cleanup` |
| Scanning | [`src-tauri/src/project_discovery.rs:150`](../../src-tauri/src/project_discovery.rs#L150) | `scan_search_paths`, `walk_dir`, `SKIP_DIRS`, `DEFAULT_MAX_DEPTH` |
| Ranking | [`src-tauri/src/project_discovery.rs:265`](../../src-tauri/src/project_discovery.rs#L265) | `rank_projects`, `RECENT_SCORE_BOOST` |
| Shared state | [`src/state/recent.ts`](../../src/state/recent.ts) | `useRecentStore` |

## Code

Stop at the first repository, except at the search folder itself
([`src-tauri/src/project_discovery.rs:201`](../../src-tauri/src/project_discovery.rs#L201)):

```rust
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
```

## Decisions

- **Projectile's model.** Configure a few roots once, and every repository under them
  is one fuzzy search away.
- **Stop at the first `.git`.** A repository's own folders (vendored code, fixtures)
  aren't separate projects, and walking into them would make scans slow.
- **The app's data folder, not the repository.** The project list is about you, not
  about any one repository. The app identifier names that folder, so it never changes.
- **Hide, don't delete.** `C-d` on a discovered project records it in `ignoredPaths`, so
  the next scan doesn't bring it back.

## Tests

`tests/projects.tsx` (`npm run test:projects`): `C-x p p` lists projects and searches
globally; `C-d` forgets recent projects and hides discovered ones; `M-r` rescans;
`project-paths` adjusts depth, removes folders and adds one through the folder browser.
`src-tauri/src/project_discovery.rs`:
`discovers_repos_and_worktrees_and_stops_at_first_git`,
`descends_into_search_root_even_when_root_has_git`, `respects_max_depth_boundary`,
`deduplicates_symlinks_and_avoids_cycles`, `excludes_ignored_paths`,
`fuzzy_ranking_matches_name_and_path_and_preserves_empty_order`.
`src-tauri/src/repo_library.rs`: `remembers_repos_most_recent_first`,
`forgetting_an_entry_preserves_the_other_repositories_and_is_idempotent`,
`symlink_and_canonical_paths_identify_the_same_recent_repository`,
`absent_and_blank_library_storage_are_empty`,
`corrupt_libraries_are_reported_and_preserved_by_remember_and_forget`,
`storage_failures_are_errors_and_equal_timestamps_sort_by_name`,
`legacy_library_json_deserializes_with_empty_search_paths`,
`search_paths_discover_dedup_ignore_and_cleanup`.

## To change

- **Folders never searched:** `SKIP_DIRS` in `project_discovery.rs`.
- **Depth limits:** `DEFAULT_MAX_DEPTH`, `MIN_MAX_DEPTH`, `MAX_MAX_DEPTH`.
- **How much recent projects are favoured:** `RECENT_SCORE_BOOST`.

## See also

- [The start screen](start-screen.md): the same list, numbered.
- [Data and files](../5-development/data-and-files.md): every file review-me writes.
