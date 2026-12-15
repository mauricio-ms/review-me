# Test and code

> `C-x 4 t` opens the code a test exercises, or a file's test, beside the one you're
> reading, as projectile's toggle does. The pair is found by naming convention in the
> same revision, so reviewing an agent's change means reading its test and its code
> side by side with one key.

## What happens

- **`C-x 4 t`** (`M-x test-or-code-other-window`) opens the counterpart in the
  [other window](windows-and-buffers.md). From `OrderServiceTest.java` you get
  `OrderService.java` beside it, and `C-x 4 t` from there returns to the test's window.
  **`C-x p t`** (`M-x test-or-code`) opens it in this window.
- **From the diff** it works on the file at the cursor, so a test listed in the change
  opens next to its code without going through the tree first.
- **Conventions:**

  | Test | Code |
  | --- | --- |
  | `FooTest.java`, `FooTests.java`, `FooIT.java`, `FooITCase.java`, `TestFoo.java` | `Foo.java` |
  | `foo.test.ts`, `foo.spec.tsx`, `foo-test.js`, `foo_spec.mjs` | `foo.ts`, `foo.js`: any extension of the same family (TypeScript or JavaScript) |
  | `Foo.spec.ts` | `Foo.vue`, `Foo.svelte`, `Foo.astro` |
  | `foo.cy.ts`, `app.e2e-spec.ts`, `app.e2e.ts` | `foo.ts`, `app.ts` |
  | `test_foo.py` | `foo.py` |
  | `foo_test.go` | `foo.go` |
  | `__tests__/foo.ts` | `foo.ts` outside `__tests__/` |

- **The closest wins.** A candidate in the same place counts most, with role folders
  like `test`, `tests`, `spec` and `main` set aside, so `src/test/java/x` sits where
  `src/main/java/x` does. Then the longest shared tail of folders (the package) counts,
  then the longest shared head (the module).
- **When names can't decide,** for example two `OrderService.java` files in equally close
  modules, the minibuffer asks "Code for OrderServiceTest.java:" and lists them.
- **Nothing found** says so: "No test found for Foo.java", or "No code found for …".
- Names that only look like tests aren't treated as tests: `SPLIT.java` is not the test
  of `SPL.java`.
- The jump is recorded, so [`M-,`](jump-history.md) comes back.

## How it works

1. **The origin.** `visitCounterpart` takes the selected window's file, or the diff
   cursor's path at the comparison's new side.
2. **The revision's files.** `find_counterpart` lists that revision's files
   (`fuzzy::repo_files`) and passes them to `counterpart::rank`, which is pure.
3. **Test or code?** `test_subject` strips a test ending (`TEST_SUFFIXES`), the prefix
   `Test` before a capital, or `test_`. A file under `__tests__/` is a test of its own
   name.
4. **Candidate names.** From a test: the subject with every extension of its family
   (`subject_extensions`, which includes components for a script test). From code:
   every test ending and prefix with every test extension.
5. **Ranking.** `closeness` scores each candidate as (same place, shared tail, shared
   head). The first is `decisive` when it scores strictly higher than the second.
6. **Opening.** A decisive answer opens at once, with `recordJump`. Otherwise a
   `choice` minibuffer asks.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The keys | [`src/lib/counterpart.ts:28`](../../src/lib/counterpart.ts#L28) | `visitCounterpart` |
| Ranking | [`src-tauri/src/counterpart.rs:124`](../../src-tauri/src/counterpart.rs#L124) | `rank`, `closeness`, `test_subject`, `TEST_SUFFIXES`, `ROLE_DIRS` |
| Listing | [`src-tauri/src/counterpart.rs:181`](../../src-tauri/src/counterpart.rs#L181) | `find` |
| The command | [`src-tauri/src/commands.rs:448`](../../src-tauri/src/commands.rs#L448) | `find_counterpart` |

## Code

Closeness, with role folders set aside
([`src-tauri/src/counterpart.rs:109`](../../src-tauri/src/counterpart.rs#L109)):

```rust
fn closeness(origin: &[&str], candidate: &[&str]) -> (bool, usize, usize) {
    let strip = |dirs: &[&str]| -> Vec<String> {
        dirs.iter()
            .filter(|d| !ROLE_DIRS.contains(d))
            .map(|d| d.to_string())
            .collect()
    };
    let (a, b) = (strip(origin), strip(candidate));
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let head = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    (a == b, tail, head)
}
```

## Decisions

- **Naming, not imports.** A test's imports name its helpers and mocks as often as its
  subject. The naming conventions are what every ecosystem already relies on.
- **Ask when it's a tie.** Opening the wrong `OrderService` with confidence is worse than
  one question.
- **Pure ranking.** `rank` takes a list of paths, so every convention is tested without a
  repository.

## Tests

`src-tauri/src/counterpart.rs`: `java_test_finds_the_class_in_the_same_package`,
`java_class_finds_its_tests`, `same_package_in_another_module_loses_to_this_module`,
`equally_close_candidates_are_not_decisive`, `typescript_spec_and_test_files`,
`component_files_pair_with_script_tests`, `cypress_and_end_to_end_suffixes`,
`a_file_under_tests_folder_pairs_with_the_same_name_outside`,
`python_and_go_conventions`, `names_that_only_look_like_tests_are_not`,
`nothing_to_pair_with`.

## To change

- **A new convention:** an ending in `TEST_SUFFIXES` (mind the order: longer endings
  before their suffixes), or extensions in `subject_extensions` / `test_extensions`.
- **A role folder:** `ROLE_DIRS`.

## See also

- [Windows and buffers](windows-and-buffers.md): what "the other window" is.
- [Cross-references](cross-references.md): `C-x 4 .`, the other other-window jump.
