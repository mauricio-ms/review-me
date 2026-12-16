# Cross-references

> `M-.` goes to a definition and `M-?` finds the references, as Emacs's xref does. This
> works in Java, JavaScript and TypeScript (including single-file components and
> stylesheets), Rust, Go and Python, in the revision under review — and `M-.` also steps
> into installed [library/dependency code](dependency-navigation.md). Resolution follows
> types, imports and scopes, so `M-.` usually jumps straight to the answer. When it can't
> decide, it says so instead of guessing.

## What happens

- **`M-.`** (`M-x definition`), or **Ctrl+click** (Cmd+click), on a symbol in the file
  viewer jumps to its declaration. **`C-x 4 .`** opens it in the
  [other window](windows-and-buffers.md) and keeps the file you're reading in view.
  While Ctrl is held, the pointer changes over the code.
- **A picker only when it's undecidable.** If the symbol resolves to one declaration,
  you go there. If several are possible (a `var` receiver, a generic element type, a
  class extending one in a jar), a picker titled "3 candidates for `save`" lists them,
  with [previews](picker-previews.md).
- **External symbols go to libraries, never random repo matches.** `books.add(..)` on a
  `java.util.List`, `import { create } from 'zustand'`, or `serde::Serialize` resolve
  outside the project: `M-.` opens the installed [dependency code](dependency-navigation.md)
  when available locally, and says "no definition for …" otherwise. It never falls back to
  some unrelated same-named symbol in this repository.
- **`M-?`** (`M-x references`) lists every use: "references: save (12)". When some
  can't be proved, the title says "(9 confirmed, 3 unconfirmed)" and the unproven ones
  are listed in a separate **unconfirmed — same name, couldn't be proven** group. Uses
  proved to be a *different* symbol with the same name are left out. Confirmed hits
  come first, then the ones in the same file.
- **[`M-,`](jump-history.md)** goes back, `C-M-,` forward. Picking a candidate records the
  jump, and dismissing the picker records nothing.
- **In the revision under review.** A lookup reads the revision of the file you start
  from, and its results open at that revision. Looking up from a branch review never
  lands in the checkout's version of a file.
- **Occurrences.** Rest the cursor on a symbol and its other occurrences in the file
  light up (see [the file viewer](../2-project/file-viewer.md)). In indexed languages
  this uses the same resolution, so a field and a local of the same name stay apart.
- **Warm-up.** The index is built in the background when a repository opens and on every
  refresh, so the first `M-.` doesn't wait for it.
- Markdown links follow with `M-.` too (see [Markdown](../2-project/markdown.md)).

## How it works

1. **One contract, one resolver per language.** `xref/mod.rs` dispatches by extension
   (`Lang::of`): `.java` to `java.rs`, scripts/components/stylesheets to `js/`
   (see [JavaScript and TypeScript](cross-references-javascript.md)), `.rs` to `rust.rs`,
   `.go` to `go.rs`, and `.py`/`.pyi` to `python.rs`. Every resolver
   answers `resolve(index, file, node)` with one of:
   - `Found(target)`: one declaration, or a local, identified by its byte offset.
   - `Ambiguous(ids)`: several candidates, none provably right. This is what shows a
     picker.
   - `External`: provably outside the project, such as a JDK or jar type, a member of
     one, or a member absent from a fully visible type. There's no fallback, and
     references drop it.
   - `Unresolved`: genuinely undecidable. A name match is still the best guess.
2. **The index stores declarations, never resolved edges.** `java::build_index` parses
   every `.java` file of the revision once, with tree-sitter, into a process-global
   cache keyed by `(root, ProjectSource)`. It keeps each file's `package`, its imports
   (static or not, single or `.*`), and each type's members, supertypes, method arity
   and declared types. Resolution happens per query, so warm-up cost doesn't grow with
   the resolver.
3. **Java resolves in three tiers.** First an in-file **scope walk** for locals,
   parameters and catch or for bindings (`find_local`). Then **type resolution** by
   explicit import, then the same package, then wildcard imports, then a project-wide
   name (`resolve_type`). Then **member resolution**: type the receiver (`expr_type`),
   look the member up on that type, walk `extends` and `implements` (`lookup_member`),
   and split overloads by argument count. Chained calls recurse through a method's
   declared return type, up to `MAX_DEPTH`.
4. **Bare names** (`foo(..)`, a field with no receiver) are looked up in the enclosing
   types, innermost first, then through `import static`: a single import that names
   the member before any `.*`. A name inside an `import` line resolves to the type, or
   the members, it spells.
5. **Definition.** `find_definition` resolves the symbol at the cursor. `Found` gives
   one result, `Ambiguous` all of them, `External` none, and `Unresolved` falls back to
   declarations of the same name and kind (`name_fallback`).
6. **References.** `find_references` uses name equality as a cheap prefilter and
   resolves only the survivors. One that resolves to the target is `confirmed`. One
   proved different (another declaration, or `External`) is dropped. Anything else is
   kept as unconfirmed. `rank` orders them.
7. **The frontend.** `gotoDefinitionAt` asks `symbol_at` then `find_definition` for the
   selected window's file and revision, and drops the reply if the window, file or diff
   changed meanwhile. A single result goes through `navigateTo`, which records the jump.
   Several open `XrefHost`. `findUsages` does the same for references.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The contract and dispatch | [`src-tauri/src/xref/mod.rs:103`](../../src-tauri/src/xref/mod.rs#L103) | `Lang`, `find_definition`, `find_references`, `occurrences`, `rank` |
| Java's index | [`src-tauri/src/xref/java.rs:289`](../../src-tauri/src/xref/java.rs#L289) | `build_index`, `JavaIndex`, `INDEX` |
| Java's resolution | [`src-tauri/src/xref/java.rs:464`](../../src-tauri/src/xref/java.rs#L464) | `Resolution`, `resolve_at`, `resolve_type`, `lookup_member`, `expr_type` |
| Java's queries | [`src-tauri/src/xref/java.rs:1284`](../../src-tauri/src/xref/java.rs#L1284) | `find_definition`, `find_references`, `provably_different` |
| Tree-sitter captures | [`src-tauri/src/queries.rs:4`](../../src-tauri/src/queries.rs#L4) | `java::DEFINITIONS`, `java::REFERENCES` |
| The commands | [`src-tauri/src/commands.rs:470`](../../src-tauri/src/commands.rs#L470) | `build_symbol_index`, `symbol_at`, `find_definition`, `find_references`, `symbol_occurrences` |
| `M-.`, `M-?` | [`src/lib/xref.ts:60`](../../src/lib/xref.ts#L60) | `gotoDefinitionAt`, `gotoDefinition`, `findUsages`, `navigateTo` |
| Ctrl+click | [`src/editor/xref-click.ts:17`](../../src/editor/xref-click.ts#L17) | `xrefClick` |
| The picker | [`src/components/XrefHost.tsx:12`](../../src/components/XrefHost.tsx#L12) | `XrefHost` |
| Warm-up | [`src/lib/open-repo.ts:67`](../../src/lib/open-repo.ts#L67) | `applyComparison` → `buildSymbolIndex` |

## Code

The four answers ([`src-tauri/src/xref/java.rs:464`](../../src-tauri/src/xref/java.rs#L464)):

```rust
enum Resolution {
    Found(Target),
    /// Several candidates, none provably right — this is what surfaces a picker.
    Ambiguous(Vec<DefId>),
    /// Resolved to something *outside* the project: a JDK or jar type, or a member of
    /// one. Nothing declared here can be the answer, so falling back to a name match
    /// would be provably wrong — `books.add(..)` on a `List` must not land on some
    /// unrelated `add` in this repo. Proof of difference, so references drop it.
    External,
    /// Genuinely undecidable: `var`, a generic element type, a member of a type that
    /// extends something we can't see, or an expression form we don't model. A name
    /// match is still the best guess.
    Unresolved,
}
```

References: drop what's proved different, keep the rest
([`src-tauri/src/xref/java.rs:1344`](../../src-tauri/src/xref/java.rs#L1344)):

```rust
// Name equality is the cheap prefilter; only survivors get resolved.
if entry.source[node.byte_range()] != symbol.name {
    continue;
}
let confirmed = match target {
    None => false,
    Some(want) => match resolve(index, fi, node) {
        Resolution::Found(got) if got == want => true,
        // Provably a different symbol that happens to share a name —
        // either another declaration here, or one from a jar.
        Resolution::Found(_) | Resolution::External => continue,
        _ => false,
    },
};
```

## Decisions

- **Declarations, not a compiler.** A full type checker or language server would need
  the project's build, its dependencies and the checked-out revision. A branch under
  review usually has none of those. Declaration-based resolution reads only the
  revision's files and answers most lookups exactly.
- **External is not Unresolved.** Conflating them is what makes navigation lie: a name
  fallback for `list.add(..)` would confidently land on the wrong method. Saying
  nothing is better than a wrong jump.
- **Keep unconfirmed references.** In a review tool, a missed caller is worse than a
  spurious one, so what can't be proved either way is shown, in its own group.
- **Lazy resolution.** Resolving at build time would make warm-up as slow as the whole
  resolver. Per-query resolution costs only what a query touches.
- **Locals aren't indexed.** There are too many, and each is visible in only one method.
  The scope walk finds them on demand.
- **Emacs's keys, not Vim's `gd`.** codemirror-vim's jump list anchors marks in a
  document the viewer replaces on every file open, so it can't follow a jump across
  files. `M-.`, `M-?` and `M-,` are a keymap of their own, with a global history.

## Known limits

- Unsupported type expressions and full generic inference stay uncertain. `M-.` falls
  back to names there, and references keep such uses as unconfirmed.
- Resolution reads the revision's files only. A dependency's source isn't there, so its
  members are `External`.

## Tests

`src-tauri/src/xref/java.rs`: `resolves_locals_and_parameters`,
`local_shadows_field_of_same_name`, `resolves_type_by_import_over_same_named_class`,
`resolves_type_in_same_package_without_import`, `resolves_type_by_wildcard_import`,
`resolves_method_on_typed_receiver_not_the_same_name_elsewhere`,
`walks_the_supertype_chain`, `picks_the_overload_by_argument_count`,
`follows_a_chained_call_through_its_return_type`,
`var_receiver_is_unresolved_and_falls_back_to_name_matching`,
`references_drop_same_named_methods_of_other_classes`,
`unprovable_references_are_kept_as_unconfirmed`,
`member_missing_from_a_fully_known_type_yields_nothing`,
`an_invisible_supertype_keeps_the_name_fallback`, the `import static` tests,
`a_jdk_style_receiver_is_treated_as_external`,
`confirmed_references_rank_above_unconfirmed`, and the `occurrences_*` tests. Every test
that builds or queries the index holds `xref::TEST_LOCK`.

`src-tauri/src/xref_validate.rs` validates the resolver against a generated
multi-package project (opt-in, see [testing](../5-development/testing.md)):

```bash
./scripts/make-java-sample.sh
(cd src-tauri && cargo test --locked --lib xref_validate -- --ignored --nocapture)
```

`tests/previews.tsx` covers the picker's previews and acceptance.

## To change

- **A new language:** a resolver module under `xref/`, its extensions in `Lang::of` and
  `indexed_extensions`, and the same four answers. The capture-name → `SymbolKind` map
  is the contract.
- **Result order:** `rank` in `xref/mod.rs`.

## See also

- [JavaScript and TypeScript](cross-references-javascript.md): imports, aliases,
  components, stylesheets, `M-x xref-audit`.
- [Test and code](test-and-code.md): `C-x 4 t`, by naming convention.
- [Jump history](jump-history.md): `M-,` and `C-M-,`.
