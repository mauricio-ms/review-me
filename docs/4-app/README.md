# The app

> What surrounds a review: the start screen and the ways to open a repository, the
> projects review-me remembers and discovers, and how the app looks and fits the
> desktop.

## From launch to a review

```
launch ─► START SCREEN ── 1…9 / RET ───────────────┐
            │  /  ─► C-x p p (recent + discovered) ─┤
            │  M-x open ─► folder browser ──────────┤
            ▼                                       ▼
      nothing opened yet:                    openRepoByPath
      M-x project-paths ─► search folders      │ remember it (repo-library.json)
                           scanned for git     │ fresh windows, files, history
                                               │ working-tree comparison
                                               ▼
                               dirty? ─ yes ─► DIFF BUFFER
                                 │
                                 no ─────────► COMMITS BUFFER
```

`C-x p k` closes the repository and goes back to the start screen; `C-x p p` switches to
another from anywhere.

## The pages of this part

| Page | Feature |
| --- | --- |
| [start-screen.md](start-screen.md) | recent repositories, `M-x open`, hidden folders, where opening lands |
| [project-discovery.md](project-discovery.md) | `C-x p p`, `M-x project-paths`, discovery, cleanup, `repo-library.json` |
| [appearance-and-desktop.md](appearance-and-desktop.md) | text scale, type and colour tokens, paths, the mode line, title bar, `M-x version`, the icon |

## Known limitations

These are the review's limits as a whole; each page that a limit touches says more.

- **Read-only.** The project viewer is a viewer, not an editor: this is a review tool.
- **No fetch.** Branch comparison never fetches, so remote-tracking branches are only as
  fresh as your last `git fetch`. Comparison is always merge-base (`base...target`); there
  is no two-dot mode ([comparisons](../1-reviewing/comparisons.md)).
- **Merges against their first parent.** A merge commit's diff shows what the other side
  brought in as the merge's own work; there is no combined diff.
- **Commit reviews follow the oid.** Marks and notes on a commit are keyed to its full
  oid, so rebasing or amending it leaves the review on the old oid
  ([anchoring](../1-reviewing/anchoring.md)).
- **Declaration-based cross-references.** No compiler or language server: unsupported
  type expressions and full generic inference stay uncertain, and references keep what
  can't be proved as unconfirmed ([cross-references](../3-navigation/cross-references.md)).
- **Linux only.** Releases are built for Linux (AppImage, `.deb`, `.rpm`).

## Tests

`test:projects` in the frontend; `project_discovery.rs`, `repo_library.rs`,
`fs_browse.rs` and `window.rs` in the backend. See
[testing](../5-development/testing.md).

## See also

- [Reviewing changes](../1-reviewing/README.md): what happens after opening.
- [Data and files](../5-development/data-and-files.md): what review-me writes, and where.
