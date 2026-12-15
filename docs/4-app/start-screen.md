# The start screen and opening a repository

> With no repository open, review-me shows the start screen: your recent repositories,
> numbered, ready to open from the keyboard. `M-x open` browses the disk for any other
> repository. Opening a repository lands where there is something to review: the diff if
> the working tree is dirty, the commits buffer if it's clean.

## What happens

- **The start screen** lists up to nine recent repositories, most recent first, with
  their paths shortened against your home folder and a `worktree` badge on linked
  worktrees. `j` / `k` (or the arrows) move, `RET` opens, `1` … `9` open by number, and
  a click opens. It takes the keyboard back whenever the minibuffer or a picker closes.
- **Before anything was opened**, the start screen lists the projects
  [discovered](project-discovery.md) in your search folders instead, headed
  "Discovered projects". With neither, it says "nothing opened yet — M-x open to pick
  one, or M-x project-paths to discover projects".
- **`/`** opens the project switcher (`C-x p p`): a fuzzy search over every recent and
  discovered project. The header counts the discovered ones ("+14 discovered (/)").
- **`M-x open`** browses folders in the minibuffer, starting from your home folder.
  Typing filters the folders of the current one. `TAB` enters a folder, `DEL` on an
  empty query goes up, and `RET` opens a repository, or enters a folder that isn't one.
  When the folder you're in is itself a repository, a first row, "open this
  repository", opens it. Repositories are marked `git`, in git's colour.
- **Hidden folders** (`.local`, `.config`) are left out until what you type starts with
  a dot, as in Emacs's find-file.
- **Where you land.** A dirty working tree opens the
  [diff buffer](../1-reviewing/diff-buffer.md) on the working-tree changes. A clean one
  opens the [commits buffer](../1-reviewing/commits-buffer.md), the commits the branch
  added. A repository without commits stays on its empty diff. Only *opening* chooses:
  a later refresh never moves you.
- **A fresh start.** Opening a repository, even the same one again, starts with no
  files open, one window, a newly read tree and an empty [jump
  history](../3-navigation/jump-history.md). The [branch under
  review](../1-reviewing/branch-under-review.md) starts as the checkout's branch, and
  its base as that branch's upstream, else the default branch.
- **`C-x p k`** (`M-x close`) closes the repository and returns to the start screen.
- The opened repository moves to the top of the recent list.
- The start screen shows the version and build time (see
  [appearance and desktop](appearance-and-desktop.md)).

## How it works

1. **The list.** `StartupDashboard` reads the project library (`list_project_library`)
   from the shared `useRecentStore`, which `C-x p p` and `M-x project-paths` also
   update, so the screen is always current. If search folders are configured, it then
   rescans them in the background (`discover_projects`).
2. **The keys** are `keymap.ts`'s `start` scope, dispatched by `dispatchKey`.
3. **The folder browser.** `OpenRepoHost` is a `NeoPicker` over
   `list_file_system_entries`. The backend returns every folder, hidden ones included,
   and the picker hides the ones starting with a dot until the query starts with one.
   The same browser adds a search folder for `M-x project-paths` (`addSearchPath` mode).
4. **Opening.** `openRepoByPath` calls `open_repo` (which validates and remembers the
   repository), resets the log, the search, the files, the windows, the project and the
   history, seeds the review branch and base from `RepoInfo`, applies the working-tree
   comparison, and picks the buffer to show.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The start screen | [`src/components/StartupDashboard.tsx:89`](../../src/components/StartupDashboard.tsx#L89) | `StartupDashboard`, `PROJECTS_SHOWN` |
| Its keys | [`src/lib/keymap.ts:136`](../../src/lib/keymap.ts#L136) | `START_KEYS` |
| The folder browser | [`src/components/OpenRepoHost.tsx:36`](../../src/components/OpenRepoHost.tsx#L36) | `OpenRepoHost` |
| Listing folders | [`src-tauri/src/fs_browse.rs:58`](../../src-tauri/src/fs_browse.rs#L58) | `list_file_system_entries` |
| Opening | [`src/lib/open-repo.ts:82`](../../src/lib/open-repo.ts#L82) | `openRepoByPath` |
| Validating | [`src-tauri/src/repo.rs`](../../src-tauri/src/repo.rs) | `open`, `RepoInfo` |

## Code

Where opening lands ([`src/lib/open-repo.ts:105`](../../src/lib/open-repo.ts#L105)):

```ts
await applyComparison(WORKTREE_SPEC);
const clean = (useRepoStore.getState().diff?.files.length ?? 0) === 0;
// An unborn branch has no history to list either; its (empty) diff stays put.
if (clean && info.head) {
  showLog();
  return;
}
showBuffer("diff");
```

Hidden folders wait for a dot
([`src/components/OpenRepoHost.tsx:114`](../../src/components/OpenRepoHost.tsx#L114)):

```ts
const needle = query.trim().toLowerCase();
const showHidden = needle.startsWith(".");
// …
for (const entry of listing?.entries ?? []) {
  if (entry.kind !== "directory") continue;
  if (entry.name.startsWith(".") && !showHidden) continue;
  if (needle && !entry.name.toLowerCase().includes(needle)) continue;
  rows.push({ kind: "dir", key: `d:${entry.path}`, entry });
}
```

## Decisions

- **Land on what there is to review.** An agent either left uncommitted work (the
  diff) or commits (the log); opening shouldn't make you choose.
- **Only opening chooses.** Moving you on a refresh would pull the screen out from
  under you mid-review.
- **Numbers on the start screen.** The repositories you review are a handful; `1` is one
  key.
- **Hidden folders on a dot.** Emacs's way: they exist (`~/.local/share/…` holds real
  repositories) but are noise until asked for.

## Tests

`tests/projects.tsx` (`npm run test:projects`): the folder picker hides dot folders until
the filter starts with a dot; the start screen falls back to discovered projects and `/`
opens the project switcher. `tests/focus.tsx` (`npm run test:focus`): the start screen
takes the keyboard back when the minibuffer closes. `tests/loading.ts` covers opening and
comparison loading.
`src-tauri/src/fs_browse.rs`:
`lists_directories_first_and_names_case_insensitively_hidden_ones_too`.

## To change

- **How many rows:** `PROJECTS_SHOWN` in `StartupDashboard.tsx` (the number keys go to 9).
- **Where opening lands:** the end of `openRepoByPath`.

## See also

- [Project discovery](project-discovery.md): recent and discovered projects, `C-x p p`.
- [Comparisons](../1-reviewing/comparisons.md): what is applied on opening.
