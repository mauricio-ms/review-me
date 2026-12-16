# Keys and commands

> The keys are Emacs's, with Vim inside the file viewer. `M-x` runs any command by name in
> a minibuffer at the bottom of the window; the commands you reach for often also have a
> key. One table holds every binding, and it drives the keys, the key column in `M-x`
> and the help buffer, so the three can never disagree.

## What happens

- **`M-x`** reads a command name: type to narrow (an exact name or alias first, then
  names starting with it, aliases, names containing it, descriptions containing it),
  `↑`/`↓` or `C-n`/`C-p` to move, `TAB` completes, `RET` runs. Each candidate shows its
  key, when it has one, and a command that doesn't apply here says why. Once the
  minibuffer closes, the keyboard is back where it was, even when the command had nothing
  to do (`Nowhere further back`); see [windows and buffers](windows-and-buffers.md).
- **`C-g`** cancels anything: a half-typed key (`C-x-` shows in the echo area while you
  type it), the minibuffer, a picker, a selection. A sequence that goes nowhere echoes
  `C-x z is undefined`.
- **`C-h b`** opens the help buffer: every key and command, generated from the keymap,
  searchable with `C-s`. **`C-h m`** shows just the current buffer's keys. **`C-h k`**
  then a key says what it runs, without running it.
- **The minibuffer** is the frame's last line, under the mode line. While idle it is the
  echo area; while something is read it grows upward: a command, a buffer, a line of
  text, a `y` / `n` question, a [Swiper](search.md) search. Pickers (files, branches,
  commits, projects, references) dock there too and push the buffers up.
- **`y` / `n` questions**, Emacs's `y-or-n-p`, are asked before anything that deletes
  work: `u` on a note, resolving flags, reviewing whole commits. `y` answers yes;
  `n`, `C-g` and `ESC` answer no; `RET` doesn't answer.
- **Some keys repeat.** After `C-x C-=` (bigger text), `C-x {` (narrower tree) or
  `C-x ←` (previous buffer), the last key alone repeats (`=`, `{`, `←`) until any other.
  Bracket jumps (`] c`, `] f`, `] u`, `] h`, `] s` and their `[` twins) repeat with `;`
  (forward) and `,` (backward) even after moving around with `j` / `k` or marking files.
- **`:noh`** (`:nohlsearch`) followed by `RET` clears search highlights in any buffer,
  as in Evil; it is the only colon command.

### Keys everywhere

| Key | `M-x` command | Action |
| --- | --- | --- |
| `M-x` | — | Run any command by name |
| `C-g` | — | Cancel: a half-typed key, the minibuffer, a picker, a selection |
| `C-x C-f` | `find` | [Find a file](fuzzy-finder.md) in the revision under review |
| `C-x p g` | `grep` | [Search text](repository-search.md) across the revision under review |
| `M-,` / `C-M-,` | `back` / `forward` | [Back to where you were](jump-history.md), and forward again |
| `C-x b` | `switch-buffer` | Switch buffer (diff, log, project, help, every open file); `RET` alone goes back to the last one |
| `C-x k` | `kill-buffer` | Close the file in this window |
| `C-x ←` / `C-x →` | `previous-buffer` / `next-buffer` | Back through what this window showed, and forward again |
| `C-x o` | `other-window` | The next window (the file tree first, in project mode) |
| `C-w h` / `j` / `k` / `l` | `windmove-left` / `-down` / `-up` / `-right` | The window to the left / below / above / to the right |
| `C-x 3` / `C-x 2` | `split-window-right` / `-below` | Split the window side by side / stacked |
| `C-x 0` / `C-x 1` | `delete-window` / `delete-other-windows` | Close this window / every other window |
| `C-x 4 .` | `definition-other-window` | Go to definition in the other window |
| `C-x 4 t` | `test-or-code-other-window` | [From a test to its code](test-and-code.md), or code to its test, in the other window |
| `C-x p t` | `test-or-code` | The same, in this window |
| `C-x 4 C-f` | `find-file-other-window` | Find a file, into the other window |
| `C-x 4 b` | `switch-buffer-other-window` | Switch the other window to a file buffer |
| `C-x {` / `C-x }` | `shrink-window-horizontally` / `enlarge-…` | Narrower / wider [file tree](../2-project/file-tree.md) |
| `C-x t t` | `toggle-tree` | Hide or show the file tree |
| `C-x C-j` | `reveal` | The current file in the file tree |
| `C-x g` | `log` | The [commits buffer](../1-reviewing/commits-buffer.md) |
| `C-x p p` | `projects` | [Switch projects](../4-app/project-discovery.md) |
| `C-x p k` | `close` | Close the repository |
| `C-x v =` | `worktree` | The working-tree diff |
| `C-x v v` | `commit` | [Commit the reviewed changes](../1-reviewing/committing-reviewed-changes.md) |
| `C-x v c` | `changed` | Changed files and inline deleted lines ↔ all files |
| `C-x v w` | `diffmode` | Word ↔ whole-line diff highlighting |
| `C-x x g` | `refresh` | Recompute the comparison on screen |
| `C-x C-=` / `C-x C--` / `C-x C-0` | `text-scale-increase` / `-decrease` / `-reset` | [Bigger / smaller / default text](../4-app/appearance-and-desktop.md) |
| `C-h b` | `help` | Every key binding and command |
| `C-h m` | `describe-mode` | The current buffer's keys |
| `C-h k` | `describe-key` | Press a key to see what it runs |
| `:` | — | Read `:noh[lsearch]`, which clears search highlights |

Each buffer has its own keys besides: the [diff buffer](../1-reviewing/diff-buffer.md),
the [commits buffer](../1-reviewing/commits-buffer.md), the
[file tree](../2-project/file-tree.md), the [viewer](../2-project/file-viewer.md), and the
[start screen](../4-app/start-screen.md).

### `M-x` only

Rare or destructive commands have no key.

| Command | Action |
| --- | --- |
| `open` | [Open a repository](../4-app/start-screen.md) (folder browser) |
| `project-paths` | [Folders to discover projects in](../4-app/project-discovery.md) |
| `discover-projects` | Rescan those folders |
| `cleanup-projects` | Forget repositories that no longer exist |
| `checkout` | Choose the [branch under review](../1-reviewing/branch-under-review.md) |
| `compare` | Compare the review branch against a base |
| `show` | Review a commit by sha or subject |
| `note`, `note-file`, `note-commit` | A [note](../1-reviewing/notes.md) on the lines, the file, the commit |
| `export` | Write the branch's notes to one Markdown file |
| `review-commit` | [Mark whole commits reviewed](../1-reviewing/whole-commit-review.md) (`r` in the log) |
| `resolve` | [Resolve flags](../1-reviewing/resolving-flags.md) (`x` in the diff, the log and the project buffer) |
| `clear` | Clear this comparison's review, flag and ignore marks |
| `ignore-generated` | Ignore the [generated files](../1-reviewing/generated-files.md) still to review |
| `markdown-markup` | A Markdown file's raw text ↔ rendered |
| `image-toggle-display` | An SVG's picture ↔ its source (`C-c C-c` in the viewer) |
| `flag` | Flag the viewer's selection (`!` in the viewer) |
| `diff`, `project` | Switch to that buffer |
| `xref-audit` | The imports [cross-references](cross-references-javascript.md) can't follow |
| `version` | Which build is running |

### The minibuffer's keys

| Key | Action |
| --- | --- |
| `↓`, `C-n`, `C-s` | Next candidate (`C-s` in an empty Swiper search: the last search again) |
| `↑`, `C-p`, `C-r` | Previous candidate |
| `M-n` | Swiper and grep: search for the symbol at the cursor |
| `TAB` | Complete the candidate's name |
| `RET` | Run, open or accept |
| `y` / `n` | Answer a `y` / `n` question |
| `C-g`, `ESC` | Quit (to a question: no) |

## How it works

1. **One table.** `lib/keymap.ts`'s `KEYMAP` holds every binding per scope (`global`,
   `start`, `diff`, `log`, `tree`, `viewer`, `help`, `minibuffer`, `editor`), in Emacs
   notation. A `KeyBinding` names its keys, its `doc`, and the scope's `action` or the
   `command` it runs. Flags say how it is delivered: `external` (Vim or the mouse handles
   it; listed only), `vim` (mapped as a Vim command), `visual`, `counted`.
2. **One registry.** `useCommands` lists every `AppCommand`: a stable `id` that keys refer
   to, the `name` typed in `M-x`, `aliases`, a `label`, an optional `buffer` scope, and
   whether it is `enabled` here.
3. **One dispatcher.** Each buffer's `onKeyDown` calls `dispatchKey(scope, e, KEYMAP[scope],
   handlers)` with a typed `Record<…Action, KeyHandler>`, so an action without a handler
   fails the build. A handler returning `false` lets the key go on.
4. **One pending sequence.** `feedKey` adds a chord to the shared pending sequence:
   `match`, `pending` (a prefix, echoed after 600 ms), `undefined` (a prefix that went
   nowhere; consumed and echoed), or `none` (not this scope's; it goes on). `C-g` or `ESC`
   drops a pending sequence whoever started it.
5. **Global keys** are read on the window by `AppShell`'s `GlobalKeys`, skipped while a
   modal or the minibuffer is up (`modalDepth`) or text is being typed; a CodeMirror
   editor counts as typing only in Vim insert mode.
6. **Repeat maps.** `armRepeat` arms single keys after a command; `feedRepeat` runs them
   until another key disarms it.
7. **Help.** `HelpBuffer` builds its sections from `KEYMAP` and the registry;
   `describeNextKey` resolves the next key against the global and current scope's
   bindings and echoes the result.
8. **The minibuffer** (`state/minibuffer.ts`) holds at most one request: `command`,
   `buffer`, `choice`, `text`, `confirm`, `grep` or `swiper`. `Minibuffer.tsx` renders it,
   or the echo area (`useUIStore.flash`, `keyEcho`) when idle.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The bindings | [`src/lib/keymap.ts:26`](../../src/lib/keymap.ts#L26) | `KeyBinding`, `KEYMAP`, `GLOBAL_KEYS`, `commandKeys` |
| The commands | [`src/components/useCommands.ts:135`](../../src/components/useCommands.ts#L135) | `AppCommand`, `CommandId`, `useCommands` |
| Dispatch | [`src/lib/key-dispatch.ts:129`](../../src/lib/key-dispatch.ts#L129) | `feedKey`, `dispatchKey`, `settle`, `chordOf`, `contextScope` |
| Repeat maps | [`src/lib/key-dispatch.ts:239`](../../src/lib/key-dispatch.ts#L239) | `armRepeat`, `feedRepeat` |
| Bracket jump repeat | [`src/lib/bracket-repeat.ts:1`](../../src/lib/bracket-repeat.ts#L1) | `rememberDiffBracket`, `rememberProjectBracket`, `hookVimCharSearch` |
| `C-h k` | [`src/lib/key-dispatch.ts:263`](../../src/lib/key-dispatch.ts#L263) | `startDescribeKey`, `describeNextKey` |
| Global keys | [`src/components/AppShell.tsx:74`](../../src/components/AppShell.tsx#L74) | `GlobalKeys`, `isTypingTarget` |
| The help buffer | [`src/components/HelpBuffer.tsx:95`](../../src/components/HelpBuffer.tsx#L95) | `HelpBuffer`, `buildSections` |
| The minibuffer | [`src/components/Minibuffer.tsx:60`](../../src/components/Minibuffer.tsx#L60) | `Minibuffer`, `EchoArea`, `Prompt`, `rank` |
| What it reads | [`src/state/minibuffer.ts`](../../src/state/minibuffer.ts) | `MinibufferRequest`, `useMinibufferStore` |

## Code

The shared pending sequence
([`src/lib/key-dispatch.ts:129`](../../src/lib/key-dispatch.ts#L129)):

```ts
export function feedKey(owner: string, chord: string, bindings: readonly KeyBinding[]): Fed {
  // C-g abandons any half-typed sequence, whoever started it.
  if ((chord === "C-g" || chord === "ESC") && pending) {
    setPending(null);
    return { kind: "quit" };
  }
  const prior = pending?.owner === owner ? pending.keys : null;
  const keys = prior ? `${prior} ${chord}` : chord;
  // … match a binding, or keep a prefix pending
  if (prior) {
    setPending(null);
    return { kind: "undefined", keys };
  }
  return { kind: "none" };
}
```

How `M-x` ranks a candidate
([`src/components/Minibuffer.tsx:99`](../../src/components/Minibuffer.tsx#L99)):

```ts
function rank(candidate: Candidate, query: string): number | null {
  const name = candidate.name.toLowerCase();
  const aliases = candidate.aliases.map((alias) => alias.toLowerCase());
  if (name === query || aliases.includes(query)) return 0;
  if (name.startsWith(query)) return 1;
  if (aliases.some((alias) => alias.startsWith(query))) return 2;
  if (name.includes(query)) return 3;
  if (candidate.label.toLowerCase().includes(query)) return 4;
  return null;
}
```

## Decisions

- **Emacs keys, Vim in files.** The app's commands are Emacs's (`M-x`, `C-x b`,
  `M-.`), and reading code is Vim's. There is no Space palette and no `:` command line
  beyond `:noh`.
- **Keys only for what is used often.** Rare or destructive commands (`clear`, `export`,
  `note`) stay `M-x` only, so nothing is lost to a stray key.
- **One table, three uses.** Dispatch, `M-x`'s key column and the help buffer read the
  same `KEYMAP`, so help can't lie about a key.
- **Typed handlers.** A binding whose action no buffer handles fails `tsc`.
- **`y` / `n`, never `RET`, to delete.** A `RET` typed a moment too late must not confirm.

## Tests

`tests/keyboard.ts` (`npm run test:keyboard`): chords normalize modifiers and
punctuation; desktop keys and lone modifiers are not chords; prefixes match only when
complete; a prefix in one scope can't combine with another's key; `C-g` cancels any
pending prefix; undefined sequences are consumed and reported; declined handlers leave
events alone; repeat maps disarm on another key; context follows the focused buffer;
`C-h k` describes without running; pending prefixes show in the echo area; viewer keys
defer to Vim insert mode. `tests/focus.tsx` (`npm run test:focus`): after an `M-x`
command with nothing to do, the keyboard is back in the diff, the log, help or the tree.

## To change

- **A new command:** add its id to `CommandId` and an entry to `useCommands`, with an
  `M-x` name. Give it a key only if it is used often, in Emacs conventions: an entry in
  `GLOBAL_KEYS` with `command`, or in a buffer's scope with an `action` and a handler.
- **A new buffer key:** add the binding to its scope in `keymap.ts`; the build then
  requires the handler in that buffer's handler record.
- **Help text:** the binding's `doc`, or the command's `label`.

## See also

- [Windows and buffers](windows-and-buffers.md): what `C-x b`, `C-x o` and `C-x 4` do.
- [Search](search.md): `C-s`, `n` / `N`, `:noh`.
