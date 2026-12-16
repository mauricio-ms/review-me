import { Prec } from "@codemirror/state";
import { EditorView, keymap, type KeyBinding as CmKeyBinding } from "@codemirror/view";
import { getCM } from "@replit/codemirror-vim";

import { lastViewerBracket } from "../lib/bracket-repeat";
import { quitFile } from "../lib/buffers";
import { toggleImageDisplay } from "../lib/images";
import { recordJump } from "../lib/jumps";
import { KEYMAP, type ViewerAction } from "../lib/keymap";
import { followLinkAtCursor } from "../lib/markdown";
import { gotoChange, gotoChangedFile } from "../lib/project-diff";
import {
  flagHere,
  gotoFileToReview,
  resolveHere,
  reviewHere,
  unmarkHere,
} from "../lib/project-review";
import { setProjectCursor } from "../lib/project-view";
import { openSearchCommand } from "../lib/search";
import { findUsages, gotoDefinition } from "../lib/xref";
import { useMinibufferStore } from "../state/minibuffer";
import { inVimInsertMode } from "./cm-shared";
import { swiperHere } from "./swiper";

/** Run an action unless vim is mid-insert, where the key must stay literal. */
function normalOnly(action: ViewerHandler) {
  return (view: EditorView) => {
    if (inVimInsertMode(view)) return false;
    // A colon in f: / t: is a motion's literal target, not a command prompt.
    if (action === VIEWER_HANDLERS["search-command"] && getCM(view)?.state.vim?.expectLiteralNext) return false;
    action(1, false);
    return true;
  };
}

/** `M-g g`: read a line number in the minibuffer and go there (a jump `M-,` undoes). */
function promptGotoLine(): void {
  useMinibufferStore.getState().open({
    kind: "text",
    prompt: "Goto line:",
    initial: "",
    onAccept: (value) => {
      const line = Number.parseInt(value.trim(), 10);
      if (!Number.isFinite(line)) return;
      recordJump();
      setProjectCursor(line);
    },
  });
}

/**
 * A viewer action. `count` is vim's (`3]c`), 1 from a CodeMirror key; `visual` says it
 * was pressed in vim's visual mode, on a selection.
 */
type ViewerHandler = (count: number, visual: boolean) => void;

function repeatViewerBracket(step: 1 | -1, count: number): void {
  switch (lastViewerBracket()) {
    case "change":
      gotoChange(step, count);
      return;
    case "file":
      gotoChangedFile(step, count);
      return;
    case "to-review":
      gotoFileToReview(step, count);
      return;
    default:
      return;
  }
}

export const VIEWER_HANDLERS: Record<ViewerAction, ViewerHandler> = {
  definition: () => void gotoDefinition(),
  references: () => void findUsages(),
  "follow-link": () => void followLinkAtCursor(),
  "goto-line": promptGotoLine,
  "toggle-display": () => toggleImageDisplay(),
  swiper: () => swiperHere(),
  "search-next": (count) => swiperHere({ direction: 1, count }),
  "search-prev": (count) => swiperHere({ direction: -1, count }),
  "search-command": openSearchCommand,
  "next-change": (count) => gotoChange(1, count),
  "prev-change": (count) => gotoChange(-1, count),
  "next-file": (count) => gotoChangedFile(1, count),
  "prev-file": (count) => gotoChangedFile(-1, count),
  "next-to-review": (count) => gotoFileToReview(1, count),
  "prev-to-review": (count) => gotoFileToReview(-1, count),
  "repeat-next": (count) => repeatViewerBracket(1, count),
  "repeat-prev": (count) => repeatViewerBracket(-1, count),
  review: () => void reviewHere(),
  flag: () => void flagHere(),
  resolve: (_count, visual) => void resolveHere(visual),
  unmark: (_count, visual) => void unmarkHere(visual),
  quit: quitFile,
};

/** `M-g g` → `Alt-g g`: keymap.ts's Emacs notation in CodeMirror's spelling. */
function cmKey(keys: string): string {
  return keys
    .split(" ")
    .map((chord) =>
      chord
        .replace(/^C-M-/, "Ctrl-Alt-")
        .replace(/^C-/, "Ctrl-")
        .replace(/^M-/, "Alt-")
        .replace(/RET$/, "Enter"),
    )
    .join(" ");
}

// The vim-bound ones are mapped in `vim-nav.ts` instead.
const bindings: CmKeyBinding[] = KEYMAP.viewer.flatMap((binding) =>
  binding.external || binding.vim || !binding.action
    ? []
    : binding.keys.map((keys) => ({
        key: cmKey(keys),
        run: normalOnly(VIEWER_HANDLERS[binding.action as ViewerAction]),
      })),
);

/**
 * The viewer's own keys (`keymap.ts`'s `viewer` scope): emacs-xref navigation —
 * `M-.` definition · `M-?` references (`M-,` back is global: history spans every
 * buffer) — `C-c C-o` a Markdown link, `M-g g` go to line, and `C-s` Swiper.
 *
 * Alt chords rather than vim's `C-o`/`C-i` on purpose. codemirror-vim binds those to
 * its own jump list, whose marks are anchored into the document — and each buffer has
 * its own document, so that list can't follow a jump across files. Alt sidesteps it
 * rather than overriding it.
 */
export const viewerKeymap = Prec.highest(
  keymap.of([
    ...bindings,
    // `?` needs shift on most layouts; CodeMirror may resolve `M-?` as either spelling.
    { key: "Shift-Alt-/", run: normalOnly(VIEWER_HANDLERS.references) },
  ]),
);
