# Developing review-me

> review-me is a Tauri v2 app: a React and TypeScript frontend and a Rust backend that
> talk only over Tauri IPC. This page covers running it from source, building it,
> installing a local build, and how the code is laid out, so you know where a change
> goes.

## What you do

- **Prerequisites:** Node.js 18+ and npm; Rust 1.78+ and Cargo; the Tauri system
  libraries for your distribution (WebKitGTK 4.1, GTK 3 and their development headers),
  listed in the [Tauri prerequisites guide](https://tauri.app/start/prerequisites/#linux).
  CI installs `libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev libsoup-3.0-dev
  libgtk-3-dev librsvg2-dev libssl-dev` on Ubuntu 22.04.
- **Run from source:**

  ```bash
  npm ci                 # first time only
  npm run tauri dev      # Vite on :1420 plus the desktop window (needs a display)
  ```

- **Build:**

  ```bash
  npm run build                            # frontend gate: tsc (strict), then vite build
  npm run tauri build -- --bundles deb     # a package in src-tauri/target/release/bundle/
  cd src-tauri && cargo check              # fast backend typecheck
  ```

- **Install a local build.** `./install.sh` builds the release binary into `bin/`,
  installs the icon set into the hicolor theme and writes an XDG `.desktop` entry, so a
  build of your checkout shows up in your application launcher without packaging it.
  `./install.sh --restart` also (re)starts the running app. The release build is slow;
  re-run it only when the binary should change.
- **Before committing:** `npm run build`, `npm run test:frontend` and
  `(cd src-tauri && cargo test --locked)`; see [testing](testing.md).
- There is no separate linter or formatter. TypeScript runs in strict mode with
  `noUnusedLocals` and `noUnusedParameters`, so dead code fails the build.

## How it works

1. **Every feature takes the same path:**

   ```
   React component → src/lib/*.ts action → invoke() wrapper in src/lib/tauri.ts
      → #[tauri::command] in src-tauri/src/commands.rs (thin) → feature module (logic)
   ```

2. **The backend is small feature modules.** `commands.rs` only wraps them, and
   `lib.rs` lists the modules and the `invoke_handler!`. Each command is **stateless**:
   it receives `repo` (the root path), opens the repository fresh (`repo::open`, cheap
   with libgit2) and returns. Slow work (searches, scans, images, coverage) runs on
   Tauri's blocking worker pool. The exceptions are the cross-reference indexes, cached
   per language in a global `Mutex`, and the search cancellation registry.
3. **The frontend is Emacs's model.** A frame holds windows, and each shows a buffer
   ([windows and buffers](../3-navigation/windows-and-buffers.md)). State is Zustand
   stores in `src/state/`. One command registry (`components/useCommands.ts`) feeds
   `M-x`, and one keymap table (`lib/keymap.ts`) drives every key, `M-x`'s key column and
   the help buffer ([keys and commands](../3-navigation/keys-and-commands.md)). The diff
   buffer is a custom list; only the file viewer is CodeMirror.
4. **The wire format.** Rust structs are `#[serde(rename_all = "camelCase")]`, and
   `AppError` serializes to a string. `Option::None` arrives as `null`, so TypeScript
   types use `| null`, not `?`.
5. **Two naming rules hold everywhere:** refs are canonical (`refs/heads/x`,
   `refs/remotes/origin/x`) and commit oids are full 40-character ids
   ([comparisons](../1-reviewing/comparisons.md)).
6. **Anything that reads repository content** takes a `ProjectSource` (a project read)
   or a `ReviewScope` (a tag read), never the working tree by assumption.

## Where it is

| Part | Where |
| --- | --- |
| Backend modules and their commands | [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs), [`src-tauri/src/commands.rs`](../../src-tauri/src/commands.rs) |
| The IPC wrappers | [`src/lib/tauri.ts`](../../src/lib/tauri.ts) |
| Wire types | [`src/types/`](../../src/types/) |
| Stores | [`src/state/`](../../src/state/) |
| Commands and keys | [`src/components/useCommands.ts`](../../src/components/useCommands.ts), [`src/lib/keymap.ts`](../../src/lib/keymap.ts) |
| The frame | [`src/components/AppShell.tsx`](../../src/components/AppShell.tsx) |
| Styles and tokens | [`src/styles.css`](../../src/styles.css) |
| Version stamping | [`vite.config.ts`](../../vite.config.ts), [`scripts/version.sh`](../../scripts/version.sh) |
| Local install | [`install.sh`](../../install.sh) |
| The architecture tour for contributors and agents | [`CLAUDE.md`](../../CLAUDE.md) |

The [docs index](../README.md) maps every feature to the files that implement it.

## Code

A command is a thin wrapper over its module
([`src-tauri/src/commands.rs:448`](../../src-tauri/src/commands.rs#L448)):

```rust
/// The code a test exercises, or a file's tests, among `source`'s files (`C-x 4 t`).
#[tauri::command]
pub fn find_counterpart(
    repo: String,
    source: ProjectSource,
    path: String,
) -> AppResult<Counterpart> {
    let repository = repo::open(&PathBuf::from(repo))?;
    counterpart::find(&repository, &source, &path)
}
```

## Decisions

- **Stateless commands.** Opening a repository with libgit2 costs little, and never
  caching it means a command can never answer for a repository or revision that has
  changed underneath it.
- **Thin commands, logic in modules.** Modules can be unit tested against temporary
  repositories without Tauri.
- **One table for keys.** Dispatch, `M-x` and help can't drift apart when they read the
  same table.
- **No formatter.** Matching video-studio, the sibling app whose stack this one
  mirrors; strict TypeScript is the gate.

## To change

- **A new backend command:** logic in a feature module, a thin `#[tauri::command]` in
  `commands.rs`, its name in `lib.rs`'s `invoke_handler!`, an `invoke<T>` wrapper in
  `src/lib/tauri.ts`, and a TypeScript type mirroring the Rust struct. Test both sides
  when it crosses IPC.
- **A new command:** an entry in `useCommands.ts` with an `M-x` name. Give it a key in
  `keymap.ts` only if it's used often, in Emacs conventions; rare or destructive ones
  stay `M-x` only.
- **A new comparison mode:** see [comparisons](../1-reviewing/comparisons.md).
- **A new cross-reference language:** see [cross-references](../3-navigation/cross-references.md).
- **A user-visible change:** update the feature's page here in the same commit, and the
  README when it changes what the tool is or how to start.

## See also

- [Testing](testing.md): the suites and what a change must cover.
- [Releasing](releasing.md): versions, tags and packages.
- [Data and files](data-and-files.md): what the app writes.
