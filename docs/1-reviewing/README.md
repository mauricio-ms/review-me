# Reviewing changes

> review-me turns a git diff into a checklist: every change starts *to review* until you
> mark it reviewed, flag it, or ignore it. Progress is saved per comparison, follows the
> code as it moves, and what needs fixing goes back to the agent as Markdown notes.

## The review loop

```
open a repository ─► dirty? ── yes ─► DIFF BUFFER (working tree vs HEAD)
                        │                │  r f i u, notes are commit-only
                        no               │  C-x v v: commit what was reviewed
                        ▼                ▼
                  COMMITS BUFFER (C-x g) — the commits the branch under review introduced
                    │  RET: one commit ─────────► DIFF BUFFER (commit vs first parent)
                    │  b: the whole range ──────► DIFF BUFFER (base...branch)
                    │  r: whole commits reviewed     │  r f i u · M-x note · x resolve
                    │  x: resolve their flags        │  q: back to the same row
                    ▼                                ▼
                  M-x export ─► .review-me/notes/branches/<branch>.md ─► the agent fixes
                                                                     ─► x resolves
```

1. **Pick what to review.** The [comparison](comparisons.md) is the working tree, a branch
   against its base, or one commit. The [branch under review](branch-under-review.md) is
   chosen once, with `M-x checkout`.
2. **Walk it.** The [diff buffer](diff-buffer.md) groups files, hunks and lines into
   sections; the [commits buffer](commits-buffer.md) lists the branch's commits with their
   progress.
3. **Mark.** [Reviewed, flagged, ignored](marks.md), on files, hunks or lines, or
   [whole commits](whole-commit-review.md) at once. [Generated files](generated-files.md)
   are labelled and can be set aside together.
4. **Leave notes.** A [note](notes.md) on lines, a file or a commit says what to fix; it
   is exported as Markdown with the code it is about.
5. **Close the loop.** [Resolve](resolving-flags.md) flags once the fix is in; for
   uncommitted work, [commit exactly what was reviewed](committing-reviewed-changes.md).

Behind every mark is an [anchor](anchoring.md) that ties it to the code and to its
comparison.

## Where each mark can be made

| Action | Diff buffer | Commits buffer | Project tree | File viewer |
| --- | --- | --- | --- | --- |
| Review | file, hunk, lines, the commit | whole commits | the file | the file |
| Flag | file, hunk, lines | — | the file | lines |
| Ignore | file, hunk, lines | — | the file | — |
| Unmark | file, hunk, lines, the commit's note | — | the file | lines, else the file |
| Note | lines, file, the commit (commit review) | — | the file | lines |
| Resolve | note, file, lines, the commit | commits | — | — |

## The pages of this part

| Page | Feature |
| --- | --- |
| [comparisons.md](comparisons.md) | working tree, branches, commit; read-only history; one loading path |
| [branch-under-review.md](branch-under-review.md) | the app's own "checkout", `M-x checkout`, `M-x compare`, the base |
| [diff-buffer.md](diff-buffer.md) | sections, rows, folds, word diff, opening files |
| [generated-files.md](generated-files.md) | the `generated` label, `M-x ignore-generated` |
| [marks.md](marks.md) | reviewed, flag, ignore, unmark; section precedence; `M-x clear` |
| [anchoring.md](anchoring.md) | anchors, sides, scopes, re-anchoring, `.review-me/` |
| [commits-buffer.md](commits-buffer.md) | the log, its range, row progress, range progress, `M-x show` |
| [whole-commit-review.md](whole-commit-review.md) | `r` on commits, after a `y` / `n` |
| [notes.md](notes.md) | the note editor, the Markdown export, `M-x export` |
| [resolving-flags.md](resolving-flags.md) | `x` in the diff, the log and the project buffer; the resolved archive |
| [committing-reviewed-changes.md](committing-reviewed-changes.md) | `C-x v v`: stage and commit only what was reviewed |

## Tests

The review classification has its own suite, `npm run test:coverage`; the flows are in
`test:review`, `test:log`, `test:whole-commit` and `test:resolve`. The backend's are in
`tags.rs`, `coverage.rs`, `whole_commit.rs`, `notes.rs`, `review_commit.rs` and
`commands_tests.rs`. See [testing](../5-development/testing.md).
