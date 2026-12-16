# Dependency navigation

> `M-.`, `C-x 4 .` and Ctrl+click follow imports and external symbols into installed
> library code — JavaScript/TypeScript `node_modules` and `@types`, Java `-sources.jar` /
> JDK `src.zip` (with `javap -p` signature stubs when only bytecode is cached), Rust Cargo
> crates and stdlib, Go modules and stdlib, and Python virtual environments and stdlib.
> Dependency buffers open read-only with a package badge, leave the project tree untouched,
> and let you keep stepping deeper or jump back with `M-,`.

## What happens

- **Same keys, straight into libraries.** Press `M-.`, `C-x 4 .` or Ctrl+click on an
  imported symbol, module specifier, or member on a typed library value. When the target
  resolves outside the repository and exists in a local dependency cache or install tree,
  it opens at the declaration line in a read-only buffer.
- **Keep navigating inside dependencies.** Pressing `M-.` or Ctrl+click inside an opened
  dependency buffer follows relative imports, sibling files, re-exports, and transitive
  dependencies. `M-,` and `C-M-,` move back and forward across project and dependency
  buffers alike.
- **Clear header badge and version labels.** The viewer header shows the package and
  version instead of a commit `@` label (for example `dep: zustand@5.0.0`, `jdk: java.base`,
  `stdlib: std`, or `javap: spring-core@6.1.0 (signatures)`).
- **Exact version first, labeled fallback in branch and commit reviews.** When reviewing a
  committed revision, manifests and lockfiles are read from that commit's Git tree:
  - Versioned global caches (Maven `~/.m2`, Gradle caches, Cargo `$CARGO_HOME/registry/src`,
    Go `GOMODCACHE`) open the exact version the commit declares when cached locally. If only
    another version is cached, review-me falls back to it and labels the mismatch, e.g.
    `dep: serde@1.0.204 (local; commit wants 1.0.210)`.
  - Repo-local install trees (`node_modules`, `.venv`) resolve against the checkout on disk
    and compare the installed version against the reviewed commit's lockfile/manifest,
    labeling mismatches or unpinned `(local)` reads.
- **Read-only reference buffers.** External buffers show no diff marks or flags, do not
  switch the project tree's revision or cursor, and refuse review actions (`r`, `!`, `u`,
  `x`, `M-x note`, `M-x note-file`), `C-x C-j` reveal, `M-?` references, and `C-x 4 t`
  counterpart lookups with an echo message.

## How it works

1. **External source and security boundary.** `ProjectSource::External { root, origin }` in
   `revision.rs` pairs an `ExternalRoot` (`Dir`, `Archive`, or `Javap`) with the
   `RepoRevision` (`Worktree` or `Commit`) that opened it. `deps/mod.rs` discovers allowed
   library roots (`DepEnv`) and validates every read: `Worktree` and `Commit` reads keep
   their strict repository boundary untouched, while `External` reads are restricted to
   verified dependency caches, `node_modules`, `.venv`, stdlib roots, and repo-local jars,
   blocking path traversal and escaping symlinks.
2. **Archive and `javap` reading.** Java `*-sources.jar` and JDK `src.zip` entries are read
   directly in memory with the `zip` crate without extracting. When only a bytecode `.jar`
   or `.jmod` exists locally, `ExternalRoot::Javap` invokes `javap -p` directly (no shell,
   strict Java identifier validation, cached in memory) and lands on the matching class,
   method, or field signature line.
3. **Lazy per-ecosystem resolution on `External`.** Project-internal `xref` indexing never
   scans `node_modules` or global caches upfront, and `find_references` continues to drop
   `External` occurrences. Only `find_definition` dispatches to the ecosystem resolver when
   an occurrence resolves to `External` (or starts inside an `External` buffer):
   - **JS/TS (`deps/js.rs`):** walks up `node_modules`, follows pnpm/yarn symlinks, reads
     `package.json` `exports` (`types`/`source`/`import`/`default` conditions) and
     `@types/<pkg>` fallbacks, and lazily parses target files to trace `export` /
     `export *` chains and member declarations.
   - **Java (`deps/java.rs`):** parses `pom.xml`, `build.gradle(.kts)` and `gradle.lockfile`
     from `origin`, and detects the project's Java version (`mise.toml`, `.tool-versions`,
     `.java-version`, `pom.xml`, `build.gradle`). Discovers JDKs across `$JAVA_HOME`,
     `mise`, `sdkman`, `~/.jdks`, `asdf`, `jenv` and `/usr/lib/jvm`, preferring a matching
     JDK with `lib/src.zip` before falling back to Maven/Gradle `-sources.jar`, `javap -p`,
     cached fallback versions, and repo `libs/*.jar`.
   - **Rust (`deps/rust.rs`, `xref/rust.rs`):** parses `Cargo.lock` and `Cargo.toml` from
     `origin`; resolves crates in `$CARGO_HOME/registry/src` and `$CARGO_HOME/git/checkouts`
     and `std`/`core`/`alloc` in the Rust sysroot, following `mod` trees and `pub use`
     re-exports.
   - **Go (`deps/go.rs`, `xref/go.rs`):** parses `go.mod` (`require` and `replace`) from
     `origin`; resolves `!`-escaped modules in `GOMODCACHE` and stdlib packages in
     `GOROOT/src`.
   - **Python (`deps/python.rs`, `xref/python.rs`):** reads `uv.lock`, `poetry.lock`,
     `requirements.txt` and `pyproject.toml` from `origin`; resolves packages across
     `.venv`/site-packages and Python stdlib (preferring `.py` over `.pyi`), following
     `__init__.py` re-exports and inspecting `.dist-info` versions.
4. **Frontend buffers and previews.** `XrefResult` carries optional `source` and
   `sourceLabel`. `navigateTo` and `XrefHost`'s picker preview open each candidate from its
   own source when set. `AppShell`'s `Frame` and tree follow-mode ignore external buffers;
   `reconcileFileBuffers` retains external buffers while their `origin` survives a refresh
   and closes them when switching comparisons; `bufferNames` disambiguates colliding
   filenames by `sourceLabel`.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| External source types | [`src-tauri/src/revision.rs:11`](../../src-tauri/src/revision.rs#L11) | `RepoRevision`, `ExternalRoot`, `ProjectSource::External` |
| Root validation, zip & `javap` | [`src-tauri/src/deps/mod.rs:24`](../../src-tauri/src/deps/mod.rs#L24) | `DepEnv`, `read_external_text`, `read_external_bytes`, `format_dep_label` |
| JS/TS dependency resolver | [`src-tauri/src/deps/js.rs:45`](../../src-tauri/src/deps/js.rs#L45) | `resolve_project_external`, `find_definition_in_external`, `external_query_at_node` |
| Java dependency resolver | [`src-tauri/src/deps/java.rs:14`](../../src-tauri/src/deps/java.rs#L14) | `resolve_project_external`, `find_definition_in_external`, `find_position_in_javap` |
| Rust xref & Cargo deps | [`src-tauri/src/xref/rust.rs:21`](../../src-tauri/src/xref/rust.rs#L21), [`src-tauri/src/deps/rust.rs:20`](../../src-tauri/src/deps/rust.rs#L20) | `RustIndex`, `resolve_project_external`, `find_definition_in_external` |
| Go xref & module deps | [`src-tauri/src/xref/go.rs:21`](../../src-tauri/src/xref/go.rs#L21), [`src-tauri/src/deps/go.rs:14`](../../src-tauri/src/deps/go.rs#L14) | `GoIndex`, `resolve_project_external`, `find_definition_in_external` |
| Python xref & package deps | [`src-tauri/src/xref/python.rs:21`](../../src-tauri/src/xref/python.rs#L21), [`src-tauri/src/deps/python.rs:17`](../../src-tauri/src/deps/python.rs#L17) | `PyIndex`, `resolve_project_external`, `find_definition_in_external` |
| Frontend source & guards | [`src/types/repo.ts:96`](../../src/types/repo.ts#L96), [`src/lib/project-review.ts:190`](../../src/lib/project-review.ts#L190) | `isExternalSource`, `sameSource`, `EXTERNAL_READ_ONLY` |
| Viewer badge & picker | [`src/components/FileView.tsx:314`](../../src/components/FileView.tsx#L314), [`src/components/XrefHost.tsx:25`](../../src/components/XrefHost.tsx#L25) | `.project-viewer-dep`, `resultChoice` |

## Decisions

- **Built-in lazy resolvers instead of LSP daemons:** keeps review-me zero-config, fast to
  open, offline, and compatible with reviewing non-checked-out Git commits.
- **Keep `find_references` strictly project-scoped:** searching external libraries for
  references would be slow and noisy; `External` still proves difference in `M-?`.
- **`javap -p` stubs first for bytecode-only jars:** uses the JDK already on disk without
  bundling or running a full decompiler; full decompilation can plug into `ExternalRoot`
  later if needed.

## Tests

- Backend: `deps::tests::*`, `deps::js::tests::*`, `deps::java::tests::*`,
  `deps::rust::tests::*`, `deps::go::tests::*`, `deps::python::tests::*`,
  `xref::rust::tests::*`, `xref::go::tests::*`, `xref::python::tests::*`, and
  `preview::tests::external_dependency_reads_through_commands_enforce_allowed_roots`.
- Frontend: `npm run test:dependencies` (`tests/dependencies.tsx`).

## See also

- [Cross-references](cross-references.md): `M-.`, `M-?`, and the four resolution answers.
- [Cross-references in JavaScript and TypeScript](cross-references-javascript.md): project
  import and alias resolution.
- [Jump history](jump-history.md): `M-,` / `C-M-,` back and forward.
