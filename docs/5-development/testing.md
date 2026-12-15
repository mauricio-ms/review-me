# Testing

> Two suites guard every change. The frontend runs real components and stores in headless
> Chromium, with only the Tauri boundary mocked. The backend runs the real Rust modules
> against temporary git repositories. Resolver changes also go through opt-in
> validations against large real projects.

## What you do

```bash
npm run build                        # strict application TypeScript + the bundle
npm run test:frontend                # type-checks the tests, then every browser suite
(cd src-tauri && cargo test --locked)          # every backend test
npm run test:navigation              # one frontend suite
(cd src-tauri && cargo test diff::tests::marks_staged_files)   # one backend test
```

Run targeted tests while you work, then both full suites (and `npm run build` for a
frontend change) before calling a behaviour change done or committing it. CI runs the
same three on every push to `master` and every pull request.

### The frontend suites

| Script | File | Covers |
| --- | --- | --- |
| `test:typecheck` | `tsconfig.tests.json` | application and test TypeScript |
| `test:coverage` | `tests/coverage.ts` | review classification and progress (not code coverage) |
| `test:algorithms` | `tests/algorithms.ts` | word diffs, change blocks, changed-file trees |
| `test:navigation` | `tests/navigation.ts` | windows, buffers, jump history |
| `test:loading` | `tests/loading.ts` | comparison and file loading, async races |
| `test:keyboard` | `tests/keyboard.ts` | dispatch, sequences, repeat keys, Vim coexistence |
| `test:focus` | `tests/focus.tsx` | where the keyboard goes when the minibuffer closes or windows change |
| `test:search` | `tests/search.tsx` | Swiper, `n` / `N`, `:noh`, Vim search |
| `test:yank` | `tests/yank.tsx` | clipboard yanks, motions, counts, failures |
| `test:review` | `tests/review.tsx` | review actions, prompts, notes, focus |
| `test:log` | `tests/log.tsx` | full-range progress, paging, refresh, stale replies |
| `test:whole-commit` | `tests/whole-commit.tsx` | whole-commit review: confirmation, batches, failures |
| `test:grep` | `tests/grep.tsx` | repository search: picker, scopes, cancellation |
| `test:previews` | `tests/previews.tsx` | picker previews, adoption, restoration, stale reads |
| `test:projects` | `tests/projects.tsx` | project switcher, search folders, folder browser |
| `test:images` | `tests/images.tsx` | pictures, before and after, SVG toggle |
| `test:jsdoc` | `tests/jsdoc.ts`, `tests/jsdoc-navigation.ts` | JSDoc highlighting and navigation |
| `test:markdown` | `tests/markdown-view.ts` | rendered Markdown layout and navigation |
| `test:resolve` | `tests/resolve-flags.tsx` | flag selection, confirmation, resolution |

### The backend tests

Every logic module has unit tests beside it, plus three integration files:
`commands_tests.rs` (command composition, note exports), `tags_persistence_tests.rs`
(tag files and failed saves) and `review_commit_regression_tests.rs` (commit preparation
and recovery).

### Large-fixture validation

Resolver, import-configuration and indexed-revision changes also need these. The
fixtures live in `$REVIEW_ME_SAMPLES` when it is set (absolute, or relative to the
project root), else in the project root, where they are gitignored. The generators
write to the same place.

```bash
./scripts/make-java-sample.sh
(cd src-tauri && cargo test --locked --lib xref_validate -- --ignored --nocapture)
./scripts/make-frontend-samples.sh
(cd src-tauri && cargo test --locked --lib xref::js::validate::validate -- --ignored --nocapture)
```

A requested validation fails when its fixture is missing or empty: it never passes
without exercising the resolver. Don't loosen a baseline to make a run pass; a change
to one needs measured results and an explanation. Two more generators make repositories
to open in the app: `./scripts/make-jsdoc-sample.sh` and `./scripts/make-image-sample.sh`.
Each has a README listing what to try.

## How it works

1. **The runner.** `scripts/browser-tests.mjs` bundles a suite with Vite, serves it on an
   ephemeral loopback port and opens it in headless Chromium with an isolated profile
   and real browser time, so layout, focus and timers behave as in the app.
   `CHROME_BIN` names the browser (default `chromium`), and
   `REVIEW_ME_BROWSER_TIMEOUT_MS` the deadline (120 s by default, for a cold CI start).
   A suite with no tests, an uncaught browser error or a missed deadline fails.
2. **Support.** `tests/support.ts` gives `test`, `beforeEach` / `afterEach`, `assert`,
   `equal`, `rejects`, `waitFor` (a condition, never a fixed delay), `deferred` (a promise
   you settle, to finish replies out of order) and the strict IPC mock: every expected
   command is configured with `mock(...)`, calls are recorded in `calls`, and an
   unexpected command fails the test. `tests/fixtures.ts` builds domain objects (specs,
   comparisons, files, hunks, tags, buffers) and `resetState` resets every store.
3. **Backend fixtures.** `src-tauri/src/test_support.rs` makes isolated git
   repositories in temporary folders with local configuration (`write`, `commit`,
   `head`, `staged`), and finds the samples (`samples_dir`, `required_sample`). Tests
   never touch your repositories, your review state, or the process-wide git or `HOME`
   settings.
4. **The xref lock.** The cross-reference indexes are process-global, so every test that
   builds or queries one holds `xref::TEST_LOCK` for its whole body. A test that passes
   alone isn't enough: the full suite must pass with normal parallelism.

## What a change must cover

- **Behaviour changes come with tests in the layer they touch.** A new feature tests its
  observable behaviour. A bug fix adds a regression that fails without the fix. A change
  across IPC, shared payloads, review scopes or revision selection is tested on both
  sides: frontend mocks don't replace backend tests, and Rust tests don't replace
  browser tests of interaction, rendering or focus.
- **Test outcomes, not implementation.** Use explicit expected results. Don't mirror the
  algorithm in a mock or snapshot large DOM trees. Cover failure paths and boundaries.
- **Frontend:** pure functions and stores directly; real React and CodeMirror
  components for workflows (keys, clicks, selection, rendering, actual focus). Use
  controlled promises to show that late successes and failures can't overwrite a newer
  repository, comparison, revision, preview or edit. Include cancellation and write
  failures where relevant. For keyboard changes, cover prefix cancellation, scope
  ownership, Vim insert mode and focus. Unmount components and destroy editor views
  between tests.
- **Backend:** real modules and temporary repositories. For git writes, assert the
  committed tree, HEAD and branch, the index, the worktree bytes and the surviving
  marks. For persistence, cover malformed and truncated JSON and failed saves that keep
  the previous data (`prepare_with` injects storage failures). For file access, cover
  invalid and missing paths, repository boundaries, symlinks and invalid encodings. For
  scopes, show that one comparison's operations never touch another's marks, even with
  overlapping paths and ranges.
- **New suites** use `tests/support.ts` and `tests/fixtures.ts`, are registered in
  `test:frontend`, and are included in `tsconfig.tests.json`.
- **Documentation-only changes** need a check of the documents and the diff, not new
  tests.

## Where it is

| Part | File |
| --- | --- |
| The browser runner | [`scripts/browser-tests.mjs`](../../scripts/browser-tests.mjs) |
| Frontend helpers | [`tests/support.ts`](../../tests/support.ts), [`tests/fixtures.ts`](../../tests/fixtures.ts) |
| Suite list | [`package.json`](../../package.json) (`test:*`) |
| Backend fixtures | [`src-tauri/src/test_support.rs`](../../src-tauri/src/test_support.rs) |
| Java validation | [`src-tauri/src/xref_validate.rs`](../../src-tauri/src/xref_validate.rs) |
| JavaScript validation | [`src-tauri/src/xref/js/validate.rs`](../../src-tauri/src/xref/js/validate.rs) |
| Sample generators | [`scripts/`](../../scripts/) `make-*-sample*.sh` |
| CI | [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) |

## Decisions

- **A real browser, no test framework.** The app's runtime is WebKitGTK; Chromium is the
  closest headless stand-in, and a small runner needs no extra dependencies.
- **Mock only the boundary.** Everything above `invoke` is the code that ships.
- **Strict mocks.** An unexpected command is a bug the test should find, not a silent
  `undefined`.
- **Real git, temporary folders.** Anchoring, staging and recovery are only as right as
  their behaviour against a real repository.

## See also

- [Development](development.md): building and the architecture.
- [Releasing](releasing.md): CI as the release gate.
