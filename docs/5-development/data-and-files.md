# Data and files

> review-me reads a repository and writes very little: its review state in `.review-me/`
> inside the reviewed repository (kept out of git locally), a recovery record while it
> commits reviewed changes, and your project list in the app's data folder. It never
> writes the project's own files, its index (except when you commit reviewed changes) or
> its `.gitignore`.

## What happens

| What | Where | Written when |
| --- | --- | --- |
| Review marks: reviewed, flagged (with notes), ignored, resolved flags | `<repo>/.review-me/tags.json` | every mark, unmark, note, resolution, clear |
| One commit's notes as Markdown | `<repo>/.review-me/notes/commits/<full-oid>.md` | a mark in that commit's scope changes |
| The index of commits with notes | `<repo>/.review-me/notes/README.md` | the same |
| A branch's notes | `<repo>/.review-me/notes/branches/<branch>.md` | `M-x export` |
| The local exclusion | `/.review-me/` appended to `.git/info/exclude` (the main checkout's, for a linked worktree) | the first write to `.review-me/` |
| An in-progress reviewed commit | `review-me-prepared.json` in the worktree's git folder | between staging and finishing `C-x v v` |
| Recent and discovered projects, search folders, hidden projects | `~/.local/share/io.github.mauricio-ms.review-me/repo-library.json` | opening a repository, `C-x p p`, `M-x project-paths`, scans |
| Text size, file tree width | the webview's `localStorage` (`review-me.text-size`, `review-me.tree-width`) | `C-x C-=`, dragging the tree |

- **`.review-me/` never shows up as a change.** It goes in the repository's *local*
  ignore file, never the project's `.gitignore`, which would itself be a change. A
  hand-written exclusion in any spelling is respected, and a repository reviewed
  before this existed picks it up on its next mark. The working-tree diff also skips
  untracked paths under `.review-me/`.
- **Notes are a projection.** The Markdown under `notes/` is regenerated from
  `tags.json` and never read back. Rendering is deterministic (dates come from the
  commit), so an unchanged review rewrites nothing.
- **Marks for every comparison share one file.** Each mark carries its scope (working
  tree, a branch pair, or a commit by oid) and is only ever loaded with that scope (see
  [anchoring](../1-reviewing/anchoring.md)).
- **Nothing is lost on a failed write.** JSON state is replaced atomically. A corrupt or
  truncated `tags.json` or `repo-library.json` is reported and left as it is, never
  overwritten by the next change. A read-only file is reported, not replaced.
- **Deleting `.review-me/`** forgets the repository's review: marks, notes and exports.
  Deleting `repo-library.json` forgets the project list.

## How it works

1. **`review_dir::ensure`** runs before every write to `.review-me/`: it creates the
   folder and appends `/.review-me/` to `info/exclude` in the common git folder
   (following a linked worktree's `commondir`). A failure to exclude is logged and never
   fails the write: the review matters more than a clean `git status`.
2. **`storage::write`** writes to a temporary file in the destination folder, syncs it,
   keeps an existing file's permissions, and renames it over the old one.
3. **`tags.json`** is a `TagStore`: `version`, then `reviewed`, `flags`, `ignored` and
   `resolvedFlags` arrays. Every field defaults, so older files load unchanged. Each tag
   has an `id`, an `anchor` (file, line range, content hash, context lines, kind, side,
   scope, stale) and `createdAt`; flags carry their `note`, and resolved flags add
   `resolvedAt`.
4. **Notes** are rewritten by `commands.rs`'s `sync_notes` (or `notes::sync_commits`
   for a batch) after each command that changes a commit's flags. A failed export is
   logged, never fatal.
5. **The preparation record** holds the HEAD, the branch, the staged tree, the tag ids
   and, once made, the commit's oid, so a crash between staging and clearing marks can
   be recovered (see [committing reviewed
   changes](../1-reviewing/committing-reviewed-changes.md)).
6. **The project library** is read and written by `repo_library.rs` in Tauri's app data
   folder, named by the app identifier.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| `.review-me/` and the exclusion | [`src-tauri/src/review_dir.rs`](../../src-tauri/src/review_dir.rs) | `NAME`, `ensure`, `contains`, `EXCLUDE_PATTERN` |
| Atomic writes | [`src-tauri/src/storage.rs`](../../src-tauri/src/storage.rs) | `write` |
| The tag file | [`src-tauri/src/tags.rs:265`](../../src-tauri/src/tags.rs#L265) | `TagStore`, `Anchor`, `TAGS_FILE` |
| The notes | [`src-tauri/src/notes.rs`](../../src-tauri/src/notes.rs) | `sync_commits`, `export` |
| The preparation record | [`src-tauri/src/review_commit.rs:55`](../../src-tauri/src/review_commit.rs#L55) | `preparation_path`, `Preparation` |
| The project library | [`src-tauri/src/repo_library.rs:15`](../../src-tauri/src/repo_library.rs#L15) | `LIBRARY_FILE`, `RepoLibrary` |
| Local preferences | [`src/lib/text-scale.ts`](../../src/lib/text-scale.ts), [`src/state/project.ts`](../../src/state/project.ts) | `STORAGE_KEY`, `TREE_WIDTH_KEY` |

## Code

The whole tag file ([`src-tauri/src/tags.rs:265`](../../src-tauri/src/tags.rs#L265)):

```rust
pub struct TagStore {
    pub version: u32,
    #[serde(default)]
    pub reviewed: Vec<ReviewedTag>,
    #[serde(default)]
    pub flags: Vec<FlagTag>,
    #[serde(default)]
    pub resolved_flags: Vec<ResolvedFlag>,
    #[serde(default)]
    pub ignored: Vec<IgnoredTag>,
}
```

## Decisions

- **Inside the repository, but invisible to git.** The review belongs to the repository
  and should travel with it (a moved checkout keeps its review), but it must never look
  like part of the project.
- **One JSON file per repository.** The review of a branch is a few hundred marks;
  a database would add nothing but a dependency.
- **The project list outside every repository.** It is about you, not any one project.
- **Atomic replacement.** A crash or full disk mid-write must leave the old review, not
  half of a new one.

## Tests

`src-tauri/src/review_dir.rs`: `ensure_creates_the_dir_and_excludes_it_once`,
`keeps_existing_exclusions_and_respects_a_hand_written_one`,
`a_linked_worktree_excludes_through_the_main_checkout`,
`recognises_paths_inside_the_folder`. `src-tauri/src/storage.rs`:
`replaces_complete_json_without_leaving_temporary_files`,
`a_blocked_destination_is_reported_without_creating_partial_state`.
`src-tauri/src/tags_persistence_tests.rs`: `absent_and_blank_storage_load_an_empty_review`,
`corrupt_or_truncated_storage_is_reported_and_never_overwritten_by_mutations`,
`storage_failures_return_errors_instead_of_an_empty_successful_review`,
`read_only_storage_rejects_a_save_without_losing_the_previous_review`, and the scope
isolation tests. The project library's are listed in [project
discovery](../4-app/project-discovery.md).

## To change

- **A new field in `tags.json`:** give it `#[serde(default)]`, so existing files still
  load, and mirror it in `src/types/tags.ts`.
- **A new file under `.review-me/`:** write it through `review_dir::ensure` and
  `storage::write`.

## See also

- [Anchoring](../1-reviewing/anchoring.md): what a mark's anchor holds.
- [Notes](../1-reviewing/notes.md): the Markdown export.
