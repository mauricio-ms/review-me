# Cross-references in JavaScript and TypeScript

> `M-.` and `M-?` work in scripts, single-file components (Vue, Svelte, Astro), Angular
> templates and stylesheets. Imports resolve the way the project's own tooling resolves
> them: tsconfig paths, workspace packages, bundler aliases and framework conventions,
> read from the revision under review and never from `node_modules`.

## What happens

- **Files read.** `.ts`, `.tsx`, `.mts`, `.cts`, `.d.ts`, `.js`, `.jsx`, `.mjs`, `.cjs`,
  `.vue`, `.svelte`, `.astro`, Angular's `.html`, and stylesheets (`.css`, `.scss`,
  `.sass`, `.less`, and components' `<style>` blocks). Files over 1 MiB are taken to
  be bundles and are skipped.
- **Imports go where the build sends them.** `import { cart } from "@/stores/cart"`
  opens `src/stores/cart.ts` when the project's tsconfig, Vite config or framework
  says that `@` is `src`. `./x.js` finds `x.ts`. A workspace package's `dist/…` entry
  is read back as its `src/…`.
- **Names and members.** A name resolves through local scopes, the module's top level
  (following imports through re-exports and `export *`), then the project's globals. A
  member (`user.address.city`) follows the declared type of what's left of the dot.
- **Outside the project is External.** A declared dependency (`react`, `vue`), a Node
  builtin, a virtual module (`virtual:`, `$app/`, `astro:`), a browser or runtime global
  and an intrinsic element (`<div>`) all resolve outside the project. `M-.` says so
  instead of jumping to a same-named symbol here.
- **Not mapped is Unresolved, never External.** `@/x` with no alias found falls back to
  name matching, and the reference is kept as unconfirmed.
- **Components.** In a Vue, Svelte or Astro template, `<UserCard>` opens the component,
  `:user="current"` the prop, and `{{ total }}` the script's `total`. `v-for`, slot
  props, `{#each}` and `let:` bind names with the type of what they iterate. Nuxt's
  auto-imported components and composables resolve by their conventions.
- **Angular.** A template's free name is a member of its component. An element opens
  the component whose selector matches it, `[input]` and `(output)` open the member,
  and `| date` opens the pipe. Find-references on a component also finds its selector
  in templates.
- **Stylesheets.** `var(--accent)` lists every declaration of `--accent` (a theme's
  overrides are all its definition). Sass and LESS variables, mixins and functions
  resolve through their blocks and the modules the sheet loads. `styles.cardTitle` in
  a script opens the CSS module's `.card__title` rule. A `@use` path opens its
  stylesheet.
- **References** follow an import that renames the symbol (`{ x as y }`, a default
  import). Find-references on a module lists its imports.
- **JSDoc** types, parameter names and `{@link …}` navigate like code (see
  [JSDoc](../2-project/jsdoc.md)).
- **`M-x xref-audit`** resolves every import, re-export, `require` and `import()` in the
  revision and lists the ones nothing accounts for, grouped by how they start (`@/…`,
  `./…`, a package). The title reads like "imports: 812 in 140 files — 640 in the
  project, 160 external, 12 unresolved (@/… ×9, ~/… ×3)". The audit shows why navigation
  falls back to names in a project whose setup isn't read yet.

## How it works

1. **A lazy index.** `js::build_index` reads every file's text and the project's
   configuration, but parses a file only when a query needs it (a `OnceCell` per file):
   the import chain a definition follows, or the files that find-references' plain-text
   prefilter keeps. A monorepo costs what a query touches. Columns are UTF-16 both ways.
2. **The project's say** (`project.rs`). Relative paths are probed as TypeScript
   probes them: extensions, `index.*`, a folder's `package.json`. The configs that
   include the file are read nearest first: `tsconfig` / `jsconfig` `paths`, `baseUrl`,
   `extends` chains and solution-style roots, as JSONC (`jsonc.rs`). Then
   `package.json` `imports` (`#x`), and workspace packages by `name`, through
   `exports` or their entry fields.
3. **Aliases from config, without running it** (`config.rs`): `alias` objects and arrays
   (Vite, webpack, Rollup, Rspack, Nuxt, Astro, Babel), `alias.set(..)`, Jest's
   `moduleNameMapper`, SvelteKit's `kit.alias`. Only literal paths and the usual
   spellings are evaluated (`path.resolve(__dirname, 'src')`,
   `fileURLToPath(new URL('./src', import.meta.url))`). It also adds the aliases
   frameworks define implicitly: SvelteKit's `$lib`, Nuxt's `~` / `@` / `~~` / `@@`, Vue
   CLI's `@`, Quasar's folders.
4. **Names** (`resolve.rs`, `scope.rs`). TypeScript's type and value spaces are kept
   apart. A module's top level follows the export through re-exports, `export *` and
   CommonJS (`require`, `module.exports`). Then come the project's globals
   (`declare global`, a script's top level, an auto-import's
   `typeof import('x')['y']`), then the runtime's (`builtins.rs`, External).
5. **Members** type their receiver from declarations only: annotations, `new`,
   declared return types, object literals, `this` in a class, constructor parameter
   properties, `this.x =` in plain JS. Then they walk `extends`. A miss on a fully
   visible TypeScript declaration is External, and anything else Unresolved. The few
   inferences it does still start from a declaration: destructuring, array elements
   into `for … of` and `map` / `filter` / `find` callbacks, union variants, a function
   that returns one expression, and some library calls whose shape is the point of them
   (`known_call`: `useState`, `useRef`, Vue's `ref` / `computed` / `defineProps`,
   Svelte's runes; `store_state`: a Zustand hook's selectors).
6. **Single-file components are one program each** (`sfc.rs`). The scripts are copied
   verbatim, and every template expression is copied **in place** as a statement of its
   own (`;expr;`). Everything else is blanked, so every tree position is a file
   position. What the program can't express goes into side tables: the names a template
   binds and where, and the component tags. A file the scanner trips on is left
   unindexed (`catch_unwind`), never fatal.
7. **Conventions** (`templates.rs`, `angular.rs`). A tag resolves through the script,
   then globally registered components, then Nuxt's `components/` names, then the
   framework's own (External). Angular's decorator index maps selectors, pipe names and
   `templateUrl`s to their classes. An inline `template:` is laid out in place as the
   body of an arrow function.
8. **Stylesheets** are tokenized, not parsed (`css.rs`), and resolved to
   `Target::Style` by `styles.rs`.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The index and queries | [`src-tauri/src/xref/js/mod.rs:414`](../../src-tauri/src/xref/js/mod.rs#L414) | `build_index`, `JsIndex`, `find_definition`, `find_references`, `occurrences`, `EXTENSIONS` |
| Import resolution | [`src-tauri/src/xref/js/project.rs:109`](../../src-tauri/src/xref/js/project.rs#L109) | `Project::load` |
| Bundler and framework aliases | [`src-tauri/src/xref/js/config.rs:26`](../../src-tauri/src/xref/js/config.rs#L26) | `apply` |
| Names and members | [`src-tauri/src/xref/js/resolve.rs:121`](../../src-tauri/src/xref/js/resolve.rs#L121) | `JsIndex::resolve`, `resolve_member_of`, `type_of`, `known_call`, `store_state` |
| Scopes | [`src-tauri/src/xref/js/scope.rs`](../../src-tauri/src/xref/js/scope.rs) | `Space`, `NAME_KINDS` |
| Components | [`src-tauri/src/xref/js/sfc.rs:110`](../../src-tauri/src/xref/js/sfc.rs#L110) | `virtual_doc`, `inline_angular`, `Template` |
| Templates and conventions | [`src-tauri/src/xref/js/templates.rs`](../../src-tauri/src/xref/js/templates.rs) | component tags, Nuxt, global components |
| Angular | [`src-tauri/src/xref/js/angular.rs`](../../src-tauri/src/xref/js/angular.rs) | decorator index |
| Stylesheets | [`src-tauri/src/xref/js/css.rs`](../../src-tauri/src/xref/js/css.rs), [`styles.rs`](../../src-tauri/src/xref/js/styles.rs) | `STYLE_EXTENSIONS`, `Target::Style` |
| Globals | [`src-tauri/src/xref/js/builtins.rs`](../../src-tauri/src/xref/js/builtins.rs) | runtime and framework names |
| The audit | [`src-tauri/src/xref/js/mod.rs:866`](../../src-tauri/src/xref/js/mod.rs#L866) | `Audit`, `audit` |
| `M-x xref-audit` | [`src/lib/xref.ts:139`](../../src/lib/xref.ts#L139) | `auditImports` |

## Code

The audit's answer ([`src-tauri/src/xref/js/mod.rs:866`](../../src-tauri/src/xref/js/mod.rs#L866)):

```rust
pub struct Audit {
    pub files: u32,
    pub imports: u32,
    pub resolved: u32,
    pub external: u32,
    /// Every import nothing accounts for, where it's written.
    pub unresolved: Vec<XrefResult>,
    /// The unresolved ones by what they start with (`@/…`, `./…`, a package), most first.
    pub patterns: Vec<(String, u32)>,
}
```

## Decisions

- **Never `node_modules`.** A branch under review usually isn't checked out, so its
  dependencies aren't installed, and an installed tree may not match the revision
  anyway. A declared dependency is External, which is the honest answer.
- **Read config, don't run it.** Running a project's Vite or webpack config would mean
  executing code from the change under review. Literal paths and the usual spellings
  cover almost every real alias. Anything else is skipped, never guessed.
- **Lazy parsing.** Monorepos have thousands of files, and most queries touch a handful.
- **Components as one program, laid out in place.** Copying template expressions to
  their own byte offsets lets one parser and one resolver handle scripts and templates,
  with no position mapping to get wrong.
- **Unmapped is Unresolved.** A missing alias config is our blind spot, not proof that
  the import leads outside the project.

## Tests

`src-tauri/src/xref/js/tests.rs`: `imports_through_aliases_and_barrels`,
`members_follow_declared_types`, `same_named_members_stay_apart`,
`locals_shadow_and_types_live_apart_from_values`, `commonjs_modules`,
`packages_globals_and_the_outside_world`, `references_to_a_module_are_its_imports`,
`audit_sorts_imports_by_where_they_lead`,
`types_flow_through_destructuring_arrays_and_well_known_calls`,
`store_selectors_read_the_store_state`, `vue_components_resolve_their_templates`,
`svelte_and_astro_components`, `nuxt_conventions`, `globally_registered_components`,
`angular_templates_resolve_against_their_components`,
`template_bindings_take_the_type_of_what_they_bind`,
`stylesheets_resolve_variables_modules_and_custom_properties`,
`typescript_constructs_resolve_by_declaration`, and the `jsdoc_*` tests.

`src-tauri/src/xref/js/validate.rs` checks the resolver against pinned real projects
(Vue core, Next commerce, shadcn/ui, SvelteKit realworld, Angular realworld, Nuxt
movies, vitesse, Starlight, Express, Bootstrap): each one's unresolved imports and
undecided names must stay within its measured baseline. It's opt-in and fails when a
sample is missing:

```bash
./scripts/make-frontend-samples.sh
(cd src-tauri && cargo test --locked --lib xref::js::validate::validate -- --ignored --nocapture)
```

Two diagnostic helpers work on any checkout:
`REVIEW_ME_AUDIT=/path/to/repo cargo test audit_from_env -- --ignored --nocapture` (the
audit), and `audit_names_from_env`, which resolves every name too and counts the
undecided ones by syntax.

## To change

- **A framework convention:** `config.rs` for aliases, `templates.rs` for components and
  auto-imports.
- **A modelled library call:** `known_call` in `resolve.rs`.
- **A baseline:** `SAMPLES` in `validate.rs`, only with measured results and an
  explanation of why it moved.

## See also

- [Cross-references](cross-references.md): the shared contract and Java.
- [JSDoc](../2-project/jsdoc.md): documentation types that navigate.
- [Testing](../5-development/testing.md): the large-fixture validations.
