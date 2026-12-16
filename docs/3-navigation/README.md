# Getting around

> The keys are Emacs's and the code is read with Vim. `M-x` runs anything by name,
> windows split to put a test beside its code, and every way of finding something
> (a file, a text, a definition, a test) works in the revision under review and is one
> `M-,` away from where you started.

## The ways to a place

```
           what you know                     key          lands in
   ─────────────────────────────────    ───────────    ─────────────────────────────
   part of a file's name                 C-x C-f        the file           ┐
   some text in it                       C-x p g        the line           │
   a symbol on screen                    M-.  M-?       its definition,    │ all in the
                                                        its uses           │ revision
   the file is a test, or has one        C-x 4 t        the other side     │ under review
   a line of this buffer                 C-s            the line           ┘
   where you were                        M-,  C-M-,     back, forward
   what this window showed               C-x ←  C-x →   the buffer before / after
```

Each of these keys opens in the selected window. `C-x 4 C-f`, `C-x 4 .` and `C-x 4 t`
open in the [other window](windows-and-buffers.md) instead, so what you were reading stays
in view.
Results [preview](picker-previews.md) as you move through them; `RET` goes, `C-g` puts
everything back.

## Common to every page here

- **The revision under review.** The finder, the search, cross-references and test ↔ code
  read the [comparison](../1-reviewing/comparisons.md)'s target revision (the branch tip,
  the commit, or the working tree), never whatever happens to be checked out.
- **The minibuffer.** Every picker reads at the bottom of the frame, under the mode line,
  and pushes the buffers up; nothing covers the code.
- **Recorded jumps.** Every gesture that takes you somewhere else is recorded in the
  [jump history](jump-history.md); small moves aren't.
- **Stale replies are dropped.** Every lookup checks, when its answer arrives, that the
  repository, comparison, window and file are still the ones it was asked for.

## The pages of this part

| Page | Feature |
| --- | --- |
| [keys-and-commands.md](keys-and-commands.md) | `M-x`, the keymap table, `C-h b` / `C-h m` / `C-h k`, the minibuffer, `y` / `n`, every key |
| [windows-and-buffers.md](windows-and-buffers.md) | buffers, splits, the other window, `C-x b`, `C-x ←` / `→`, the diff taking the frame, where the keyboard goes |
| [picker-previews.md](picker-previews.md) | candidates shown in place before `RET` |
| [fuzzy-finder.md](fuzzy-finder.md) | `C-x C-f`: changed files first |
| [repository-search.md](repository-search.md) | `C-x p g`: literal text across the revision |
| [search.md](search.md) | `C-s` Swiper, `n` / `N`, Vim's `/`, `:noh`, the log's commit search |
| [cross-references.md](cross-references.md) | `M-.`, `M-?`, the four answers, Java, Rust, Go, Python |
| [cross-references-javascript.md](cross-references-javascript.md) | imports, aliases, components, Angular, stylesheets, `M-x xref-audit` |
| [dependency-navigation.md](dependency-navigation.md) | `M-.` into installed libraries (`node_modules`, jars/`javap`, Cargo, Go, Python) |
| [test-and-code.md](test-and-code.md) | `C-x 4 t`: test ↔ code by naming convention |
| [jump-history.md](jump-history.md) | `M-,` / `C-M-,` |
| [yanking.md](yanking.md) | `y` to the system clipboard in the diff and the viewer |

## Tests

`test:keyboard` (dispatch, sequences, Vim coexistence), `test:focus` (where the keyboard
goes), `test:navigation` (windows, buffers, jump history), `test:search`, `test:grep`, `test:previews`, `test:dependencies` and `test:yank` in the
frontend; `fuzzy.rs`, `grep/tests.rs`, `preview.rs`, `counterpart.rs`, `deps/`, `xref/java.rs`, `xref/js/tests.rs`, `xref/rust.rs`, `xref/go.rs` and
`xref/python.rs` in the backend. See [testing](../5-development/testing.md).

## See also

- [The project buffer](../2-project/README.md): where most of these land.
- [The diff buffer](../1-reviewing/diff-buffer.md): its own keys.
