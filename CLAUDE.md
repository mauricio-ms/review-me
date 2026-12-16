# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

**review-me** is a Tauri v2 desktop tool for reviewing code produced by LLM agents:
a magit-style, vim-driven UI over a git diff — working-tree-vs-HEAD, a
`base...target` branch comparison, or a single commit vs its first parent, entered from a
magit-style commits buffer — with reviewed/flag tagging, review notes exported as
Markdown for an LLM to act on, a fuzzy file finder,
an IDE-like project mode, and tree-sitter cross-references.
The stack deliberately mirrors an earlier app of the author's, video-studio (buffer
model, `NeoPicker`, Zustand). The UX has since gone its own way: its Space palette, `:`
command line and centered pickers became an Emacs-style `M-x` minibuffer here (see
"Commands and keys" below).

It is MIT-licensed and released for Linux only: the README is the public face (what the
tool is, installation, quick start), and `docs/` documents every feature (see
"Documentation" below).

## Documentation

The documentation lives in `docs/`, organised **by feature**, not by source file (the
index is `docs/README.md`): `1-reviewing/`, `2-project/`, `3-navigation/`, `4-app/` and
`5-development/`, each with a `README.md` overview. Every page follows one template:
a blockquote summary, then **What happens** (behaviour as the reviewer sees it), **How it
works**, **Where it is** (part → `file:line` link → symbol), **Code** (short excerpts,
cuts marked `// …`), **Decisions**, **Tests**, **To change**, **See also**; a section that
doesn't apply is left out. Short, concrete sentences; the user's view before the
mechanism.

Keep it **always current**: every code change that alters something documented updates
the docs in the same task and the same commit. That covers:

- a feature added, removed or changed: its page, its section's `README.md`, and the index
  and feature → files map in `docs/README.md`;
- code excerpts and `file:line` links when the cited code changes or moves (the symbol is
  the stable reference; fix a drifted line number when you see one);
- keys, command names, echo-area and prompt texts, and the constants named in "To change";
- "Decisions": the new decision and, when it helps, the option turned down;
- "Tests": the suites and test names that cover the feature.

The README is updated too when what it describes changes.

## Commands

```bash
npm run tauri dev          # run the desktop app (Vite on :1420 + Tauri window; needs a display)
npm run build              # frontend gate: tsc (strict) THEN vite build — run before committing FE
npm run test:frontend      # frontend tests, including application/test TypeScript checks
cd src-tauri && cargo test # backend tests (all logic modules have unit tests w/ tempfile fixtures)
cd src-tauri && cargo test diff::tests::marks_staged_files   # single test
cd src-tauri && cargo check                                  # fast backend typecheck
./scripts/release.sh       # tag a release on a clean master; the user pushes the tag
node scripts/record-demo.mjs # re-record the README's docs/images/demo.gif (+ demo.mp4)
```

The demo recorder drives the real frontend in headless Chromium against the real backend
(`src-tauri/src/demo_bridge.rs`, test-only: Tauri commands over loopback HTTP) and a repo
from `scripts/make-demo-repo.sh`; its storyline is `scene()`. Re-record it after UI
changes the demo shows (`docs/5-development/readme-demo.md`).

The version is `scripts/version.sh` (`package.json`'s major.minor + the commit count,
`-dev` with uncommitted changes) — never bump it by hand. `vite.config.ts` stamps it and
the build time into the frontend (`__APP_VERSION__`/`__APP_BUILT__`, read through
`lib/version.ts`: `M-x version`, the start screen, the help header); a build without
`.git` (a source tarball) passes it in as `REVIEW_ME_VERSION`.

**Releases** are GitHub Actions: `.github/workflows/ci.yml` (build + both test suites on
every push to `master` and every PR) and `.github/workflows/release.yml`, started by the
`v<version>` tag `scripts/release.sh` makes. It re-runs CI, refuses a tag that doesn't
match `scripts/version.sh`, builds AppImage/`.deb`/`.rpm` on `ubuntu-22.04` (the glibc
baseline), ships `THIRD-PARTY-NOTICES.txt` (`scripts/third-party-notices.mjs`: the
licenses of every bundled crate and npm package) in each package via `--config`, signs
a build provenance attestation for every file (`actions/attest`; README's mise install
verifies it), and attaches everything plus `SHA256SUMS` to a **draft** release the user
publishes. The AppImage's `review-me_<version>_amd64.AppImage` name is what the README's
mise command matches — keep it stable. The
app identifier `io.github.mauricio-ms.review-me` names the app-data directory — never
change it.

There is no linter/formatter configured (matching video-studio); TypeScript runs in
strict mode with `noUnusedLocals`/`noUnusedParameters`, so dead code fails the build.

## Architecture

Two halves talk only through Tauri IPC. The request flow for every feature:

```
React component → src/lib/*.ts action → invoke() wrapper in src/lib/tauri.ts
   → #[tauri::command] in src-tauri/src/commands.rs (thin) → feature module (logic)
```

**Backend (`src-tauri/src/`)** — small feature modules; `commands.rs` is a thin wrapper
layer and `lib.rs` is the module list + `invoke_handler!`. Each command is **stateless**:
it receives `repo` (the repo root path), opens the repo fresh via `repo::open` (cheap
with libgit2), and returns. The one exception is `xref/`, which caches a parsed
symbol index per language in a global `Mutex`.
- `repo.rs` open/validate, `RepoInfo` (incl. `review_branch_ref`, the branch the UI starts reviewing). `project_discovery.rs` Projectile-style git repo/worktree scanner (stops at first `.git`, skips hidden/noise dirs and symlink cycles) + nucleo fuzzy ranking. `repo_library.rs` `repo-library.json` persistence for recent repos, search roots (`searchPaths`), cached `discovered` projects, and `ignoredPaths`. `branches.rs` local/remote ref discovery + `resolve()` → (base tip, target tip, merge base).
- `commits.rs` `list(repo, ref, skip, limit)` → a newest-first page of `CommitInfo`s, each with its ref `Decoration`s (filled by `list` only), and `resolve(repo, rev)` → (oid, **first** parent oid, info, full message). Any revision resolves (full oid, abbreviation, `HEAD~2`), but only full oids may reach a `DiffSpec`/`ReviewScope`.
- `diff.rs` `compute(repo, &DiffSpec)` → `DiffSummary { comparison, files }` (`ChangedFile`/`Hunk`/`DiffLine`). See "Comparisons" below.
- `revision.rs` `ProjectSource` (worktree | commit | external dependency `ExternalRoot::Dir`/`Archive`/`Javap` with `origin: RepoRevision`) and tree-backed content/listing/file-list reads, including `read_image`'s bounded raw bytes.
- `deps/` safe external dependency access and go-to-definition (`mod.rs` `DepEnv` root allow-list, zip reader, `javap -p` signature runner + cache, `format_dep_label`; `js.rs`, `java.rs`, `rust.rs`, `go.rs`, `python.rs`). Exact-version lookup against `origin`'s lockfile/manifest first, with clearly labeled local fallback in branch/commit reviews.
- `preview.rs` bounded text reads for picker previews (2 MiB, regular files only,
  UTF-8 without NUL bytes); `read_preview` runs on a blocking worker and never writes.
- `grep.rs` literal smart-case search over `ProjectSource`, bounded text reads and
  UTF-16 match ranges. `SearchRegistry` holds cancellation tokens for async searches;
  `search_repo` runs blocking Git/filesystem reads on Tauri's worker pool.
- `tags.rs` review/flag persistence + **anchoring** (see below). `tree.rs` ignore-aware dir listing that **compacts single-folder chains**: a folder holding only one folder is one entry (`name` `java/com/acme`, `path` the deepest folder, which is what expanding it lists) — the changed-files view (`buildChanged`) does the same, and parent navigation climbs to the nearest listed ancestor. `fuzzy.rs` nucleo-matcher file ranking.
- `coverage.rs` review progress over a computed diff (`summarize`, `commit_reviews` for the log's rows, `unreviewed` for the marks a whole-commit review adds) and the covers/overlaps helpers `review_commit.rs` stages by — the Rust twin of `src/lib/coverage.ts`; keep the two in step.
- `whole_commit.rs` marks commits reviewed as a whole: `plan` (each commit's units, and those no reviewed tag covers — flagged and ignored ones included) and `mark_reviewed`, which writes every commit's marks through `tags::add_reviewed_batch` in one write, all or none. Only full oids are accepted.
- `counterpart.rs` test ↔ code by naming convention (`FooTest.java` ↔ `Foo.java`, `foo.test.ts`, `Foo.spec.ts` ↔ `Foo.vue`/`.svelte`/`.astro`, `foo.cy.ts`, `test_foo.py`, `foo_test.go`, `__tests__/`) for `C-x 4 t`: `rank` is pure (closeness = same folder with role folders like `test`/`main` set aside, then shared tail, then shared head) and says whether its best is `decisive`.
- `generated.rs` labels a changed file generated (`ChangedFile.generated`): `.gitattributes`'
  `linguist-generated`/`linguist-vendored`/`-diff` first, then well-known names (lockfiles,
  `*.min.js`, `*.snap`, `__generated__/`…), then a header that says so. Only a label — the
  diff row says `generated`, and `M-x ignore-generated` ignores the ones still open.
- `notes.rs` the Markdown export of review notes (see "Notes" below). `review_dir.rs` owns `.review-me/`: every write goes through `ensure`, which also adds it to `.git/info/exclude`.
- `xref/` cross-references: `mod.rs` holds the shared contract (`XrefResult` carries optional `source`/`source_label` for external dependency targets) and dispatches by extension
  (`xref_extensions` tells the viewer which) to `java.rs` (with `queries.rs`), `js/`
  (JavaScript, TypeScript, single-file components), `rust.rs`, `go.rs`, and `python.rs`.
  `External` hits route `find_definition` into `deps/` while `find_references` keeps dropping them. External dependency buffers are read-only (no diff marks/flags, refused by review/reveal/references/counterpart commands, ignored by tree follow-mode and `Frame`'s project-source sync, and reconciled by `origin`).
- `window.rs` builds the main window in `setup` (`tauri.conf.json` has it `"create": false`) so decorations can follow the desktop: off on tiling compositors, on elsewhere, `REVIEW_ME_DECORATIONS` overrides.

**Frontend (`src/`)** — Emacs's model: a **frame** (`AppShell`'s `Frame`) holds the
**windows** (`Window`), each showing one **buffer** (`state/windows.ts`'s `BufferKey`):
`"diff"`, `"log"`, `"help"`, or the **project buffer** — an open file (`file:<n>`,
`state/files.ts`), or `"project"` with none open ("no file open"). The project buffer is
what it always was — the file tree (`ProjectTree`) fixed at the left, the viewer beside
it — and the tree exists **only there**: project mode (`inProjectMode`) is the main window
(the first in the layout) showing the project buffer. The diff, the log and help — and the
diff with a file opened beside it by `o` — never show the tree (it stays mounted, hidden,
keeping its cursor and folds). `C-x b project` / `M-x project` (`showProject`) switch the
main window to it — the file it last showed, else "no file open" — with the keyboard where
it was left (`projectPane`: tree or viewer); `q` in the tree or a file (`showDiff` /
`quitFile`) goes back to the diff, except that a window split off beside it closes.
**Switching to diff, log or help from project mode gives it the whole frame**, as magit's status
takes it (`showDiff` — `q`, `M-x diff`, `C-x b diff`, `M-,`, entering a commit — and
`C-x ←`/`→`): `takeFrame` stashes the project's windows (`useWindowStore.stash`), and any
way back to the project buffer — `M-x project`, RET on a file, `C-x b`, `M-,`, `C-x ←` —
puts them back through `display`/`stepBuffer`'s `bringBackProject` (`unstash`), going to
the window that already shows the file if one does. Files killed meanwhile leave their
windows as `forget` has them; back in project mode any other way, the stash is dropped (a
store subscription keeps it only outside project mode). `C-x 4 b` offers only open file
buffers; application buffers cannot be selected there. A file
opened by a plain gesture (RET in the diff, the finder, the tree, a definition) goes to
`targetWindow()`: the selected window when it's in the project buffer or reading a file,
else the main window — so from the diff or the log it opens the project buffer, as it
always has. `useWindowStore` holds what each window shows, what it showed before (`prev`,
where help's `q` — `quitWindow` — and `C-x ←` go back to), what `C-x ←` stepped back from
(`ahead`, where `C-x →` goes), the selected window, `treeFocused`, and `recent` (`C-x b`'s
order); which kind of buffer has the keyboard (`activeBuffer`: diff/log/help, or `project`
for the project buffer or the tree) is derived, never stored. The DOM focus follows that
state: each buffer focuses its own element through `components/useKeyboardFocus.ts`
while it has the keyboard and no minibuffer/picker is open (`modalDepth`), so closing one
gives the keyboard back even when the command that closed it didn't `requestFocus`
(`M-x` closes the minibuffer before running the command). `treeFocused` holds only in
project mode (a store subscription clears it, `focusTree` refuses outside it), and
`project` ("no file open", which hands the keyboard to the tree) only ever shows in the
main window (`fitsWindow`). `DiffBuffer`,
`LogBuffer` and `HelpBuffer` are rendered **once**, as portals into
persistent host elements that `Window`'s `BufferSlot` moves into whichever window shows
them — so their cursor, folds and scroll survive any move — and the slot carries scroll
offsets and focus across the detach/re-attach (StrictMode re-runs it in dev). Each holds
one cursor, so each shows in one window at most — showing one that another window has
selects that window instead (`lib/windows.ts`'s `display`, Emacs's reuse-window). A file
renders as a `FileView` (CodeMirror) per window, so one file
can be in two windows with two cursors. Every switch goes through `lib/buffers.ts`
(`showBuffer`, `openHelp`, `quitWindow`, `killCurrentBuffer`, `stepBuffer`), every
window operation through `lib/windows.ts`.

**Windows** split as Emacs's do: `useWindowStore.layout` is a tree of `split`s (`row` side
by side, `column` stacked, a draggable `ratio`) over window ids, and `WindowArea` places
each window absolutely by its tile rather than nesting it, so a split or a close never
remounts the others. `C-x 3` / `C-x 2` split (a file shows in both halves, at the same
place; a single-cursor buffer can't, so the new half gets the most recent buffer not on
screen), `C-x 0` / `C-x 1` close, `C-x o` cycles (the tree first, in project mode), `C-w h/j/k/l` moves by
screen position (`windmove`, the tree counts as the leftmost). **"The other window"**
(`otherWindowFor`, every `C-x 4` command, `o` in the diff/log/tree, `C-o` in the diff
which shows without selecting) is one already showing the buffer, else the next window,
else a new one split off to the right — so `C-x 4 .` from a test opens the code beside
it, and `C-x 4 t` back from the code just returns to the test's window. `q` in a window
with nothing to go back to (one split off to show something) closes it. The selected
window wears an amber top edge when there are several; a click or focus anywhere in a
window selects it, and a Ctrl+click selects its window before resolving.
The frame's last line is **`Minibuffer.tsx`**: the echo area (`useUIStore.flash`, and
`keyEcho` for a half-typed `C-x-`) while idle, the minibuffer while something is read
(`state/minibuffer.ts`: `command` for `M-x`, `buffer` for `C-x b`, `text` for a prompt,
`confirm` for a `y` / `n` question — Emacs's `y-or-n-p` — and `swiper`, which
`SwiperPrompt.tsx` reads).
It sits under the mode line (`BufferStatusBar`) and grows upward.

`C-x p g` / `M-x grep` opens `GrepPrompt` in that same bottom minibuffer: a temporary
picker of `path:line: matching text`, with a temporary file preview and no persistent
results buffer. After a 150 ms rest, the selected current result shows its surrounding
code and highlighted UTF-16 match ranges; the input keeps the keyboard. Old rows retained
while a query updates cannot preview or navigate, and their previous preview is cleared.
`lib/grep.ts` captures the originating place and selected project window. Accepting a
candidate closes the picker and visits the file in that window, or enters project mode
when invoked elsewhere; cancelling closes it without navigation. Closing/replacing the
minibuffer cancels backend work and discards candidates, and only an accepted match
records a jump. Search content still comes from the comparison's target revision.
Queries need three Unicode characters. Updates retain the last candidate rows and
selection until a replacement response arrives, with a fixed picker height; only
results for the completed current query may navigate. Accepting a result sets the
tree to its revision, opens its parent folders, selects its path, and switches from
changed files to all files when that path is unchanged.

**Commands and keys are Emacs-style; there is no Space palette.** The searchable
buffers also read Evil's `:noh[lsearch]` in a bottom text prompt to clear search
highlights; other colon commands are unsupported. A single **`components/useCommands.ts`** registry (typed
`CommandId`s, a `buffer` scope) feeds `M-x`. **`lib/keymap.ts`** is the one table of key
bindings, in Emacs notation (`C-x C-f`, `M-.`, `RET`, `g g`), per scope (`global`,
`start`, `diff`, `log`, `tree`, `viewer`, `help`, `minibuffer`, `editor`), and it drives
three things that therefore can't drift: dispatch, the key column in `M-x`, and the help
buffer (`C-h b`, `C-h m`; `C-h k` describes a key in the echo area). Dispatch lives in
`lib/key-dispatch.ts`: every dispatcher feeds one shared pending sequence (`feedKey`), so
`C-g` quits it whoever started it and a dead end echoes `… is undefined`.
- Global keys (`M-x`, `C-x …`, `C-h …`) are read on the window by `AppShell`'s
  `GlobalKeys`, skipped while a modal or the minibuffer is up (`modalDepth`) or text is
  being typed — a CodeMirror editor counts as typing only in vim insert mode.
- Buffer keys go through each buffer's `onKeyDown` → `dispatchKey(scope, e, KEYMAP[scope],
  handlers)` with a typed `Record<…Action, KeyHandler>`, so an action nothing handles
  fails the build; a handler returning `false` lets the key go on.
- The viewer's keys are a CodeMirror keymap built from the table
  (`editor/viewer-keymap.ts`) — except `vim: true` entries (`q`, `] c`, `[ c`, `] f`,
  `[ f`, `] u`, `[ u`, `;`, `,`, `r`, `!`, `u`, `x`), which `editor/vim-nav.ts` maps as vim commands, because a
  sequence vim also uses (`]]`, `[(`) must reach vim whole; they stay in the table for
  help and `C-h k`, and get vim's count (`3]c`). `visual: true` ones are mapped in visual
  mode too: the handler is told so, reads the selection, and vim-nav then ends it. The note and commit editors read `C-c C-c` / `C-c C-k` in a
  capture handler on the dialog, before vim sees them (vim's own `:wq`/`:q` stay).
- New command: give it an `M-x` name (except Evil's `:noh[lsearch]`, explicitly requested
  as a colon command); give it a key only if it's used often, in Emacs
  conventions. Rare or destructive ones stay `M-x` only (`show`, `note`, `export`,
  `clear`, …).

**Type and color** come from tokens in `styles.css`'s `:root`; never write a px font size
or `--fg-3` for text. Three sizes derive from one base, `--fs` (16px), which
`lib/text-scale.ts` scales (`C-x C-=` / `C-x C--` / `C-x C-0`, then `=` `-` `0` repeat via
`key-dispatch.ts`'s `armRepeat`) and remembers in `localStorage`: `--fs` for what you read
(diff, log, viewer, minibuffer), `--fs-ui` (0.875×) for the chrome around it (tree, mode
line, headers, gutters, annotations), `--fs-sm` (0.75×) for section labels and key hints.
Nothing is bigger than the code — a rendered Markdown heading included: it stands out by
weight, colour and a rule, never size. Dim text is `--fg-faint` (≥4.5:1 on `--bg-0`/`--bg-deep`)
or `--fg-dim` (also on `--bg-1`: the tree, headers, pickers); `--fg-3` is 2:1, for rules.
Faces are `--mono` everywhere but rendered Markdown's prose, which is `--prose` (Inter, else
the desktop's sans).

**Paths** are what a reviewer reads, and the file name is the part that matters, so a
path is never cut on the right. `components/PathLabel.tsx` draws one with the folders
dimmed and the name bright: `wrap` (diff rows, the viewer header, the note editor) breaks
between folders (`<wbr>` after each `/`); `elide` (the mode line) keeps the name whole and
shortens the folders from the left (`direction: rtl` + `<bdi>`). Renames are written
git-style, `src/{model/Item.java → catalog/CatalogItem.java}` (`renameParts`). Lists that
need their own markup follow the same rule: the finder and xref put the name first and
left-elide the folders. The mode line describes the selected window: it names the file under
the cursor (`useUIStore.diffCursor`, or the window's file), and its branch labels give way
before it does. `C-x b` writes open files Emacs-uniquify style (`bufferNames`:
`Item.java<model>`, `Item.java<9fceb02>`) with a name column as wide as the longest.

The pickers (open-repo / add-search-path, projects, project-paths, fuzzy, checkout-branch, branch-compare, commit-pick) are
`NeoPicker`s, which render **docked at the bottom as a minibuffer** — prompt line (count,
`Title:`, input, a hint) over the candidates, in the layout so they push the buffers up —
and xref's results use the same layout; the echo area steps aside while one is open
(`Minibuffer`'s `DOCKED_PICKERS`). What needs a decision or an editor stays a centered
modal (`asset-picker`): the clear confirmation, the commit dialog, the note editor. All
are gated by `useUIStore.picker` or a dedicated store and use `useModalFocus` (which is
what turns the global keys off while they're up).

**State** is Zustand in `src/state/` (`ui`, `windows`, `files`, `minibuffer`, `repo`, `recent`, `tags`, `log`, `notes`, `project`, `xref`, `history`). Cross-cutting
conventions that will bite if ignored:
- **Wire format:** Rust structs are `#[serde(rename_all = "camelCase")]`; `AppError`
  serializes to a string. serde emits `null` for `Option::None`, so TS types use `| null`
  (not optional `?`).
- **Selectors must not return fresh `[]`/`{}`** — use module-level `EMPTY_*` constants
  (Zustand infinite-rerender trap).

### The branch under review

`useRepoStore.reviewBranch` (`ReviewBranch { ref, display }`) is the app's own notion of a
checkout and the **single place a branch is chosen**: `M-x compare` collects only a base and
targets it, the commits buffer (`M-x log`) lists the commits it introduced over that base.
It is seeded on open from `RepoInfo.reviewBranchRef` (HEAD's branch, else the repo's
default branch, else `None` — a repo with no branches disables `M-x compare`, and the log
lists `HEAD`) and changed by `M-x checkout` (`CheckoutBranchHost`).

It is **app-level only**: nothing fetches, checks out, stages, or writes to the working
tree, so a branch that isn't checked out reviews like any other. Worktree mode still means
the real checkout — that's why the status bar shows the review branch separately and turns
it amber when the two differ.

`lib/open-repo.ts`'s **`switchReviewBranch`** re-targets an active branch comparison so the
concept stays live (same base, new target), falling back to the worktree diff when the new
branch is that comparison's own base. A commit comparison is left alone: a commit belongs
to no branch in particular, which is also why `DiffSpec::Commit.branchRef` is display-only.

### Comparisons

`DiffSpec` (mirrored in `src/types/diff.ts`) selects what the diff buffer shows:
`{kind:"worktree"}`, `{kind:"branches", baseRef, targetRef, strategy:"mergeBase"}`, or
`{kind:"commit", oid, branchRef}`. Two naming invariants hold **everywhere** — requests,
`Comparison` metadata, and persisted review scopes: refs are **canonical**
(`refs/heads/x`, `refs/remotes/origin/x`) so a local `x` and `origin/x` are never
confused, and commit oids are **full 40 chars** so an abbreviation can't split one
commit's review in two (resolve typed revisions via `resolve_commit` *before* building a
spec). Commit mode's `branchRef` is display context only: it is excluded from `sameSpec`
and from `ReviewScope`, so the same commit reached from two branches is one review.

Branch mode diffs the merge-base tree against the target tree; commit mode diffs the
commit's tree against its **first parent's** (a merge is never a combined diff; a root
commit has no old tree, so everything reads as added). Neither **ever** touches the
checkout, index, or working tree, and `ChangedFile.staged` is `None` in both. Binary
detection differs by mode: worktree probes HEAD's blob + the file on disk
(`path_change_is_binary`), while both committed-history modes probe the delta's own blobs,
because the revision under review usually isn't checked out.

`readsCommittedHistory(spec)` in `types/diff.ts` is the "not the worktree" test — use it
rather than checking for `branches` when the point is that nothing here can be staged.

`src/lib/open-repo.ts`'s **`applyComparison(spec)`** is the single loading path: it
computes the diff and loads that scope's tags, then commits both to the stores at once
(retaining the previous comparison on failure) and drops stale in-flight responses via a
request ticket. `useRepoStore.comparison` is the applied spec; `comparisonEpoch` bumps
when its identity changes, which resets folds and the diff cursor. Opening a repo always
resets to worktree; `refresh` recomputes whatever is applied (a branch pair can move under
it; a commit spec is immutable, so only its tags are re-read).

### The commits buffer

`LogBuffer.tsx` (buffer `"log"`) lists **the commits the review branch introduced** as a
magit-status-style list — Head/Review/Base/Changes lines, then the commits with
decorations — and is the way into commit review: `Enter` calls `open-repo.ts`'s
**`enterCommit`** (applies a commit spec, switches to the diff buffer), `b` calls
**`enterLogRange`** (the whole listed range as one `base...branch` comparison), and `q` in
the diff buffer calls **`leaveHistory`** for either (back to the log, refresh a left
commit's row, re-apply the worktree comparison so the diff buffer and project mode mean
the current changes again). Staying mounted is what puts you back on the same row; the
cursor is tracked by **oid**, so reloads don't move it.

What is listed is `commits::resolve_range(ref, base)` — shared with `M-x export`, so the
export covers exactly the log's commits — which yields a `LogRange`:
- `unmerged` — `base..ref`, also hiding the base's upstream (a stale local `master`
  mustn't leak `origin/master`'s commits in). An empty result is a real answer
  ("no commits beyond master"), not a reason to fall back.
- `unpushed` — `upstream..ref`: the base is the branch's upstream, where an empty result
  is a real answer too ("no commits beyond origin/x"); or the base names the branch
  itself (reviewing `master`) and something is ahead of its upstream.
- `all` — no base, or its own base with no upstream or nothing ahead of it.

The base is **`useRepoStore.reviewBase`**: seeded on open from `RepoInfo.reviewBaseRef`
(`branches::review_base_ref`: the review branch's upstream, else the default branch),
followed to the new branch's on `M-x checkout` (`switchReviewBranch`, via the
`review_base` command), and replaced for good by whatever `M-x compare` picks
(`chooseReviewBase` sets `reviewBaseChosen`; it reloads the log) so the log and the
branch diff always share one base. `M-x show`'s picker passes no base — it is for the
whole history.

`useLogStore` holds the listed `ref` (`lib/log.ts`'s `logRef()`: the review branch, else
`HEAD`) and `base` (`logBase()`) — a change to either is a different list — the `range`
the backend resolved, the pages loaded so far, and `reviews` by oid. `loadLog` reloads
page one and is called whenever the log is shown, on `refresh`, and when the review
branch or its base changes; `loadMoreLog` pages (`skip`) as the cursor or scrollbar nears
the end. Row progress comes from `commit_reviews`, which only computes a diff for commits
with a mark in their scope (`tags::marked_scopes`). The pinned review summary uses
`log_coverage`: it walks the full `commits::resolve_range`, including untouched commits
and those beyond the loaded pages, and sums text hunks + binary files. Completion is
`(reviewed + ignored) / total`; flags remain pending. The command runs on a blocking
worker so large histories leave the log usable. `useLogStore.epoch` invalidates replies
on reload/range changes/reset, and the aggregate has its own latest-request guard so
paging cannot cancel it. Mark refreshes also update the aggregate; a visible log
subscribes to commit tag changes for split-window review. Loading, failure and empty
ranges have explicit summary states.

`openRepoByPath` lands on the log when the freshly applied worktree diff is empty (and
the repo has a HEAD); a dirty tree lands on the diff buffer. Only *opening* chooses — a
refresh never moves you, which is why the diff buffer's clean state still exists.

### The diff buffer is NOT CodeMirror

**Yanking uses Vim keys in both views:** `yy`, `y` plus a motion, or visual `y` copy
source text to the system clipboard through `lib/clipboard.ts` and Tauri's clipboard
plugin. Diff bindings accept numeric counts through `key-dispatch.ts` and read logical
rows (including unmounted ones), omitting metadata and rejecting multiple files.
`editor/yank.ts` lets the viewer's Vim engine resolve ranges/counts and retain registers;
its operator is global, but only opted-in file views write the native clipboard, so
modal editors keep their normal behavior. `npm run test:yank` covers both surfaces.

`DiffBuffer.tsx` is a custom keyboard-navigable HTML list (magit-status), driven by its
own `onKeyDown` over a flattened `Row[]` (file/hunk/line) — its keys, sequences like
`g g` and `] h` included, are `keymap.ts`'s `diff` scope — and a `visualAnchor` for `v`
selection. Line rows carry **intra-line word-diff** segments (`lib/word-diff.ts`: pairs
each removed line with the added line that replaced it, LCS over tokens) — on by default;
`C-x v w` / `M-x diffmode` toggles `useUIStore.diffHighlight` between `word` and whole-`line`
in both the diff buffer and project viewer. In commit
mode the first row is the commit itself (`kind: "commit"`: `Comparison::Commit`'s subject,
author, date and `body`, which `TAB` folds to the subject); it belongs to no file, so read a
row's file through `rowFile` rather than assuming every non-section row has one. Only the
**file viewer** (`FileView.tsx`) uses CodeMirror (read-only + vim + per-file syntax
highlighting lazy-loaded by extension via `@codemirror/language-data`, which
`editor/languages.ts` extends with Svelte (Replit's grammar) and Astro — HTML with TypeScript
mixed over the frontmatter and each `{…}` by `parseMixed` overlays — and overrides for
Markdown: GitHub's flavour (tables, task lists, strikethrough) with fenced code highlighted
in its own language, where language-data's is bare CommonMark).
`editor/jsdoc.ts` adds JSDoc marks over real JS/TS block comments. Language loaders mark
the JavaScript data facet with `jsdoc: true`; the view plugin follows mounted trees and
overlays, masks excluded ranges (such as Markdown quote prefixes), and decorates only
visible ranges. Keep its styles before Swiper's current-match styles so search wins.

**One row ≠ one visual line.** Line content wraps (`pre-wrap` + `overflow-wrap: anywhere`
in `styles.css`) rather than truncating, so a row can be several lines tall: keep gutters
`align-items: start`, and measure a *visual* line from the list's computed `line-height`
(what `scrollByLine` does for `Ctrl-e`/`Ctrl-r`) instead of a row's `offsetHeight`.

### Tagging & anchoring (the subtle part)

Reviewed/flag/ignore tags live in `<repo>/.review-me/tags.json` (three parallel arrays:
`reviewed`, `flags`, `ignored`), anchored by `[startLine,endLine]` + sha256 of those
lines + context lines. Each anchor carries a **`side`** (`AnchorSide`) and a
**`scope`** (`ReviewScope`).

`side`: `new` anchors to the new side (added/modified hunks, the default), `old` to the
old side (pure-deletion hunks + deleted text files), `file` to a whole file identified by
`old:new` blob oids (line numbers unused) — a binary change, or a note on the whole file,
which stays live while the path has the blobs it was made against (so `X:X` on a file the
commit didn't change) — and `commit` to the commit itself: a note on the whole commit,
with an empty `file` and nothing to hash. A `file` flag claims every hunk of its file
(`isHunkFlagged`, `coverage::names_file`) without tinting its lines.

`scope`: `worktree`, `{branches, baseRef, targetRef}`, or `{commit, oid}` — **which
comparison the mark belongs to**. `tags::load(root, scope)` returns *only* that scope's
tags, so identical paths and line ranges stay isolated across comparisons — including the
pair that renders identically, a branch pair and that branch's tip commit. Dedup,
`unmark_range`, and `clear_scope` are all scope-filtered. Both fields
`#[serde(default)]`, so pre-existing tags load as new-side worktree marks unchanged. A
commit scope holds the oid alone (never the branch it was picked from), which makes it the
most stable scope there is: deleting that branch leaves every mark live.

The scope also decides **what content the anchor hashes**: `tags.rs`'s `Snapshot` reads
the working tree + HEAD for worktree scope, the merge-base + target trees for a branch
scope, and the first-parent + commit trees for a commit scope; it is shared by
`build_anchor` and `reanchor` so they can't disagree. `Snapshot::Trees.old` is `Option`
because a root commit has no old side — absence there is *definitive* (so `readable` still
answers true), unlike a snapshot that can't be resolved at all. `load`
re-anchors by side: exact hash at the stored position → else a ±200-line search → else
`stale: true`. A snapshot that *can't read* a side (no repo; a branch or commit that no
longer resolves) leaves the anchor untouched rather than declaring it stale on missing
evidence; an anchor whose captured hash is empty has nothing to verify and stays live.
The frontend sends `(scope, file, startLine, endLine, kind, side)`; the backend computes
the hash/context so add and re-anchor stay consistent. "Reviewed" is fundamentally per-unit (text hunk, on whichever side, or a
binary file); file/line coverage is **derived** in `src/lib/coverage.ts`
(`hunkTarget`/`isHunkReviewed`/`isFileReviewed`), not stored. The diff buffer buckets
each unit into one of four sections — To review / Flagged / Reviewed / Ignored — by
precedence **flagged > ignored > reviewed > to-review** (`sectionForHunk`/
`sectionForFile`); `r` reviews, `f` flags, `i` ignores, and `u` unmarks the current
scope. **Project mode reviews whole files only** (`lib/project-review.ts`): `r` `f` `i`
`u` in the tree and `r` / `u` in the viewer act on the file — `reviewWholeFile` /
`ignoreWholeFile` mark it unit by unit, a flag spans `fileTarget`, `unmarkWholeFile` takes
every mark on either side, as `u` on a diff file row does — while the viewer's `!` (and `M-x flag`, `M-x note`) flags lines and `u` on
a visual selection unmarks lines; taking the selection ends vim's visual mode
(`endVisualSelection`). Lines are marked only on the side the buffer reads
(`sideRead`: the new side, or the old one for a deleted file); the flag tint follows the
same rule. **`u` asks first (`confirm`) whenever it would delete a note**, in every buffer,
and `addFlag` passes an existing same-range flag's note on, because `add_flag` replaces a
flag on the same lines. `review_commit.rs` stages reviewed new-side + old-side hunks via `apply` and
reviewed binary files via index add/remove; it loads **worktree-scoped tags only**, and
`M-x commit` is disabled (with a defensive guard in `CommitReviewedHost`) whenever
`readsCommittedHistory` holds — a branch pair or a single commit — where both sides are
already committed. NB: libgit2's `DiffFile::is_binary()` is
unreliable before patches are generated, so binary detection uses
`diff::path_change_is_binary` (NUL-byte heuristic over HEAD blob + working file).

`.review-me/` is review-me's own state inside the reviewed repo and must never look like
part of the project: `review_dir::ensure` (called by every write) appends `/.review-me/`
to the repo's `.git/info/exclude` — the *local* ignore file, never the project's
`.gitignore` — resolving the common git dir for linked worktrees, and `compute_worktree`
also skips untracked paths under it for repos marked before that existed.

### Notes

A **note** is a flag's `note`: a fix left for later, written while reviewing a commit.
There is no separate store — notes ride on flags, so they get anchoring, the Flagged
section and `u` for free. A note is on lines, on a whole file (a `file`-side flag) or on
the commit as a whole (`commit` side, `COMMIT_TARGET`) — one per file and one per commit,
since `add_flag` replaces a flag on the same range. `M-x note` (`lib/notes.ts`) reads the
diff buffer's cursor or selection through `lib/diff-view.ts` (the diff-buffer twin of
`project-view.ts`): lines, or the whole file on a file row, the commit on the commit's
rows. In the project buffer it reads the selected window's visual selection or cursor
line, on the side it reads (`project-review.ts`'s `viewerNoteTarget`), or in the tree the
file at its cursor (`setTreeFileSource`). `M-x note-file` notes the whole file at point
from any row or window, `M-x note-commit` the commit from anywhere. Each opens
`NoteEditorHost` on the flag found there (`flagAt`: same range, else overlapping), or on
a bare target that its first save flags (`review-actions.ts`'s `saveNote`). Existing notes
are edited in place by `set_flag_note` (same id/anchor/`createdAt`; blank clears). Notes
are commit-scope only (`notesAvailable`). The diff buffer renders each as a `note` row
under the first hunk it touches (or under the file row, a whole-file note first), and the
commit's as a `commitNote` row under the commit; a note row's scope is its flag's
target, so `u` there (or on the commit row) asks, then takes it.

**Whole commits** are marked reviewed by `r` in the log (the cursor's commit or the `v`
selection), `r` on a commit diff's own rows (`commit`/`commitNote`), and
`M-x review-commit` (`lib/whole-commit.ts`: the log registers its handler, elsewhere it
takes the commit under review). `reviewWholeCommits` asks `whole_commit_plan` first, so
the `confirm` names how many changes it marks and a commit with nothing left is not asked
about; `y` sends `mark_commits_reviewed` (one write, returning the scope on screen's
tags), then refreshes the log's rows and progress. Every unit gets a reviewed tag, as `r`
on each file row would, so a flag resolved later leaves its unit reviewed.

`x` / `M-x resolve` works in the diff and log through `lib/resolve-flags.ts`'s
registered buffer handlers, and in the project buffer through `project-review.ts`'s
`resolveFile` (tree, image, a file with nothing selected: the file's flags) and
`resolveHere` (a viewer selection: the flags touching those lines; `u`'s twin). Every resolution uses the existing minibuffer `confirm`:
`y` applies it; `n` / `ESC` / `C-g` cancels with the visual selection intact; `RET`
does not confirm. Diff note rows target their exact flag, file rows every flag on
the path, hunks/lines/selections overlapping same-side ranges. Success clears visual
mode and reveals the next remaining concern, including folded files.

The log's `v` / `V` selects whole commit rows; all motions extend the range, and
`ESC` / `C-g` cancels. Its anchor and cursor use oids, so paging and prepending
history keep the same endpoints. A different repo/ref/base or a missing endpoint
clears selection. `x` targets the cursor's commit or the selected commits; it reads
their exact flags via `flags_for_commits` before asking, with counts in the prompt.
Success clears selection and refreshes the affected log badges and active tags. `u` in the
log takes **every mark** off the cursor's commit or the selected ones
(`whole-commit.ts`'s `unmarkWholeCommits` → `unmark_commits` → `tags::clear_commits`, one
write, resolved archive untouched): it always asks, naming the notes that go.

`tags::resolve_flags` validates a batch of `{scope, id}` identities before a single
write, moving active flags into `resolvedFlags` (flattened original flag plus
`resolvedAt`). Legacy stores default this array to empty; `load` scope-filters it
without re-anchoring history. Unmark/re-flag/clear affect active marks and preserve
the archive. Only active flags affect coverage or exports. There is no undo command.
The resolution command refreshes commit documents through `notes::sync_commits`,
which opens the repo once and rewrites the shared notes index once per batch.

`notes.rs` exports them as Markdown, a **projection** never read back: every command
that can change a commit's flags (`add_flag_tag`, `set_flag_note`, `remove_tag`,
`clear_tags`, `unmark_range`) calls `commands.rs`'s `sync_notes`, which rewrites
`.review-me/notes/commits/<full-oid>.md` (or removes it) and `notes/README.md`; a failed
export is logged, never fatal. `M-x export` writes `notes/branches/<branch>.md` — every note
reachable from the review branch, oldest first. The commit's own notes come first, as
"The commit as a whole" after its message; a file's whole-file note heads its file, with no
excerpt. Rendering must stay **deterministic**
(dates from the commit, write only when content changes) so an unchanged review never
churns; excerpts are the commit's own diff lines over the note's range, or tree lines for
code the commit didn't touch, because the reader works at a later HEAD where line numbers
have drifted.

### Files are buffers, and revision-aware

`useProjectStore.source` (`ProjectSource`: worktree | commit) is the revision the tree and
the fuzzy finder list — `list_repo_dir` and `fuzzy_files` take it. `applyComparison` points
it at the target commit in branch mode (so a moved branch re-points it on refresh), at the
reviewed commit in commit mode, and at the worktree otherwise (`lib/project.ts`'s
`ambientSource`); after that it follows the revision of the file in the selected window
(`Frame`'s effect) — a deletion opened at the old side puts the tree there too, as it
always has. Changing it drops cached listings, not which folders are open.

Opening a file never replaces another: **`visitFile(path, choice, at?)`** (Emacs's
find-file) shows the buffer already open for `(revision, path)` in `targetWindow()`, or
opens a new one (`FileBuffer`: path, its own `source`, content read by `read_file`). Each
buffer carries its revision: `openFileFromDiff` opens a deletion at the **old side's**
revision — HEAD for the working tree (`Comparison::Worktree.headOid`), the merge base, or
the commit's first parent (`baseSource`), the only revision containing it — as its own
buffer, and xref resolves in the revision of the buffer it starts from. The viewer's header names the revision whenever it isn't the worktree. A
buffer's id (`file:<n>`) is stable, so a buffer can be re-pointed in place: on every
`applyComparison`, `reconcileFileBuffers` keeps buffers whose revision the comparison still
reads (re-reading working-tree ones — that is the refresh), re-points ones whose revision
moved under a refresh (a branch got commits), and kills the rest — a review that's over.
Where each window stands in each buffer (cursor and top line) is remembered per
`(window, buffer)` in `lib/project-view.ts` (`placeCursor` puts a jump target there before
the view even mounts), which also keeps each window's CodeMirror view for commands that
read the selected window's cursor. `C-x k` kills the selected window's file. `C-x <left>` /
`C-x <right>` (`stepBuffer`, Emacs's previous-buffer / next-buffer) walk the selected
window's own history — back through what it showed, any buffer, then forward again (a new
switch drops the way forward); once its history runs out, back goes on through the recently
shown buffers. `<left>`/`<right>` alone repeat.

The tree's width (`useProjectStore.treeWidth`: dragged on its edge or `C-x {` / `C-x }`,
remembered, clamped so the windows keep 320px) and `treeHidden` (`M-x toggle-tree` / `C-x t t`; `C-x o`
brings it back) are layout state, not per-revision. In the project buffer `C-x o` moves
between the tree and the viewer (and on through any other windows); the tree opens files in
the selected window, and its `q` goes back to the diff.

**Both views of the tree share one fold state.** `useProjectStore.expanded` is the set of
open folders for all files and changed alike, kept across revisions and comparisons (only
`reset` — closing or opening a repo — clears it); `openFolders` opens every folder above a
path too, because the two views group folder chains differently (`java/com/acme` is one row
in the changed view and three in the full one). The changed view opens its folders as they
first appear in a comparison (`ProjectTree`'s seeding), after which they fold like any
other; the full view lists every open folder it reaches (`unlisted`), a level at a time.
The cursor is a path (`treeCursor`), so rows arriving or folding around it don't move it,
and while its row isn't shown it sits on the nearest folder above. `C-x v c` / `M-x changed`
(`toggleChangedOnly`) and `C-x C-j` / `M-x reveal` (`revealFile`, Emacs's dired-jump) put
it on the file on screen, opening its folders; `reveal` takes the diff cursor's file from
the diff (entering project mode, previewing it) and switches to all files for a file the
changed view doesn't list. Otherwise the cursor **follows the selected window's file**
(treemacs's follow mode: a `useWindowStore` subscription in `lib/project.ts`), however it
got there — opened, jumped to, `C-x o` — opening its folders, in the changed view only for
a file it lists; while the tree has the keyboard it waits, and follows once it lets go.

**The tree previews; it doesn't open.** Moving its cursor onto a file (after a 60ms rest,
so holding `j` reads nothing) or clicking one calls `lib/project.ts`'s `previewFile`, and
the tree keeps the keyboard: `useWindowStore.preview` (`{win, key, under}`) lays the file
over `targetWindow()` — `Window` renders `onScreen`, not `shown` — without touching
`shown`, any history or `recent`. An open buffer for it is shown as it stands; otherwise
it is read into `useFilesStore.preview`, a buffer outside `buffers` (so `C-x b` and every
list skip it) that the next preview replaces. It opens — `adopt`, same id, so the
`FileView` isn't remounted — on `RET`/double-click (`bufferFor` adopts a matching preview)
or when focus lands in its window (`Window`'s focusin → `openPreview`, which records a
jump): a click in the file, `C-x o`, `C-w l`, `C-x 1`. That's why a plain `select` of
the preview's window keeps it (the window store's subscription drops it only when the
window shows something else, another window is selected, or project mode ends), while
`display` and `selectWindow` — something deliberately shown — clear it first.
`applyComparison` clears it too. `currentPlace` falls back to the saved position because
the covered window's own view is unmounted.

**Picker previews** (`lib/picker-preview.ts`, `components/useFilePreview.ts`,
`state/picker-preview.ts`) belong to a single picker session. Grep and xref lists follow
the selected current location after 150 ms; `C-x b` / `C-x 4 b` preview existing file
candidates immediately. Normal `C-x b` previews diff/log/help across the whole frame,
covering the tree and project splits without changing navigation or the stored layout;
the real persistent buffer host moves into `FrameBufferPreview` and returns on cancel.
The other-window picker filters out every non-file candidate. `Window` keeps the
covered view mounted and laid out beneath a separate `FileView` (`peek`), so its exact
selection, scroll, and registered command view survive. Peek views never register as
the window's active view, track persistent positions, request occurrences, or take focus.
Location previews mark the target source line (kept visible in rendered Markdown too).
RET/result click hands loaded content to the normal navigation path before ending the
picker, which records one jump; C-g/Escape restores the covered view. Other-window
previews reuse a neighbor or create a temporary split, removed on cancellation or before
normal acceptance recreates it. A session caches at most eight reads, keyed by source
and path; late successes/failures, replaced pickers, and repo/comparison refreshes cannot
restore a cancelled preview. Tree previews stay underneath; pending tree reads are
suppressed while a modal owns the keyboard. The fuzzy finder does not preview yet.

`useProjectStore.filter` (`all` | `changed`, `C-x v c` / `M-x changed`) defaults to
`changed`: it narrows the tree to **the applied comparison's files** (`useRepoStore.diff`)
and shows deleted lines inline in the viewer. `all` lists the whole revision and hides
deleted lines. The tree's plain `c` key is unbound. It is a standing preference — `setSource` and `reset` leave it
alone — so it keeps following whatever is under review. The changed tree is synthesized
from those paths (`buildChanged`), never listed from disk. The finder doesn't narrow — any
file can still be found — but lists the changed files first, as a `changed` group (passed
to `fuzzy_files` as `only`), over an `unchanged` one (NeoPicker's `group`). Changed files
open through `openFileFromDiff`,
so a deletion reads from `baseSource`. Xref still indexes the whole revision —
definitions mostly live in files the change didn't touch.

The viewer marks a file's changes (`editor/diff-marks.ts`): gutter signs and line
tints always, removed lines as block widgets while `changed` is on, and optional word
emphasis in both modes. Blocks come from `lib/project-diff.ts`'s `changeBlocks` (one per
maximal removed+added run of a hunk) and only while the buffer reads the comparison's
new side (`changeForFile`: its source must be `ambientSource`, so a file opened at
the merge base shows no marks). A deletion has no new side: read at the old side
(`deletionForFile`), every line is tinted and signed as removed (`setDeletedFile`).
`] c` / `[ c` (`gotoChange`) walk a file's blocks by their first line, `] f` / `[ f`
(`gotoChangedFile`) the comparison's files in the changed-files
tree's order (`lib/changed-tree.ts`), opened at their first change, and `] u` / `[ u`
(`gotoFileToReview`, the tree's too) only the files with a unit still in To review
(`coverage.ts`'s `firstToReview`: a flag takes only its own unit out), at that unit, from
the file at hand and wrapping — in the tree from its cursor, previewing; the mode line says
`change i/n` from each window's published cursor line (`useUIStore.fileLines`).
`changeBlocks` is cached per `ChangedFile`. `editor/overview-ruler.ts` draws the same
blocks (`markedBlocks`) and the flags (`flaggedLines`) on a strip beside the scrollbar,
placed by CodeMirror's height map; it shows only while there's something to mark, and
makes room through `editorAttributes`, since CodeMirror owns the editor's classes.
`ShownBlock.showRemoved` follows `useProjectStore.filter === "changed"`; there is no
separate inline-diff preference, per-change expansion state, or reveal effect. Word emphasis
is independent: `ShownBlock.words` follows `useUIStore.diffHighlight` (`C-x v w` /
`M-x diffmode`) on visible new and removed lines. Block widgets must come from a
`StateField`, never a view plugin — CodeMirror rejects them there.

**Images show as pictures** (`components/ImageView.tsx`, `lib/images.ts`), in place of
the editor. A raster image (by extension: png, jpeg, gif, webp, avif, bmp, ico, apng) is
read as raw bytes by `read_image` (`revision::read_image`, ≤ 32 MiB, the same repository
boundary as `read_file`; a `tauri::ipc::Response`, so it arrives as an `ArrayBuffer`). It is
kept as a data URL in `FileBuffer.image`, with `content` `""`. A failed read leaves `image`
unset and the failure in `content`, shown as text. An SVG stays text: its picture is drawn
from `content` (`svgPicture`), and `C-c C-c` / `M-x image-toggle-display` switches it to
its source through the same `rawMarkup` set Markdown uses. A grep/xref preview at a line
shows the source. Every picture goes through `<img>`, which runs no script and fetches
nothing. `pictureChange` names the image's old side (`baseSource`, the old path for a
rename) when the buffer reads the comparison's new side; `ImageView` reads it itself and
drops a late reply once the comparison names another. Before and after share one scale
(the smaller of their `fitScale`s) and a grid row, so a change of size shows. When a picture replaces a mounted
editor, `FileView` drops the view (`setView(null)`, `registerFileView(…, null)`), so no
command reads a destroyed one. Images have no lines: `ImageView` dispatches the `viewer`
keymap itself, `r` / `!` / `u` take the whole file, and the line keys say so. `] f` walks
changed images along with text files (other binary files are still skipped).
`npm run test:images` covers them.

**Markdown renders in place** (`editor/markdown-view.ts`, on for `.md`/`.markdown`/`.mkd`
unless `M-x markdown-markup` put the buffer in `useFilesStore.rawMarkup`). The document stays
the file's text — line 42 is still line 42 — so everything line-anchored (change marks,
flags, notes, Swiper, vim, saved places) works untouched; decorations only hide markup and
draw what it means: headings by weight and a rule, emphasis, inline code, links by their text
(the address in a tooltip), bullets/numbers/task boxes in a box per nesting level that wrapped
lines hang under (`padding-left` + negative `text-indent`, so a widget inside sets
`text-indent: 0`), quotes and GitHub's `> [!NOTE]` alerts, tables in aligned monospace
columns (natural widths measured *as shown*, through the same inline walker with a
counting `Sink`), rules, dimmed frontmatter and link definitions. Rendered table rows use
flex layout with `.cm-md-table-cell` marks around the actual source text: columns shrink
to fit the pane, text wraps within each cell, and borders stretch to the tallest cell.
`TableCellWidget` supplies empty/missing cells and the header rule. Unannotated delimiter
rows render as a 1px rule, with their line number hidden to avoid overlapping the next row;
inspection or annotations restore their normal source height and line number. A revealed
row uses `cm-md-table-raw` and ordinary source layout. Prose is `--prose`, wrapping
at `--md-measure` through `padding-right` so tints and flags still span the line; code,
tables and the removed-line widgets stay `--mono`. A **state field** joins soft newlines
within paragraphs and tasks with a space, consuming continuation indentation and quote
prefixes. Explicit hard breaks, block boundaries and alert labels retain their newlines.
Paragraphs containing the focused cursor/selection, Swiper's current line, change signs
(including removal anchors and deleted files), or flags keep their source rows, so merging
cannot lose a gutter sign or misplace a line tint. These rows carry `cm-md-source` and
use the full pane width instead of `--md-measure`, avoiding short tails wrapped just
before a source newline. Inline formatting remains a **view plugin**
over the viewport; it skips prefixes already consumed by the field. Focus is synchronized
through a state effect from a microtask, reading `activeElement` so app focus changes do
not flip the layout. `npm run test:markdown` runs the layout and navigation regressions in
headless Chromium (`CHROME_BIN` overrides the executable). Two kinds of lines keep
their raw markup: **the cursor's (or the selection's) while the editor has the keyboard**
(`activeElement`, not `hasFocus`, which also asks the window), so what the file says is where
you are; and **the lines of a change whose diff is shown** (`diff-marks.ts`'s
`shownChangeLines`), so a markup-only change is never out of sight. Brackets with no
definition behind them (`[WIP]`) aren't links. The view's marks wrap the syntax highlighter's
spans, so a colour that must win is written for `.x *` too. Links follow (`lib/markdown.ts`'s
`followLink`) on `C-c C-o`, `M-.` and Ctrl+click — `gotoDefinitionAt` tries a link first in
Markdown: a path relative to the file (`/…` from the root) opens at the same revision, at the
heading its `#…` names (GitHub's slugs, `-1` for repeats), a folder shows in the tree, `#…`
alone is a jump within, an address outside the repo is copied (there is no browser to hand it
to); each is a `recordJump`.

**`C-s` is Swiper** (`editor/swiper.ts`; `M-x swiper`), and CodeMirror's own search keymap
is off in every editor, so `C-f` is vim's page down again rather than a find panel. The
minibuffer lists the lines that match, in a fixed ivy-height window; the file follows the
selection (cursor on the first match, recentered only when off screen) and lights every
match in view from a view plugin over `visibleRanges`; `RET` records the jump from where
the search *started* (`recordJump(place)`, since the cursor has already moved), `C-g` puts
the selection and the scroll back. Matching is `lib/swiper.ts`, ivy's `ivy--regex-plus`:
in-order words, `!` negation, smart case, Emacs regexp syntax (`(` literal, `\(` a group)
with a literal fallback. The selection is held as a *line*, so narrowing keeps it or moves
on to the next match (`nearestHit`).

Accepted Swiper and native Vim searches persist in `state/search.ts`: the shared
query/matcher, original direction, and whether its highlights are visible.
`n` / `N` (`M-x search-next` / `search-prev`) repeat from the
live cursor with wraparound, visiting individual occurrences in files and matching
rows in the diff, tree and help. The log's commit finder is independent (see below).
Files and diffs accept counts. `:noh[lsearch]` followed by `RET`
hides marks without forgetting the query; repeating reveals them again. `ESC` and `C-g`
cancel prompts/selections without clearing accepted search highlights, as in default
Evil. The global `:` binding reads the colon command from any buffer; the viewer
handles its own binding to preserve literal colons in Vim motions. Clearing removes
native overlays in every registered project view as well as shared highlights.
`editor/swiper.ts` adopts accepted native `/`, `?`, `*`, and `#` searches into the
shared matcher, preserving regex syntax, case, word boundaries and direction; cancelled
or invalid native queries preserve the accepted search. Modal editors retain native Vim search.
Files cache searched lines and occurrence indexes by document, marked blocks and matcher;
n/N uses binary search over the cached hits instead of rebuilding and rescanning the
file. Cursor-only moves and a no-op `reveal` do not notify every search subscriber.
The project tree and help also highlight and navigate the shared search.
CSS highlights aggregate ranges by owner, so one window cannot erase another's matches;
each owner must unregister its ranges on unmount/destruction.

A file's search also reads the lines the comparison's changes **took out**, only while
`changed` is on (`ShownBlock.showRemoved`). Each sits just above where it went, labelled
with its old number and `−` (`searchedLines`, from `markedBlocks`). Search never changes
deleted-line visibility. The widget's lines aren't the document, so the cursor goes to
the line below them, a frame later `scrollToRemoved` brings the line itself on screen, and
their matches light through `markMatches`' CSS highlights (re-applied after every update,
since a redrawn widget loses them).

The diff buffer and the log have `C-s` too; each registers its starter with
`setListSwiper`, which `M-x swiper`'s `swiperHere` dispatches to. The diff uses
`lib/swiper-list.ts`'s `swipeList` and searches `buildRows` with **everything unfolded** — so folded files, hunks
and sections are found — and shows a hit by `setFolds(reveal(original, row))`, always from
the folds it started with, so moving on folds the last one again; the cursor follows by
row *key* (`seekKey`) once the rows re-render. Its matches on screen are CSS custom highlights (`markMatches`), not markup;
**delete a highlight name before setting it** — WebKitGTK repaints on the name being added,
not on it being replaced.

The log's **Search commits** picker searches only loaded subjects, starts empty on
every opening, and never filters or highlights the log rows themselves. It reuses
`SwiperPrompt` with `shareSearch: false`: no global history recall, acceptance, or
highlight changes. Its accepted matcher is local to `LogBuffer`, used only for n/N,
and resets on a repository, ref/base or log epoch change. Scope changes close its
owned prompt and reject stale callbacks. `:noh` from the log still clears global
highlights, as it does from any buffer. The colon prompt uses `.mb-line-ex` to put
the input directly after `:`; other prompts keep their usual spacing.

### Cross-references

`xref/java.rs` parses every `.java` file once into a cached index, keyed by
`(root, ProjectSource)` so a branch index never mixes in the checkout's version of a
file. The index stores syntax and *declarations* — each file's `package`/`import`s,
each type's members, supertype names, method arity, and declared types — but never
resolved edges. Everything hangs off one primitive:

```rust
resolve(index, file, node) -> Found(Target) | Ambiguous(Vec<DefId>) | Unresolved
```

Go-to-definition is `resolve` at the cursor; find-references is `resolve` at every
occurrence that matches by name. Resolution is **lazy** (per query, never at build
time), so index warm-up cost doesn't grow with it. It proceeds in three tiers:
an in-file **scope walk** for locals/parameters/catch-and-for bindings; **type
resolution** by explicit import → same package → wildcard → project-wide name; and
**member resolution**, which types the receiver via the first two, looks the member up
on that type, walks `extends`/`implements`, and splits overloads by argument count.
A member named with no receiver (`foo(..)`, a bare field) is looked up in the enclosing
types, innermost first, then in what `import static` brings in — a single import naming
it before the `.*` ones, as in Java; a name inside an `import` line resolves to the type
(or, in `import static`, the members) it spells.
Chained calls recurse through a method's declared return type. Locals aren't indexed
(too many, each visible in one method) — they're `Target::Local`, identified by byte
offset.

Failing to resolve splits into **two different answers**, and conflating them is what
makes navigation lie:

- **`External`** — resolved to something outside the project: a JDK/jar type, a member
  of one (`import static org.junit.Assert.assertEquals` included), a member absent from
  every type that could declare it when their supertype chains are fully visible, or an
  unresolvable identifier shaped like a type (`System`, `Math`). Nothing declared here
  can be the answer, so `find_definition` returns **nothing** rather than falling back,
  and `find_references` **drops** the occurrence. `books.add(..)` on a `List` must not
  land on some unrelated `add` in this repo.
- **`Unresolved`** — genuinely undecidable: `var`, generic element types, or a member
  missing from a type that extends something we can't read. Here a
  kind-filtered name match is still the best guess, so `find_definition` falls back to
  it and `find_references` keeps the hit as unconfirmed.

So **the picker only appears when resolution genuinely couldn't decide** — never for a
symbol we know isn't ours.

#### JavaScript and TypeScript

`xref/js/` reads `.ts`/`.tsx`/`.mts`/`.cts`/`.d.ts`/`.js`/`.jsx`/`.mjs`/`.cjs` (and, through
`sfc.rs`, `.vue`/`.svelte`/`.astro`) and keeps Java's contract, but its index is **lazy**:
building it reads every file's text and the project's config, and a file is parsed only
when a query needs it (a `OnceCell` per file) — the import chain a definition follows, the
files find-references' plain-text prefilter keeps — so a monorepo costs what a query
touches. Columns are UTF-16 both ways.

Imports resolve the way the project's own tooling resolves them, from the revision under
review — never `node_modules`, which a revision that isn't checked out doesn't have.
`project.rs`: relative paths probed as TypeScript does (`./x.js` → `x.ts`, extensions,
`index.*`, a folder's `package.json`); the configs that include the file, nearest first
(`tsconfig`/`jsconfig` `paths`, `baseUrl`, `extends` chains, solution-style roots; JSONC via
`jsonc.rs`); `package.json` `imports` (`#x`); workspace packages by `name`, through
`exports` or their entry fields, with `dist/…` read back as `src/…` since builds aren't
committed. `config.rs` adds aliases from bundler and framework config, read **without
running it** — `alias` objects and arrays (Vite, webpack, Rollup, Nuxt, Astro, Babel),
`alias.set(..)`, Jest's `moduleNameMapper`, SvelteKit's `kit.alias` — evaluating only
literal paths and the usual spellings (`path.resolve(__dirname, 'src')`,
`fileURLToPath(new URL('./src', import.meta.url))`); plus what frameworks add unsaid:
SvelteKit's `$lib`, Nuxt's `~`/`@`/`~~`/`@@` (`app/` in Nuxt 4), Vue CLI's `@`, Quasar's
folders. A bare specifier that's a declared dependency, a Node builtin, a virtual module
(`virtual:`, `$app/`, `astro:`) or merely package-shaped is **External**; one we couldn't map
(`@/x` with no alias found) is **Unresolved**, never External.

`resolve.rs`: a name resolves through local scopes (`scope.rs`, TypeScript's type and value
spaces kept apart), the module's top level — an import follows the export through
re-exports, `export *` and CommonJS (`require`, `module.exports`) — then the project's
globals (`declare global`, a script's top level, an auto-import's `typeof import('x')['y']`)
and the runtime's (`builtins.rs`, External). A member types its receiver from declarations
only — annotations, `new`, declared return types, object literals, `this` in a class,
constructor parameter properties, `this.x =` in plain JS — and walks `extends`; a miss on a
fully visible TypeScript declaration is External, anything else Unresolved. The few
inferences it does still start from a declaration: a destructured name takes the type of
what's destructured, key by key; arrays carry their element type into `for … of`, `a[i]` and
the callbacks of `map`/`filter`/`find`/…; a union looks a member up in every variant (the
discriminant answers Ambiguous, a narrowed member one variant); and a handful of library
calls whose shape is the point of them are modelled (`known_call`: `useState`, `useRef`,
`useMemo`, Vue's `ref`/`computed`/`reactive`/`defineProps`, Svelte's runes; `store_state`:
a Zustand `create<State>()` hook's selectors). An intrinsic element's event handler
parameter is the DOM's. In JSX `<div>` is
External, `<Foo>` resolves as a name, and an attribute resolves to the component's
destructured prop or props member. A module specifier resolves to its file
(`Target::File`), so find-references on a module lists its imports; references also follow
an import that renames the symbol (`{ x as y }`, a default import).

Single-file components are one program each (`sfc.rs`): the scripts (Astro's frontmatter
too) copied verbatim and every template expression copied **in place** as a statement of
its own (`;expr;`, parenthesized when it starts like a block), everything else blanked — so
the virtual code is byte-for-byte as long as the file and every tree position is a file
position. What the program can't say goes in side tables (`Template`): the names a template
binds and where they're visible (`v-for`, slot props, `{#each}`, `{#await}`, `{@const}`,
`let:`), and component tags (`<my-button>` → `MyButton`, `Located::Tag`). The scanner steps
whole characters, and a file it trips on is left unindexed (`catch_unwind`), never fatal.
`templates.rs` adds what templates and conventions reach: a tag resolves through the
script, then globally registered components (a `GlobalComponents` declaration such as
unplugin's `components.d.ts`, `app.component('Name', X)`), then Nuxt's `components/` names
(`base/Button.vue` → `BaseButton`, `Lazy…`), then the framework's own (External); a Vue
template name sees `defineProps` and the Options API (`props`, `data`, `computed`, `methods`,
`inject`, `setup`'s return) and reads refs unwrapped; Svelte's `$store` reads `store`; a
Nuxt app's undeclared names come from `composables/`, `utils/`, `shared/` (and
`server/utils` on the server), as do `#imports` and `#components`; Vue's and Nuxt's
auto-imported API is External. A function with no declared return type that returns one
expression has that expression's type — a composable's `return { user }`.

Angular (`angular.rs`) reads the same way: an `.html` file is a template program, and a
component's inline ``template: `…` `` is laid out in place as the body of an arrow function
(``template: (()=>{ ;title; })``, `sfc::inline_angular`). Pipes come out of expressions as
tags (`value | date:fmt` → `value`, `fmt` and a `date` tag), as do element selectors,
plain attributes that may select a directive, and `[input]`/`(output)` bindings, each with
its element; control flow (`@if (x; as a)`, `@for (i of xs; track …; let k = $index)`, `@let`)
and `*ngFor`/`*ngIf` microsyntax bind template names, `#ref` across the template. The
decorator index (`Angular`, built the first time a template asks) maps element and
attribute selectors, pipe names and `templateUrl`s to their classes: a template's free name
is a member of its component (never the module's), an element its component, an
input/output the element's component's member (else a directive selected by that name),
and anything no project declaration matches — `titlecase`, `ngModel`, `[src]` — is
External. Find-references on a component also finds its selector in templates
(`angular_names`). A template binding takes its type from what it binds (`TemplateBinding.of`:
`v-for`, `{#each}`, `@for` take elements, `@if (x; as a)` the value), and calling a signal
(`signal<T>()`, `computed`, `input.required<T>()`, `model`) reads its value.

Stylesheets (`.css`/`.scss`/`.sass`/`.less`, and components' `<style>` blocks) are
tokenized by `css.rs`, not parsed — custom properties, Sass variables/mixins/functions/
placeholders, LESS variables, and a CSS module's classes (`&__title` composed with its
rule's class), each `Token` with its block — and resolved by `styles.rs` to
`Target::Style`: a custom property to every declaration in the project (a theme's overrides
are all its definition: Ambiguous); a Sass/LESS name through its blocks outward, then what
its sheet loads (`@use` by namespace or `as *`, `@forward`, `@import`, found as Sass finds
partials and `_index` files, and through the project's aliases — `Project::expand`), with
`sass:` modules and undeclared functions (`rgba`) External; a CSS module's class from a
script's `styles.card`/`styles.cardTitle` (`Ty::CssModule`) or a named import. A `@use` path
opens its stylesheet. References from a stylesheet definition list its stylesheet uses and,
for a module class, only the scripts' *proven* uses — a class name is any word.

**`M-x xref-audit`** (`js::audit`) resolves every import, re-export, `require` and `import()`
of the revision and lists the ones nothing accounts for, grouped by how they start (`@/…`,
`./…`, a package) — how to see why navigation falls back to names in a project whose setup
isn't read yet. The same from a terminal, on any checkout:
`REVIEW_ME_AUDIT=/path/to/repo cargo test audit_from_env -- --ignored --nocapture`;
`audit_names_from_env` resolves every *name* too and tallies the undecided by syntax.

`find_references` name-matches first (the cheap prefilter) and resolves only the
survivors. An occurrence proved to be a *different* symbol is **dropped**; one that
can't be proved either way comes back with `confirmed: false` and is shown in a
separate section. Nothing is silently omitted — a missed caller is a worse failure than
a spurious one in a review tool. `rank` puts confirmed hits first, then same-file.

The frontend binds emacs-xref keys in the viewer (`editor/viewer-keymap.ts`, an Alt
keymap rather than vim mappings — codemirror-vim's own `C-o`/`C-i` jump list anchors
marks into a document the viewer replaces on every file open, so it can't follow a jump
across files): **`M-.`** definition, **`M-?`** references, plus
`M-x definition`/`references` (`M-,` back is global — see below). A Ctrl/Cmd+click (`editor/xref-click.ts`) also
jumps to definition; it and `M-.` both route through `xref.ts`'s
`gotoDefinitionAt(line, col)`. The index is warmed in the background on repo
open/refresh (`applyComparison`).

The viewer marks **the other occurrences of the symbol under the cursor** once it rests
there (`editor/occurrences.ts`). Where a resolver reads the language the index answers (`xref::occurrences`:
find-references' drop rule over one file, so a field and a same-named local stay
apart); it never waits for the index lock, and says `None` when the index isn't built
for that revision. Elsewhere — or when the index can't say, or read the file before it
changed on disk — the word matches by name, skipping keywords, comments and literals by
their highlight tags. Columns cross the wire in UTF-16 units, CodeMirror's.

**History** (`state/history.ts`'s `useHistoryStore`) is back/forward, as a browser or
Emacs 29's xref keeps it: **`M-,`** back, **`C-M-,`** forward, both global, and a new move
drops the way forward. A `Place` is a spot in a file at a revision, a diff row (path +
line, read from `useUIStore.diffCursor`, put back through `diff-view.ts`'s `moveDiffCursor`),
or a log commit (`log.ts`'s `logCursor` / `moveLogCursor`). `lib/jumps.ts`'s
**`recordJump`** records the selected window's place and is called by the navigation
*gestures* — `navigateTo`, `openFileInProject`, `openFileFromDiff`, `visitCounterpart`,
`M-g g`, `C-x b`, `C-x g`, `M-x diff` — and deliberately not by `visitFile` or
`showBuffer`, which they share, so `lib/history.ts` can reuse them to go back and forth
without recording the place it's leaving. Recording inside `navigateTo` rather than
`gotoDefinitionAt` also means dismissing the picker records nothing; small moves (`] c`,
`j`) aren't recorded at all. Going to a file already shown in another window selects
that window — after `C-x 4 .`, `M-,` returns to the test beside the code. `applyComparison`
clears the history whenever the comparison (or its revision) changes.

## Extending

- **New backend command:** add logic to a feature module, a thin `#[tauri::command]` in
  `commands.rs`, register it in `lib.rs`'s `invoke_handler!`, and add an `invoke<T>`
  wrapper in `src/lib/tauri.ts` (+ a TS type mirroring the Rust struct).
- **New tree-sitter language:** add a resolver module under `xref/` and its extensions to
  `xref/mod.rs`'s `Lang` dispatch (and `indexed_extensions`). The capture-name → `SymbolKind` map is the contract.
- **Anything that reads repo content:** take a `ProjectSource` (project/browse reads) or a
  `ReviewScope` (tag reads) rather than assuming the working tree — that assumption is
  exactly what branch comparison broke.
- **New comparison mode:** a `DiffSpec` variant needs a matching `Comparison` variant
  (metadata for the header/status bar/clean state), a `ReviewScope` variant, a `Snapshot`
  arm in `tags.rs`, `sameSpec`/`comparisonLabel`/`scopeForSpec` cases, and
  `ambientSource`/`baseSource` cases so project mode follows it. If it involves a branch,
  take it from `useRepoStore.reviewBranch` rather than adding another branch picker.

## CodeMirror gotchas (carried from video-studio)

- The editor wrapper needs an explicit height chain or it collapses (see
  `.project-viewer .cm-editor { height: 100% }` in `styles.css`).
- App keys inside the viewer must check vim insert mode and type a literal char there —
  see `editor/cm-shared.ts` (`inVimInsertMode`; `AppShell`'s `isTypingTarget` uses it too).
  Don't rely on keymap precedence; read the authoritative vim state from the view. `:`
  opens the bottom `:noh[lsearch]` prompt through `viewerKeymap`; defer to Vim while it
  expects a literal character (`f:` / `t:`). Modal editors retain Vim's own ex prompt.
- `@uiw/react-codemirror` puts `basicSetup`'s keymaps ahead of our extensions, and every
  keymap runs before `vim()`'s own keydown handler — so CodeMirror's default keymap took the
  arrows (and Home/End/PageUp/PageDown) from vim, dropping a visual selection. The viewer
  hands them to vim (`vimNavKeymap`), as `vimEscapeKeymap` does `Ctrl-[`. The cursor's line
  must stay see-through (`gruber-darker.ts`): the selection is drawn under the lines.
- codemirror-vim's ex commands are **global**: modal editors share `editor/vim-modal.ts`
  and take turns with `claimModalEditor` (its release only clears a still-current claim).
- In a `@uiw/react-codemirror` modal editor (see `NoteEditorHost`): keep `basicSetup` and
  `extensions` identity-stable (the wrapper reconfigures on change), prefer an uncontrolled
  `value`, and turn **autocompletion off** for prose — with Markdown loaded, a pending
  completion's `Escape` binding swallows a quick `<Esc>` out of insert mode. Put
  `Prec.highest(vim())` first so vim reads keys before any other keymap.

## Testing

### Required coverage

**Frontend and backend behavioral changes must include automated tests in the affected
layer.** New features need tests for their observable behavior; bug fixes need a
regression that reproduces the failure before the fix. Changes spanning Tauri IPC,
shared payloads, review scopes or revision selection require tests on both sides.
Frontend IPC mocks do not replace backend integration tests, and Rust tests do not
replace browser tests for interaction, rendering or focus.

Test meaningful outcomes and invariants with explicit expected results. Cover relevant
failure paths and boundaries as well as success; do not mirror the implementation,
reproduce its algorithm in a mock, or rely on large DOM snapshots. Reuse the existing
suites and fixtures. Documentation-only changes need a document/diff check, without
new runtime tests.

### Frontend tests

Use `tests/support.ts` (assertions, lifecycle hooks, condition waits, deferred promises,
strict IPC mocks) and `tests/fixtures.ts` (domain fixtures and store reset).

- Exercise pure functions and Zustand stores directly for review classification,
  progress, diff algorithms, tree ordering and navigation state.
- Mount real React/CodeMirror components for user workflows. Exercise keys, clicks,
  selection, rendering and actual focus, and check the resulting state and IPC scope.
- Mock only the Tauri boundary. Configure every expected command explicitly;
  unexpected IPC, uncaught browser errors and empty suites must fail the run.
- Use controlled promises to test replies finishing out of order. Check that late
  successes and failures cannot overwrite a newer repository, comparison, revision,
  preview or edit. Include cancellation and write failure cases where relevant.
- Wait for observable DOM/state conditions rather than fixed delays. Reset stores and
  mocks, close requests, unmount components and destroy/unregister editor views between
  tests so a test cannot depend on the previous one's state.
- For keyboard/editor changes, cover prefix cancellation and scope ownership, Vim
  insert-mode coexistence, and focus transfer/restoration as applicable.

`scripts/browser-tests.mjs` runs Vite + headless Chromium with real browser time, an
ephemeral loopback server and isolated profiles. Preserve real layout/focus behavior;
`CHROME_BIN` overrides the browser executable. Register new suites in `test:frontend`
and keep their TypeScript included in `tsconfig.tests.json`.

Existing suites: `test:coverage` (review classification/progress, not code-coverage
instrumentation), `test:algorithms`, `test:navigation`, `test:loading`, `test:keyboard`,
`test:focus` (where the DOM focus ends up after the minibuffer closes or windows change),
`test:review`, `test:log` (full-range progress, paging, refresh and stale replies),
`test:whole-commit` (marking whole commits reviewed: confirmation, batches, failures, stale replies),
`test:grep` (bottom search picker, scopes, dismissal, project navigation and cancellation),
`test:previews` (grep/xref/buffer candidates, focus, adoption, restoration and stale reads),
`test:images` (pictures, before/after, failures, stale old-side reads, keys, SVG toggle),
`test:dependencies` (external dependency buffers, previews, read-only guards, tree isolation, uniquify, origin reconciliation),
`test:jsdoc` (documentation highlighting), `test:markdown` (layout and
navigation), and `test:resolve` (flag selection, confirmation and resolution).

### Backend tests

Use real Rust feature modules and temporary Git/filesystem fixtures. Shared helpers
live in `src-tauri/src/test_support.rs`; pure logic such as counterpart ranking can use
plain data. Use local Git configuration, never the user's repositories or persisted
review state. Do not change process-wide Git or HOME environment variables inside
parallel tests.

- Test feature logic and the command composition that makes it observable. Changes to
  note mutations/exports must exercise the actual `commands.rs` functions through
  creation, editing, removal/resolution and export updates, as applicable.
- For Git writes, assert the committed tree, HEAD/branch, index, worktree bytes and
  surviving marks as relevant. Cover existing staging, external changes between
  prepare/commit/abort, rejected operations and preservation of unrelated work.
- For persistence, cover malformed/truncated JSON and failed saves without losing the
  previous data. Use deterministic failures or narrow injected storage callbacks
  (`prepare_with`) to test rollback, partial success, retry and restart recovery.
- For file access and browsing, cover invalid/missing paths, repository boundaries,
  symlinks, invalid text encodings and existing destinations as applicable. Tests must
  leave files outside their temporary fixtures untouched.
- Verify comparison/scope isolation: operations using one scope must not remove or
  return another scope's marks, even when paths, ranges or supplied IDs overlap.

**`xref`'s symbol index is a process-global `Mutex`.** Any test that builds or queries
the shared index must hold `xref::TEST_LOCK` for its entire body. A filtered test passing
alone is insufficient; the complete suite must also pass with normal parallelism.

Reviewed-commit preparation persists its HEAD, branch, index tree, tag ids and eventual
commit oid in the worktree Git directory's `review-me-prepared.json`. Keep tests for
snapshot validation, rollback that preserves newer staging, and cleanup retries across
restarts. A later commit preflight also finishes pending cleanup. `storage.rs` atomically
replaces JSON using a temporary file in the destination directory; preserve tests for
failed writes and the previous contents.

### Required validation

Before reporting a behavioral change complete or committing it, run both full suites:

```bash
npm run test:frontend
(cd src-tauri && cargo test --locked)
```

For frontend changes, also run `npm run build`. It checks strict application TypeScript
and the production bundle; it does not replace the tests. `test:frontend` additionally
type-checks the test sources. Run targeted tests during development, then the full
suites to catch shared state and integration regressions.

Resolver, import/configuration or indexed-revision changes also require the affected
large-fixture validation. The fixtures live in `$REVIEW_ME_SAMPLES` when it is set
(`test_support::samples_dir`; the generators write there too), else in the project root.
Set them up from the project root when needed:

```bash
./scripts/make-java-sample.sh
(cd src-tauri && cargo test --locked --lib xref_validate -- --ignored --nocapture)
./scripts/make-frontend-samples.sh
(cd src-tauri && cargo test --locked --lib xref::js::validate::validate -- --ignored --nocapture)
```

The Java fixture exercises a multi-package project. The JavaScript/TypeScript fixtures
are pinned Vue core, Next commerce, shadcn/ui, SvelteKit, Angular realworld, Nuxt movies,
vitesse, Starlight, Express and Bootstrap repositories. Explicit validation must fail
on missing or empty fixtures. Do not silently skip samples or loosen thresholds just
to make a run pass; intentional changes to resolver baselines need measured results
and an explanation. The environment-driven xref audit helpers are diagnostic tools.

Report the checks actually run, their results, and any ignored or blocked checks.
Never describe an unrun or fixture-skipped check as passing. If the environment blocks
a required check, state the exact blocker instead of weakening the test or hiding it.
