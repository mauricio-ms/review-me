import type { CommandId } from "../components/useCommands";

/**
 * Every key binding in the app, in Emacs notation: chords are `C-x`, `M-.`, `RET`,
 * `TAB`, `ESC`, `<down>`, or a plain character, and a sequence is chords separated by
 * spaces (`C-x C-f`, `g g`, `] h`).
 *
 * This table is the single source for three things — what a key does (each scope's
 * dispatcher matches against it), the key column in `M-x`, and the help buffer
 * (`C-h b`) — so the cheat sheet can't drift from the keys. A key that isn't listed
 * here doesn't exist: add it here, then handle its action (the handler maps are typed
 * `Record<…Action, …>`, so a new action that nothing handles fails the build).
 */

export type KeyScope =
  | "global"
  | "start"
  | "diff"
  | "log"
  | "tree"
  | "viewer"
  | "help"
  | "minibuffer"
  | "editor";

export type KeyBinding = {
  /** Alternative sequences that do the same thing. */
  readonly keys: readonly string[];
  /** What it does, as the help buffer says it. */
  readonly doc: string;
  /** The scope's handler that runs it. */
  readonly action?: string;
  /** The `M-x` command it runs (global), or is the key for (M-x shows it). */
  readonly command?: CommandId;
  /** How the help buffer writes the keys when listing every alternative is noise. */
  readonly label?: string;
  /** Provided by vim or the mouse rather than dispatched from here: listed only. */
  readonly external?: true;
  /**
   * Bound as a vim mapping (`editor/vim-nav.ts`) rather than a CodeMirror key: a key
   * sequence vim also uses (`]` begins `]]`, `]c`, …) must reach vim whole.
   */
  readonly vim?: true;
  /** A `vim` key that also works in visual mode, on the selection (which it ends). */
  readonly visual?: true;
  /** Accept Vim numeric prefixes (including an operator's motion count). */
  readonly counted?: true;
};

type ActionOfEntry<E> = E extends { readonly action: infer A extends string } ? A : never;
type ActionOf<T extends readonly unknown[]> = ActionOfEntry<T[number]>;

/** Everywhere outside a text field, a modal, or vim's insert mode. */
const GLOBAL_KEYS = [
  { keys: [":"], action: "search-command", doc: ":noh[lsearch] clears search highlights in every buffer" },
  { keys: ["M-x"], action: "execute-extended-command", doc: "run any command by name" },
  {
    keys: ["C-g"],
    action: "keyboard-quit",
    doc: "cancel: a half-typed key, the minibuffer, a selection",
  },
  { keys: ["C-x C-f"], command: "find", doc: "find a file in the revision under review" },
  { keys: ["C-x p g"], command: "grep", doc: "search text across the revision under review" },
  { keys: ["M-,"], command: "back", doc: "back to where you were (a file, the diff, the log)" },
  { keys: ["C-M-,"], command: "forward", doc: "forward again, to where M-, came back from" },
  { keys: ["C-x b"], command: "switch-buffer", doc: "switch buffer (open files too)" },
  { keys: ["C-x k"], command: "kill-buffer", doc: "close the file in this window" },
  {
    keys: ["C-x <left>"],
    command: "previous-buffer",
    doc: "back to what this window showed before (then <left> <right> alone keep going)",
  },
  {
    keys: ["C-x <right>"],
    command: "next-buffer",
    doc: "forward again, to what C-x <left> stepped back from",
  },
  { keys: ["C-x o"], command: "other-window", doc: "the next window (the file tree first)" },
  { keys: ["C-w h"], command: "windmove-left", doc: "the window to the left (or the tree)" },
  { keys: ["C-w j"], command: "windmove-down", doc: "the window below" },
  { keys: ["C-w k"], command: "windmove-up", doc: "the window above" },
  { keys: ["C-w l"], command: "windmove-right", doc: "the window to the right" },
  { keys: ["C-x 3"], command: "split-window-right", doc: "split the window: a new one to the right" },
  { keys: ["C-x 2"], command: "split-window-below", doc: "split the window: a new one below" },
  { keys: ["C-x 0"], command: "delete-window", doc: "close this window" },
  { keys: ["C-x 1"], command: "delete-other-windows", doc: "close every other window" },
  {
    keys: ["C-x 4 ."],
    command: "definition-other-window",
    doc: "go to definition in the other window, keeping this file in view",
  },
  {
    keys: ["C-x 4 t"],
    command: "test-or-code-other-window",
    doc: "the code a test tests, or a file's test, in the other window",
  },
  {
    keys: ["C-x 4 C-f", "C-x 4 f"],
    command: "find-file-other-window",
    doc: "find a file, into the other window",
  },
  { keys: ["C-x 4 b"], command: "switch-buffer-other-window", doc: "switch to a file buffer in the other window" },
  { keys: ["C-x p t"], command: "test-or-code", doc: "from a test to its code, or code to its test" },
  {
    keys: ["C-x {"],
    command: "shrink-tree",
    doc: "narrower file tree (then { } alone keep adjusting)",
  },
  { keys: ["C-x }"], command: "enlarge-tree", doc: "wider file tree" },
  { keys: ["C-x t t"], command: "toggle-tree", doc: "hide the file tree, or show it again" },
  {
    keys: ["C-x C-j"],
    command: "reveal",
    doc: "the current file in the file tree (in the diff, the one at the cursor)",
  },
  { keys: ["C-x g"], command: "log", doc: "the commits buffer" },
  { keys: ["C-x p p"], command: "recent", doc: "switch projects (fuzzy search recent and discovered)" },
  { keys: ["C-x p k"], command: "close", doc: "close the repository" },
  { keys: ["C-x v ="], command: "worktree", doc: "the working-tree diff" },
  { keys: ["C-x v v"], command: "commit-reviewed", doc: "commit the reviewed changes" },
  { keys: ["C-x v c"], command: "changed", doc: "toggle changed files and inline deleted lines" },
  { keys: ["C-x v w"], command: "diff-mode", doc: "toggle word or whole-line diff highlighting" },
  { keys: ["C-x x g"], command: "refresh", doc: "refresh" },
  {
    keys: ["C-x C-=", "C-x C-+"],
    command: "text-scale-increase",
    doc: "bigger text (then = + - 0 alone keep adjusting)",
  },
  { keys: ["C-x C--"], command: "text-scale-decrease", doc: "smaller text" },
  { keys: ["C-x C-0"], command: "text-scale-reset", doc: "back to the default text size" },
  { keys: ["C-h b"], command: "help", doc: "every key binding and command" },
  { keys: ["C-h m"], command: "describe-mode", doc: "the current buffer's keys" },
  { keys: ["C-h k"], command: "describe-key", doc: "press a key to see what it runs" },
] as const satisfies readonly KeyBinding[];

/** The start screen, while no repository is open. */
const START_KEYS = [
  { keys: ["j", "<down>"], action: "down", doc: "next repository" },
  { keys: ["k", "<up>"], action: "up", doc: "previous repository" },
  { keys: ["RET"], action: "open", doc: "open the repository" },
  {
    keys: ["1", "2", "3", "4", "5", "6", "7", "8", "9"],
    label: "1 … 9",
    action: "open-nth",
    doc: "open a repository by its number",
  },
  { keys: ["/"], action: "search", doc: "fuzzy search all projects" },
] as const satisfies readonly KeyBinding[];

const DIFF_KEYS = [
  { keys: ["j", "<down>"], action: "down", counted: true, doc: "next row (accepts a count)" },
  { keys: ["k", "<up>"], action: "up", counted: true, doc: "previous row (accepts a count)" },
  { keys: ["g g"], action: "first", counted: true, doc: "first row (or counted row)" },
  { keys: ["G"], action: "last", counted: true, doc: "last row (or counted row)" },
  { keys: ["] h"], action: "next-hunk", counted: true, doc: "next hunk (accepts a count)" },
  { keys: ["[ h"], action: "prev-hunk", counted: true, doc: "previous hunk (accepts a count)" },
  { keys: ["] f"], action: "next-file", counted: true, doc: "next file (accepts a count)" },
  { keys: ["[ f"], action: "prev-file", counted: true, doc: "previous file (accepts a count)" },
  { keys: ["] s"], action: "next-section", counted: true, doc: "next section (accepts a count)" },
  { keys: ["[ s"], action: "prev-section", counted: true, doc: "previous section (accepts a count)" },
  { keys: [";"], action: "repeat-next", counted: true, doc: "repeat the last ] / [ jump forward (accepts a count)" },
  { keys: [","], action: "repeat-prev", counted: true, doc: "repeat the last ] / [ jump backward (accepts a count)" },
  { keys: ["^"], action: "parent-section", counted: true, doc: "enclosing file or section (magit-section-up)" },
  { keys: ["TAB"], action: "toggle", doc: "fold or unfold (the commit message too)" },
  { keys: ["RET"], action: "open", doc: "open the file at this line (on a file or hunk, its first change), as a buffer" },
  { keys: ["o"], action: "open-other", doc: "open the file, there, in the other window" },
  {
    keys: ["C-o"],
    action: "display-other",
    doc: "show the file in the other window, staying here",
  },
  { keys: ["v", "V"], action: "visual", doc: "select lines" },
  { keys: ["y"], action: "yank", counted: true, doc: "yank selection to clipboard; otherwise start a yank motion" },
  { keys: ["y y"], action: "yank-lines", counted: true, doc: "yank source line(s) to clipboard (3yy yanks three)" },
  {
    keys: ["y j", "y <down>", "y k", "y <up>", "y g g", "y G", "y ] h", "y [ h", "y ] f", "y [ f", "y ] s", "y [ s"],
    label: "y {motion}", action: "yank-motion", counted: true,
    doc: "yank through a row motion to clipboard (accepts counts)",
  },
  { keys: ["ESC", "C-g"], action: "escape", doc: "end the selection" },
  { keys: ["r"], action: "review", doc: "mark reviewed (on the commit's row, the whole commit: asks first)" },
  { keys: ["f"], action: "flag", doc: "flag" },
  { keys: ["x"], action: "resolve", command: "resolve", doc: "resolve flags here (asks first); keeps notes" },
  { keys: ["i"], action: "ignore", doc: "ignore" },
  { keys: ["u"], action: "unmark", doc: "unmark" },
  {
    keys: ["C-s"],
    action: "swiper",
    command: "swiper",
    doc: "search the diff (Swiper), folded files too: they open as you land on them",
  },
  { keys: ["C-e"], action: "scroll-down", doc: "scroll one line down" },
  { keys: ["n"], action: "search-next", command: "search-next", counted: true, doc: "next search match (wraps; accepts a count)" },
  { keys: ["N"], action: "search-prev", command: "search-prev", counted: true, doc: "previous search match (wraps; accepts a count)" },
  { keys: ["C-r"], action: "scroll-up", doc: "scroll one line up" },
  {
    keys: ["q"],
    action: "quit",
    doc: "back to the commits buffer (reviewing a commit or a range)",
  },
] as const satisfies readonly KeyBinding[];

const LOG_KEYS = [
  { keys: ["j", "<down>"], action: "down", doc: "next commit" },
  { keys: ["k", "<up>"], action: "up", doc: "previous commit" },
  { keys: ["g g"], action: "first", doc: "first commit" },
  { keys: ["G"], action: "last", doc: "last commit" },
  { keys: ["v", "V"], action: "visual", doc: "select commits, extending with motions" },
  { keys: ["ESC", "C-g"], action: "escape", doc: "cancel the commit selection" },
  {
    keys: ["r"],
    action: "review",
    command: "review-commit",
    doc: "mark this commit, or the selected commits, reviewed as a whole (asks first)",
  },
  { keys: ["x"], action: "resolve", command: "resolve", doc: "resolve flags on this commit or the selected commits (asks first)" },
  { keys: ["u"], action: "unmark", doc: "unmark this commit or the selected commits: every mark off them (asks first; says how many notes go)" },
  { keys: ["RET"], action: "open", doc: "review this commit" },
  { keys: ["o"], action: "open-other", doc: "review this commit in the other window" },
  { keys: ["b"], action: "range", doc: "review the whole listed range as one diff" },
  { keys: ["n"], action: "search-next", command: "search-next", doc: "next match of this log's own search (wraps)" },
  { keys: ["N"], action: "search-prev", command: "search-prev", doc: "previous match of this log's own search (wraps)" },
  {
    keys: ["C-s"],
    action: "swiper",
    command: "swiper",
    doc: "find a commit by subject in a separate, initially empty picker",
  },
] as const satisfies readonly KeyBinding[];

const TREE_KEYS = [
  { keys: ["n"], action: "search-next", command: "search-next", doc: "next search match in the tree (wraps)" },
  { keys: ["N"], action: "search-prev", command: "search-prev", doc: "previous search match in the tree (wraps)" },
  { keys: ["j", "<down>"], action: "down", doc: "next row (a file shows as a preview)" },
  { keys: ["k", "<up>"], action: "up", doc: "previous row" },
  { keys: ["g g"], action: "first", doc: "first row" },
  { keys: ["G"], action: "last", doc: "last row" },
  {
    keys: ["] u"],
    action: "next-to-review",
    command: "next-unreviewed",
    doc: "next file still to review, previewed at what's left in it (wraps)",
  },
  {
    keys: ["[ u"],
    action: "prev-to-review",
    command: "prev-unreviewed",
    doc: "previous file still to review (wraps)",
  },
  { keys: [";"], action: "repeat-next", doc: "repeat the last ] / [ jump forward" },
  { keys: [","], action: "repeat-prev", doc: "repeat the last ] / [ jump backward" },
  { keys: ["TAB"], action: "toggle", doc: "fold or unfold the folder" },
  { keys: ["RET", "l", "<right>"], action: "open", doc: "open the file or the folder" },
  { keys: ["o"], action: "open-other", doc: "open the file in the other window" },
  { keys: ["h", "<left>"], action: "close", doc: "close the folder, or go to its parent" },
  { keys: ["r"], action: "review", doc: "mark the file reviewed" },
  { keys: ["f"], action: "flag", doc: "flag the file" },
  { keys: ["i"], action: "ignore", doc: "ignore the file" },
  { keys: ["x"], action: "resolve", command: "resolve", doc: "resolve the file's flags (asks first); keeps notes" },
  { keys: ["u"], action: "unmark", doc: "unmark the file (asks before deleting a note)" },
  { keys: ["q"], action: "quit", doc: "back to the diff" },
] as const satisfies readonly KeyBinding[];

/** The code viewer is CodeMirror in vim normal mode; these go through its keymap. */
const VIEWER_KEYS = [
  { keys: ["n"], action: "search-next", command: "search-next", vim: true, doc: "next search match (wraps; accepts a count)" },
  { keys: ["N"], action: "search-prev", command: "search-prev", vim: true, doc: "previous search match (wraps; accepts a count)" },
  { keys: [":"], action: "search-command", doc: ":noh[lsearch] clears search highlights, keeping the query for n / N" },
  { keys: ["y"], external: true, doc: "Vim yank to clipboard: yy, y + motion, or visual selection; counts work" },
  { keys: ["ESC", "C-["], external: true, doc: "cancel a Vim prefix or return to normal mode; keeps search highlights" },
  { keys: ["] c"], action: "next-change", vim: true, doc: "next change in this file" },
  { keys: ["[ c"], action: "prev-change", vim: true, doc: "previous change in this file" },
  {
    keys: ["] f"],
    action: "next-file",
    vim: true,
    doc: "next changed file, at its first change",
  },
  { keys: ["[ f"], action: "prev-file", vim: true, doc: "previous changed file" },
  {
    keys: ["] u"],
    action: "next-to-review",
    command: "next-unreviewed",
    vim: true,
    doc: "next file still to review, at what's left in it (wraps)",
  },
  {
    keys: ["[ u"],
    action: "prev-to-review",
    command: "prev-unreviewed",
    vim: true,
    doc: "previous file still to review (wraps)",
  },
  {
    keys: [";"],
    action: "repeat-next",
    vim: true,
    doc: "repeat the last ] / [ jump forward (or Vim's f / t search)",
  },
  {
    keys: [","],
    action: "repeat-prev",
    vim: true,
    doc: "repeat the last ] / [ jump backward (or Vim's f / t search)",
  },
  { keys: ["r"], action: "review", vim: true, doc: "mark this file reviewed" },
  {
    keys: ["!"],
    action: "flag",
    command: "flag",
    vim: true,
    visual: true,
    doc: "flag the selected lines, or the cursor's",
  },
  {
    keys: ["x"],
    action: "resolve",
    command: "resolve",
    vim: true,
    visual: true,
    doc: "resolve the flags on the selected lines, else the whole file's (asks first); keeps notes",
  },
  {
    keys: ["u"],
    action: "unmark",
    vim: true,
    visual: true,
    doc: "unmark the selected lines, else the whole file (asks before deleting a note)",
  },
  {
    keys: ["M-."],
    action: "definition",
    command: "goto-def",
    doc: "go to definition (in Markdown, where the link points)",
  },
  { keys: ["M-?"], action: "references", command: "find-refs", doc: "find references" },
  {
    keys: ["C-c C-o"],
    action: "follow-link",
    doc: "follow the Markdown link at the cursor: a file, a heading, a folder in the tree",
  },
  {
    keys: ["C-c C-c"],
    action: "toggle-display",
    command: "image-toggle-display",
    doc: "an SVG: the picture ↔ its source (Emacs's image-toggle-display)",
  },
  { keys: ["M-g g"], action: "goto-line", doc: "go to line" },
  {
    keys: ["C-s"],
    action: "swiper",
    command: "swiper",
    doc: "search the file and its removed lines (Swiper), the file following",
  },
  {
    keys: ["C-<mouse-1>"],
    label: "C-click",
    external: true,
    doc: "go to definition (in Markdown, follow the link)",
  },
  {
    keys: ["q"],
    action: "quit",
    vim: true,
    doc: "back to the diff (a window split off beside it closes)",
  },
  {
    keys: ["h", "j", "k", "l"],
    label: "h j k l w b / …",
    external: true,
    doc: "vim motions and search, the arrows too (the viewer is read-only)",
  },
] as const satisfies readonly KeyBinding[];

const HELP_KEYS = [
  { keys: ["n"], action: "search-next", command: "search-next", doc: "next search match in help (wraps)" },
  { keys: ["N"], action: "search-prev", command: "search-prev", doc: "previous search match in help (wraps)" },
  { keys: ["j", "<down>"], action: "down", doc: "scroll down" },
  { keys: ["k", "<up>"], action: "up", doc: "scroll up" },
  { keys: ["g g"], action: "first", doc: "top" },
  { keys: ["G"], action: "last", doc: "bottom" },
  { keys: ["C-s"], action: "search", doc: "search the bindings" },
  { keys: ["q"], action: "quit", doc: "back to where you were" },
] as const satisfies readonly KeyBinding[];

/** `M-x`, `C-x b`, and every prompt read at the bottom of the window. */
const MINIBUFFER_KEYS = [
  {
    keys: ["<down>", "C-n", "C-s"],
    action: "next",
    doc: "next candidate (C-s in an empty Swiper search: the last search again)",
  },
  { keys: ["<up>", "C-p", "C-r"], action: "prev", doc: "previous candidate" },
  { keys: ["M-n"], action: "yank-symbol", doc: "Swiper / grep: search for the symbol at the cursor" },
  { keys: ["TAB"], action: "complete", doc: "complete the candidate's name" },
  { keys: ["RET"], action: "accept", doc: "run, open, or accept" },
  { keys: ["y"], action: "yes", doc: "yes, to a question that asks (y or n)" },
  { keys: ["n"], action: "no", doc: "no, to a question that asks (y or n)" },
  { keys: ["C-g", "ESC"], action: "quit", doc: "quit (to a question: no)" },
] as const satisfies readonly KeyBinding[];

/** The note and commit-message editors (vim inside, Emacs to finish). */
const EDITOR_KEYS = [
  { keys: ["C-c C-c", "C-RET"], action: "finish", doc: "save and close" },
  { keys: ["C-c C-k"], action: "cancel", doc: "cancel, discarding the edit" },
  { keys: [":wq", ":q"], label: ":wq :q", external: true, doc: "the same, from vim" },
] as const satisfies readonly KeyBinding[];

export type GlobalAction = ActionOf<typeof GLOBAL_KEYS>;
export type StartAction = ActionOf<typeof START_KEYS>;
export type DiffAction = ActionOf<typeof DIFF_KEYS>;
export type LogAction = ActionOf<typeof LOG_KEYS>;
export type TreeAction = ActionOf<typeof TREE_KEYS>;
export type ViewerAction = ActionOf<typeof VIEWER_KEYS>;
export type HelpAction = ActionOf<typeof HELP_KEYS>;
export type MinibufferAction = ActionOf<typeof MINIBUFFER_KEYS>;
export type EditorAction = ActionOf<typeof EDITOR_KEYS>;

export const KEYMAP: Record<KeyScope, readonly KeyBinding[]> = {
  global: GLOBAL_KEYS,
  start: START_KEYS,
  diff: DIFF_KEYS,
  log: LOG_KEYS,
  tree: TREE_KEYS,
  viewer: VIEWER_KEYS,
  help: HELP_KEYS,
  minibuffer: MINIBUFFER_KEYS,
  editor: EDITOR_KEYS,
};

export const SCOPE_TITLE: Record<KeyScope, string> = {
  global: "Everywhere",
  start: "Start screen",
  diff: "Diff buffer",
  log: "Commits buffer (log)",
  tree: "Project tree",
  viewer: "Code viewer",
  help: "Help",
  minibuffer: "Minibuffer",
  editor: "Note and commit editors",
};

/** How the help buffer and `M-x` write a binding's keys. */
export function keysLabel(binding: KeyBinding): string {
  return binding.label ?? binding.keys.join(", ");
}

/** The key for `command` reachable from `scope` (global keys first), if it has one. */
export function commandKeys(command: CommandId, scope: KeyScope): string | null {
  const binding = [...KEYMAP.global, ...KEYMAP[scope]].find(
    (b) => b.command === command && !b.external,
  );
  return binding ? keysLabel(binding) : null;
}

/** Every command some binding runs or names — the rest are `M-x` only. */
export function boundCommands(): Set<CommandId> {
  const out = new Set<CommandId>();
  for (const bindings of Object.values(KEYMAP)) {
    for (const b of bindings) if (b.command) out.add(b.command);
  }
  return out;
}
