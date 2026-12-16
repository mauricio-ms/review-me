import { Vim } from "@replit/codemirror-vim";

import { activeView } from "./project-view";
import { useUIStore } from "../state/ui";

export type DiffBracketMotion = "hunk" | "file" | "section";
export type ProjectBracketMotion = "change" | "file" | "to-review";

/**
 * Last `[x` / `]x` navigation per surface, so `;` repeats forward and `,` repeats
 * backward without re-typing brackets (as in nvim-treesitter-textobjects / mini.bracketed).
 *
 * In the code viewer, running Vim's `f` / `F` / `t` / `T` clears `viewerMotion` so `;` / `,`
 * immediately return to repeating character search — whichever motion ran last owns `;` / `,`.
 */
let diffMotion: DiffBracketMotion | null = null;
let viewerMotion: ProjectBracketMotion | null = null;
let treeMotion: "to-review" | null = null;

type VimCharSearchState = {
  increment: number;
  forward: boolean;
  selectedCharacter: string;
};

const hookedCharStates = new WeakSet<object>();

/**
 * Observe Vim's `f` / `F` / `t` / `T` character-search writes on `lastCharacterSearch`.
 * Keeping `defaultKeymap` untouched preserves Vim's own `expectLiteralNext` (so `f:` and `t:`
 * keep working) as well as visual and operator-pending motions (`vf(`, `y;`).
 */
export function hookVimCharSearch(): void {
  const vimApi = Vim as unknown as {
    getVimGlobalState_?: () => { lastCharacterSearch?: VimCharSearchState } | undefined;
  };
  const state = vimApi.getVimGlobalState_?.()?.lastCharacterSearch;
  if (!state || hookedCharStates.has(state)) return;
  hookedCharStates.add(state);
  let value = state.selectedCharacter;
  Object.defineProperty(state, "selectedCharacter", {
    configurable: true,
    enumerable: true,
    get: () => value,
    set: (next: string) => {
      value = next;
      // Ignore modal editors (note/commit dialogs) so their `f`/`t` never clobbers the viewer's repeat.
      if (next && useUIStore.getState().modalDepth === 0 && activeView()) {
        viewerMotion = null;
      }
    },
  });
}

export function rememberDiffBracket(kind: DiffBracketMotion): void {
  diffMotion = kind;
}

export function lastDiffBracket(): DiffBracketMotion | null {
  return diffMotion;
}

export function rememberProjectBracket(kind: ProjectBracketMotion): void {
  hookVimCharSearch();
  viewerMotion = kind;
  if (kind === "to-review") treeMotion = "to-review";
}

export function lastViewerBracket(): ProjectBracketMotion | null {
  return viewerMotion;
}

export function lastTreeBracket(): "to-review" | null {
  return treeMotion;
}

export function clearViewerBracket(): void {
  viewerMotion = null;
}

export function resetBracketRepeat(): void {
  diffMotion = null;
  viewerMotion = null;
  treeMotion = null;
}
