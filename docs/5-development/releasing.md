# Versions and releases

> A version number is never set by hand: it is `package.json`'s major.minor plus the
> number of commits. A release is a tag that `scripts/release.sh` puts on a clean
> `master`. Pushing the tag makes GitHub Actions test, build and sign the Linux packages
> into a draft release that you review and publish.

## What happens

- **The version** is `0.1.<commits>`, for example `0.1.102`. It goes up by itself with
  every commit, and the same code always gets the same number. A build with uncommitted
  changes gets `-dev` (`0.1.102-dev`), so work in progress never passes for the commit
  it started from. To start a new series, change `package.json`'s major or minor.
- **The app shows it:** `M-x version`, the start screen and the help buffer (see
  [appearance and desktop](../4-app/appearance-and-desktop.md)).
- **Cutting a release:**

  ```bash
  ./scripts/release.sh                 # checks for a clean master, tags v<version>
  git push origin master v<version>    # the command it prints
  ```

  The script refuses a dirty tree, a branch other than `master`, and a tag that
  already exists.
- **The tag starts the release workflow.** It re-runs CI, then refuses a tag that doesn't
  match the commit's `scripts/version.sh`, then builds on Ubuntu 22.04 (the glibc
  baseline, so the packages run there and on every newer distribution):
  - `review-me_<version>_amd64.AppImage`, a `.deb` and an `.rpm`;
  - `THIRD-PARTY-NOTICES.txt`, the licenses of every bundled Rust crate and npm package,
    shipped inside each package as well;
  - `SHA256SUMS`;
  - a signed build provenance attestation for every file, which `gh attestation verify`
    and mise check.
- **A draft release** with generated notes holds them. Review it, add anything users
  must know (especially breaking changes) and publish it. A draft is invisible to
  `releases/latest` and to mise until then.
- **CI** (`ci.yml`) runs `npm run build`, `npm run test:frontend` and
  `cargo test --locked` on every push to `master` and every pull request.

## How it works

1. **`scripts/version.sh`** prints `<major>.<minor>.<git rev-list --count HEAD>` and adds
   `-dev` when `git status --porcelain` isn't empty.
2. **`vite.config.ts`** runs it at build time and stamps the result and the build time
   into the bundle (`__APP_VERSION__`, `__APP_BUILT__`), read through `lib/version.ts`. A
   build without `.git`, such as one from a source tarball, passes the version in as
   `REVIEW_ME_VERSION`.
3. **`scripts/release.sh`** checks the tree and the branch and creates the annotated tag
   `v<version>`.
4. **`release.yml`** calls `ci.yml`, checks the tag, collects licenses
   (`scripts/third-party-notices.mjs`), builds with a `--config` that adds the version
   and the notices file to each bundle, writes `SHA256SUMS`, attests every file
   (`actions/attest`) and creates the draft (`gh release create --draft --verify-tag
   --generate-notes`).

## Where it is

| Part | File |
| --- | --- |
| The version | [`scripts/version.sh`](../../scripts/version.sh) |
| Stamping it | [`vite.config.ts`](../../vite.config.ts), [`src/lib/version.ts`](../../src/lib/version.ts) |
| Tagging | [`scripts/release.sh`](../../scripts/release.sh) |
| CI | [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) |
| The release | [`.github/workflows/release.yml`](../../.github/workflows/release.yml) |
| Licenses | [`scripts/third-party-notices.mjs`](../../scripts/third-party-notices.mjs) |
| App identity | [`src-tauri/tauri.conf.json`](../../src-tauri/tauri.conf.json) |

## Code

The whole version scheme ([`scripts/version.sh`](../../scripts/version.sh)):

```sh
base=$(node -p 'require("./package.json").version.split(".").slice(0, 2).join(".")')
count=$(git rev-list --count HEAD)
dirty=$(git status --porcelain)
printf '%s.%s%s\n' "$base" "$count" "${dirty:+-dev}"
```

## Decisions

- **Versions from the history.** Every commit is a different build. Counting commits
  numbers them without anyone remembering to bump anything, and the tag check makes a
  mistagged release impossible.
- **Ubuntu 22.04.** The oldest glibc that's still supported. Building there makes one set
  of packages run on every current distribution.
- **Drafts, published by hand.** Generated notes don't know what users must be told.
- **Attestations.** Anyone, and mise, can check that a file was built by this workflow
  from this tag.
- **Linux only, for now.** The first public releases target any Linux distribution.

## To change

- **A new series:** `package.json`'s `version` major or minor; never the patch.
- **The AppImage's name:** don't. `review-me_<version>_amd64.AppImage` is what the
  README's mise install command matches.
- **The app identifier** (`io.github.mauricio-ms.review-me` in `tauri.conf.json`): never.
  It names the app's data folder, where [the project
  library](../4-app/project-discovery.md) lives.

## See also

- [Testing](testing.md): what CI runs.
- [The README demo](readme-demo.md): re-record it when the UI it shows changes.
