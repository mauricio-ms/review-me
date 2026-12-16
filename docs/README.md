# review-me documentation

review-me is a desktop tool for reviewing code written by LLM agents. It shows a git diff
the way magit does, and you drive it with Emacs keys, reading files with Vim. Each change
starts *to review* until you mark it reviewed, flag it or ignore it. Notes on what to fix
are exported as Markdown, with the code each one is about, for the agent to act on. You
can review three things: the uncommitted working tree, a branch against its base, or one
commit at a time from a commits buffer. Around the diff there is a project buffer, so you
can read any file of the revision under review, with cross-references, search and test ↔
code jumps.

These docs are organised **by feature**, not by file. Each page explains one thing you
see or use, then shows where it lives in the code, with excerpts. The
[README](../README.md) is the public overview: what the tool is, how to install it and a
quick start.

Keys are written in Emacs notation: `C-x` is Ctrl+x, `M-x` is Alt+x, `S-` is Shift, and
`C-x 4 .` is a sequence: Ctrl+x, then `4`, then `.`. `RET` is Enter and `TAB` is Tab.
Inside the app, `C-h b` lists every key and command. It is generated from the keymap, so
it is always the complete list.

## How to read a page

Every page follows the same template:

| Section | What it holds |
| --- | --- |
| **What happens** | the behaviour, as the person reviewing sees it |
| **How it works** | the mechanism, step by step |
| **Where it is** | a table: part → file → symbol |
| **Code** | short excerpts, each with its `file:line` |
| **Decisions** | what was chosen, why, and what was turned down |
| **Tests** | what covers the feature |
| **To change** | recipes: "to change X, edit Y" |
| **See also** | related pages |

A section is left out when it doesn't apply.

**About the references:** line numbers are from when the page was written and drift as
the code changes. The **symbol** (a function, type, constant or component name) is the
stable reference: if a line doesn't match, search for the symbol. Excerpts sometimes
leave parts out, always marked `// …`.

## Index

**[1. Reviewing changes](1-reviewing/README.md)**: the review loop, and where each mark
can be made.

| Page | Feature |
| --- | --- |
| [Comparisons](1-reviewing/comparisons.md) | working tree, branches, commit; read-only history; one loading path |
| [The branch under review](1-reviewing/branch-under-review.md) | the app's own "checkout", `M-x checkout`, `M-x compare`, the base |
| [The diff buffer](1-reviewing/diff-buffer.md) | sections, rows, folds, word diff, opening files |
| [Generated files](1-reviewing/generated-files.md) | the `generated` label, `M-x ignore-generated` |
| [Marks](1-reviewing/marks.md) | reviewed, flag, ignore, unmark; section precedence; `M-x clear` |
| [Anchoring](1-reviewing/anchoring.md) | anchors, sides, scopes, re-anchoring, `.review-me/` |
| [The commits buffer](1-reviewing/commits-buffer.md) | the log, its range, row and range progress, `M-x show` |
| [Whole-commit review](1-reviewing/whole-commit-review.md) | `r` on commits, after a `y` / `n` |
| [Notes](1-reviewing/notes.md) | the note editor, the Markdown export, `M-x export` |
| [Resolving flags](1-reviewing/resolving-flags.md) | `x` in the diff, the log and the project buffer; the resolved archive |
| [Committing reviewed changes](1-reviewing/committing-reviewed-changes.md) | `C-x v v`: stage and commit only what was reviewed |

**[2. The project buffer](2-project/README.md)**: files as revision-aware buffers, project
mode.

| Page | Feature |
| --- | --- |
| [The file tree](2-project/file-tree.md) | changed vs all files, folder chains, previews, follow mode, `] u` |
| [The file viewer](2-project/file-viewer.md) | CodeMirror and Vim, change marks, deleted lines, the overview ruler, occurrences |
| [Markdown](2-project/markdown.md) | Markdown rendered in place, following links |
| [Images](2-project/images.md) | pictures, before and after, SVG source |
| [JSDoc](2-project/jsdoc.md) | JSDoc highlighting and navigation |

**[3. Getting around](3-navigation/README.md)**: every way to a place, and back.

| Page | Feature |
| --- | --- |
| [Keys and commands](3-navigation/keys-and-commands.md) | `M-x`, the keymap table, help, the minibuffer, `y` / `n`, every key |
| [Windows and buffers](3-navigation/windows-and-buffers.md) | splits, the other window, `C-x b`, `C-x ←` / `→`, the diff taking the frame, where the keyboard goes |
| [Picker previews](3-navigation/picker-previews.md) | candidates shown in place before `RET` |
| [The file finder](3-navigation/fuzzy-finder.md) | `C-x C-f`: changed files first |
| [Repository search](3-navigation/repository-search.md) | `C-x p g`: literal text across the revision |
| [Search](3-navigation/search.md) | `C-s` Swiper, `n` / `N`, Vim's `/`, `:noh` |
| [Cross-references](3-navigation/cross-references.md) | `M-.`, `M-?`, the four answers, Java, Rust, Go, Python |
| [Cross-references in JavaScript and TypeScript](3-navigation/cross-references-javascript.md) | imports, aliases, components, Angular, stylesheets, `M-x xref-audit` |
| [Dependency navigation](3-navigation/dependency-navigation.md) | `M-.` into `node_modules`, source jars / `javap`, Cargo, Go modules, Python packages |
| [Test and code](3-navigation/test-and-code.md) | `C-x 4 t` by naming convention |
| [Jump history](3-navigation/jump-history.md) | `M-,` / `C-M-,` |
| [Yanking](3-navigation/yanking.md) | `y` to the system clipboard |

**[4. The app](4-app/README.md)**: from launch to a review; known limitations.

| Page | Feature |
| --- | --- |
| [The start screen](4-app/start-screen.md) | recent repositories, `M-x open`, where opening lands |
| [Projects](4-app/project-discovery.md) | `C-x p p`, `M-x project-paths`, discovery |
| [Appearance and the desktop](4-app/appearance-and-desktop.md) | text scale, tokens, paths, the mode line, title bar, `M-x version`, the icon |

**[5. Development](5-development/README.md)**: from a change to a release.

| Page | Feature |
| --- | --- |
| [Developing review-me](5-development/development.md) | prerequisites, run, build, `install.sh`, the architecture, recipes |
| [Testing](5-development/testing.md) | the suites, fixtures, what a change must cover, validations |
| [Versions and releases](5-development/releasing.md) | version numbers, tags, the release workflow |
| [The README demo](5-development/readme-demo.md) | recording the README's animation |
| [Data and files](5-development/data-and-files.md) | `.review-me/`, `repo-library.json`, atomic writes |

## Map: feature → where it lives

| Feature | Main files |
| --- | --- |
| Opening a repository, applying a comparison | `src/lib/open-repo.ts`, `src-tauri/src/repo.rs`, `src-tauri/src/diff.rs` |
| Branches, the review branch and its base | `src-tauri/src/branches.rs`, `src/components/CheckoutBranchHost.tsx`, `src/components/BranchCompareHost.tsx`, `src/state/repo.ts` |
| The diff buffer | `src/components/DiffBuffer.tsx`, `src/lib/word-diff.ts`, `src/lib/diff-view.ts` |
| Marks and progress | `src/lib/review-actions.ts`, `src/lib/coverage.ts`, `src-tauri/src/coverage.rs`, `src-tauri/src/tags.rs` |
| Anchors and `.review-me/` | `src-tauri/src/tags.rs`, `src-tauri/src/review_dir.rs`, `src-tauri/src/storage.rs` |
| The commits buffer | `src/components/LogBuffer.tsx`, `src/lib/log.ts`, `src/state/log.ts`, `src-tauri/src/commits.rs` |
| Whole commits, resolving flags | `src/lib/whole-commit.ts`, `src-tauri/src/whole_commit.rs`, `src/lib/resolve-flags.ts` |
| Notes and the export | `src/lib/notes.ts`, `src/components/NoteEditorHost.tsx`, `src-tauri/src/notes.rs` |
| Committing reviewed changes | `src/components/CommitReviewedHost.tsx`, `src-tauri/src/review_commit.rs` |
| Generated files | `src-tauri/src/generated.rs` |
| Project mode, file buffers | `src/lib/project.ts`, `src/state/files.ts`, `src/state/project.ts`, `src-tauri/src/revision.rs` |
| The tree | `src/components/ProjectTree.tsx`, `src/lib/changed-tree.ts`, `src-tauri/src/tree.rs` |
| The viewer | `src/components/FileView.tsx`, `src/editor/` (`diff-marks.ts`, `overview-ruler.ts`, `occurrences.ts`, `markdown-view.ts`, `jsdoc.ts`, `languages.ts`) |
| Images | `src/components/ImageView.tsx`, `src/lib/images.ts` |
| Keys, commands, help, minibuffer | `src/lib/keymap.ts`, `src/lib/key-dispatch.ts`, `src/lib/bracket-repeat.ts`, `src/components/useCommands.ts`, `src/components/HelpBuffer.tsx`, `src/components/Minibuffer.tsx`, `src/state/minibuffer.ts` |
| Windows and buffers | `src/state/windows.ts`, `src/lib/windows.ts`, `src/lib/buffers.ts`, `src/components/Window.tsx`, `src/components/AppShell.tsx`, `src/components/useKeyboardFocus.ts` |
| Pickers and previews | `src/components/NeoPicker.tsx`, `src/lib/picker-preview.ts`, `src-tauri/src/preview.rs` |
| Finding files and text | `src/components/FuzzyFinderHost.tsx`, `src-tauri/src/fuzzy.rs`, `src/lib/grep.ts`, `src-tauri/src/grep.rs` |
| Search | `src/lib/swiper.ts`, `src/editor/swiper.ts`, `src/lib/swiper-list.ts`, `src/state/search.ts` |
| Cross-references & dependency navigation | `src/lib/xref.ts`, `src-tauri/src/xref/` (`java.rs`, `js/`, `rust.rs`, `go.rs`, `python.rs`), `src-tauri/src/deps/` |
| Test ↔ code, jump history, yanking | `src-tauri/src/counterpart.rs`, `src/state/history.ts`, `src/lib/jumps.ts`, `src/lib/clipboard.ts`, `src/editor/yank.ts` |
| Start screen and projects | `src/components/StartupDashboard.tsx`, `src/components/OpenRepoHost.tsx`, `src/components/RecentReposHost.tsx`, `src-tauri/src/project_discovery.rs`, `src-tauri/src/repo_library.rs` |
| Look and window | `src/styles.css`, `src/lib/text-scale.ts`, `src/components/PathLabel.tsx`, `src-tauri/src/window.rs` |
| Tests | `tests/`, `scripts/browser-tests.mjs`, `src-tauri/src/test_support.rs` |
| Build and release | `scripts/version.sh`, `scripts/release.sh`, `.github/workflows/` |

## Architecture

```
 frontend (React 18 · TypeScript strict · Zustand · CodeMirror 6 + vim) ──────────────────────
   AppShell ─► Frame ─► windows (layout tree) ─► each shows one buffer:
     │           diff (DiffBuffer) · log (LogBuffer) · help ─ portals, one instance each
     │           file:<n> (FileView / ImageView, per window) · the project buffer + ProjectTree
     ├─ Minibuffer: echo area, M-x, C-x b, prompts, y/n, Swiper, docked pickers (NeoPicker)
     ├─ keys: lib/keymap.ts ─► lib/key-dispatch.ts ─► each buffer's typed handlers
     └─ src/lib/*.ts actions ─► src/state/* stores
                 │  invoke() through src/lib/tauri.ts
 backend (Rust · libgit2 · tree-sitter · nucleo) ──────────────────────────────────────────────
   commands.rs (thin, stateless: opens the repo per call)
     ├─ repo · branches · commits · diff · revision · tree · fuzzy · grep · preview
     ├─ tags · coverage · whole_commit · review_commit · notes · generated · counterpart
     ├─ xref (java, js, rust, go, python) + deps ─ per-language index & external library navigation
     └─ project_discovery · repo_library · fs_browse · window
                 │
   the reviewed repository (read; .review-me/ written, excluded locally)
   the app data folder (repo-library.json)
```

## Glossary

| Term | Meaning |
| --- | --- |
| **comparison** | what the diff shows: the working tree, a branch pair (`base...target`) or a commit; `DiffSpec` / `Comparison` |
| **review branch** | the app's own notion of a checkout, chosen with `M-x checkout`; nothing is checked out (`reviewBranch`) |
| **base** | what the review branch is compared against: its upstream, else the default branch, until `M-x compare` picks one (`reviewBase`) |
| **scope** | which comparison a mark belongs to: worktree, a branch pair, or a commit by oid (`ReviewScope`) |
| **unit** | what "reviewed" is counted in: a text hunk, or a whole binary file |
| **mark** | a reviewed, flag or ignore tag on a file, hunk or lines |
| **flag** | a mark that says "this needs attention"; it outranks the others in the diff's sections |
| **note** | a flag's text: a fix for later, exported as Markdown |
| **resolved** | a flag moved to the archive once fixed (`resolvedFlags`); it no longer counts |
| **anchor** | where a mark is: file, lines, side, scope, and a hash of the lines it re-finds them by |
| **side** | which side of the diff an anchor reads: `new`, `old`, `file` (a whole file) or `commit` |
| **stale** | an anchor whose lines can no longer be found |
| **revision** | the tree a file is read from: the working tree or a commit (`ProjectSource`) |
| **project buffer** | the file tree plus the viewer; **project mode** is the main window showing it |
| **buffer** | something a window shows: `diff`, `log`, `help`, the project buffer, or an open file |
| **window** | a tile of the frame showing one buffer; **the other window** is where `C-x 4` keys show things |
| **minibuffer** | the frame's last line: the echo area while idle, the prompt or picker while something is read |
| **External / Unresolved** | a symbol provably outside the project, versus one that can't be decided |
| **generated** | a changed file labelled machine-made (lockfiles, `*.min.js`, `linguist-generated`) |

## More

- [README](../README.md): what review-me is, installation, a quick start.
- [CONTRIBUTING.md](../CONTRIBUTING.md): issues and pull requests.
- [`CLAUDE.md`](../CLAUDE.md): the architecture tour and conventions, for contributors and
  coding agents.
