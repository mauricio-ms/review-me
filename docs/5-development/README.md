# Development

> How review-me is built, tested and released, and what it writes to disk. Read
> [`CLAUDE.md`](../../CLAUDE.md) too before a non-trivial change: it is the detailed
> architecture tour and the conventions the code relies on, written for contributors and
> coding agents alike.

## From a change to a release

```
edit ─► npm run tauri dev            (Vite :1420 + the window)
  │
  ├─► targeted tests ─► npm run build
  │                     npm run test:frontend
  │                     (cd src-tauri && cargo test --locked)
  │                     + resolver validations, when xref changes
  ├─► the feature's page in docs/, in the same commit
  ▼
commit on master ─► CI (ci.yml)
  │
  ▼
./scripts/release.sh ─► tag v<version> ─► git push origin master v<version>
                                            │
                                            ▼
                               release.yml: CI again, tag check, AppImage/.deb/.rpm,
                               notices, SHA256SUMS, attestations ─► draft release
                                                                    (publish by hand)
```

## The pages of this part

| Page | Feature |
| --- | --- |
| [development.md](development.md) | prerequisites, run, build, `install.sh`, the architecture, recipes |
| [testing.md](testing.md) | the suites, the runner, fixtures, what a change must cover, large-fixture validation |
| [releasing.md](releasing.md) | version numbers, tags, the release workflow, CI |
| [readme-demo.md](readme-demo.md) | recording the README's animation |
| [data-and-files.md](data-and-files.md) | `.review-me/`, the local exclusion, `repo-library.json`, atomic writes |

## Keeping the docs current

The docs describe features, and each feature page points at the code that implements
it. A change to something a page describes (a key, a behaviour, a file, a test) updates
that page in the same commit. Symbols are the stable reference: line numbers in links are
a snapshot, so fix one when you notice it has drifted.

## See also

- [The docs index](../README.md): every feature, and where it lives.
- [CONTRIBUTING.md](../../CONTRIBUTING.md): issues and pull requests.
