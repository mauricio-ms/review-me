import { createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, assert, beforeEach, equal, mock, run, test, waitFor } from "./support";
import { file, hunk, line, openFile, repoFixture, resetState, summary } from "./fixtures";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { getCM, Vim, vim } from "@replit/codemirror-vim";
import ProjectTree from "../src/components/ProjectTree";
import { inVimInsertMode, vimEscapeKeymap } from "../src/editor/cm-shared";
import { defineNavVim } from "../src/editor/vim-nav";
import { viewerKeymap } from "../src/editor/viewer-keymap";
import {
  armRepeat, chordOf, contextScope, describeNextKey, dispatchKey, feedKey, feedRepeat,
  isDescribingKey, startDescribeKey,
} from "../src/lib/key-dispatch";
import type { KeyBinding } from "../src/lib/keymap";
import { projectCursor, registerFileView } from "../src/lib/project-view";
import { useFilesStore } from "../src/state/files";
import { useMinibufferStore } from "../src/state/minibuffer";
import { useProjectStore } from "../src/state/project";
import { useUIStore } from "../src/state/ui";
import { useWindowStore } from "../src/state/windows";

const event = (key: string, extra: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...extra });
const bindings: KeyBinding[] = [
  { keys: ["C-x b"], action: "switch", doc: "switch buffer" },
  { keys: ["g g"], action: "top", doc: "go to top" },
  { keys: [":w"], external: true, doc: "vim write" },
];
let view: EditorView | null = null;
let extraView: EditorView | null = null;
let treeRoot: Root | null = null;
let unregister: (() => void) | null = null;
beforeEach(() => {
  resetState();
  feedKey("test", "C-g", []); armRepeat({});
  if (isDescribingKey()) describeNextKey(event("Escape"), "global", [], () => null);
});
afterEach(() => {
  treeRoot?.unmount(); treeRoot = null;
  unregister?.(); unregister = null;
  extraView?.destroy(); extraView = null;
  view?.destroy(); view = null;
  document.querySelectorAll(".keyboard-fixture").forEach(node => node.remove());
});

test("keyboard chords normalize modifiers, shifted names and punctuation", () => {
  equal(chordOf(event("X", { ctrlKey: true })), "C-x");
  equal(chordOf(event("x", { ctrlKey: true, shiftKey: true })), "C-X");
  equal(chordOf(event("?", { altKey: true, shiftKey: true })), "M-?");
  equal(chordOf(event("Tab", { shiftKey: true })), "S-TAB");
  equal(chordOf(event("ArrowLeft", { ctrlKey: true })), "C-<left>");
  equal(chordOf(event("F5")), "<f5>");
  // Dead circumflex (US-International Shift+6) waits for Space or a second Shift+6,
  // stays idempotent when read twice for the same event, and ignores lone Shift in between.
  const firstDead = event("Dead", { code: "Digit6", shiftKey: true });
  equal(chordOf(firstDead), null);
  equal(chordOf(firstDead), null);
  const space = event(" ");
  equal(chordOf(space), "^");
  equal(chordOf(space), "^");
  equal(chordOf(event("Dead", { code: "Digit6", shiftKey: true })), null);
  equal(chordOf(event("Shift")), null);
  equal(chordOf(event("Dead", { code: "Digit6", shiftKey: true })), "^");
  // Any other key cancels the pending dead circumflex and passes through normally.
  equal(chordOf(event("Dead", { code: "Digit6", shiftKey: true })), null);
  equal(chordOf(event("r")), "r");
});

test("desktop keys, composition events and lone modifiers are not app chords", () => {
  for (const key of ["Shift", "Control", "AltGraph", "Dead", "Process", "Unidentified"]) equal(chordOf(event(key)), null);
  equal(chordOf(event("x", { metaKey: true })), null);
});

test("prefix sequences match only after completion and clear after a match", () => {
  equal(feedKey("one", "C-x", bindings), { kind: "pending", keys: "C-x" });
  const matched = feedKey("one", "b", bindings);
  equal(matched.kind, "match");
  if (matched.kind === "match") equal(matched.binding.action, "switch");
  equal(feedKey("one", "b", bindings), { kind: "none" });
});

test("a prefix in one key scope cannot combine with a key in another", () => {
  feedKey("global", "C-x", bindings);
  equal(feedKey("diff", "b", bindings), { kind: "none" });
  equal(feedKey("diff", "g", bindings), { kind: "pending", keys: "g" });
  equal(feedKey("global", "g", bindings), { kind: "pending", keys: "g" });
});

test("C-g cancels a pending prefix regardless of which scope owns it", () => {
  feedKey("global", "C-x", bindings);
  equal(feedKey("minibuffer", "C-g", bindings), { kind: "quit" });
  equal(feedKey("global", "b", bindings), { kind: "none" });
});

test("undefined prefixed keys are consumed and reported while unrelated keys pass through", () => {
  const handlers = { switch: () => true, top: () => true };
  const unrelated = event("z"); equal(dispatchKey("diff", unrelated, bindings, handlers), false); equal(unrelated.defaultPrevented, false);
  dispatchKey("diff", event("x", { ctrlKey: true }), bindings, handlers);
  const undefinedKey = event("z"); equal(dispatchKey("diff", undefinedKey, bindings, handlers), true);
  equal(undefinedKey.defaultPrevented, true); equal(useUIStore.getState().flash, "C-x z is undefined");
});

test("declined handlers and externally handled bindings leave events unconsumed", () => {
  const keys: KeyBinding[] = [{ keys: ["r"], action: "review", doc: "review" }, ...bindings];
  const e = event("r"); equal(dispatchKey("viewer", e, keys, { review: () => false }), false);
  equal(e.defaultPrevented, false); equal(feedKey("viewer", ":w", keys), { kind: "none" });
});

test("repeat maps run matching keys and disarm on the first different key", () => {
  let repeats = 0; armRepeat({ "<left>": () => repeats++ });
  const left = event("ArrowLeft"); equal(feedRepeat(left), true); equal(left.defaultPrevented, true);
  equal(repeats, 1); equal(feedRepeat(event("z")), false); equal(feedRepeat(event("ArrowLeft")), false);
});

test("context follows the actual focused buffer and tree, including help without a repository", () => {
  equal(contextScope(), "start"); useWindowStore.getState().show(1, "help"); equal(contextScope(), "help");
  repoFixture(); const a = openFile(); useWindowStore.getState().show(1, a.id); equal(contextScope(), "viewer");
  useWindowStore.getState().setTreeFocused(true); equal(contextScope(), "tree");
  useWindowStore.getState().select(1); useWindowStore.getState().show(1, "log"); equal(contextScope(), "log");
});

test("describe-key reports a command without executing it", () => {
  startDescribeKey(); assert(isDescribingKey());
  describeNextKey(event("x", { ctrlKey: true }), "global", bindings, () => "switch-buffer");
  assert(isDescribingKey());
  describeNextKey(event("b"), "global", bindings, () => "switch-buffer");
  equal(isDescribingKey(), false); equal(useUIStore.getState().keyEcho, null);
  equal(useUIStore.getState().flash, "C-x b runs switch-buffer: switch buffer");
});

test("pending prefixes appear in the echo area and disappear on cancellation", async () => {
  feedKey("global", "C-x", bindings);
  await waitFor(() => useUIStore.getState().keyEcho === "C-x-");
  feedKey("global", "C-g", bindings); equal(useUIStore.getState().keyEcho, null);
});

test("viewer shortcuts defer to Vim insert mode and work again after Ctrl-[", () => {
  repoFixture(); const a = openFile(); useWindowStore.getState().show(1, a.id);
  const parent = document.body.appendChild(document.createElement("div")); parent.className = "keyboard-fixture";
  view = new EditorView({ parent, state: EditorState.create({ doc: "one\ntwo", extensions: [viewerKeymap, vimEscapeKeymap, vim()] }) });
  registerFileView(1, a.id, view); unregister = () => registerFileView(1, a.id, null);
  const cm = getCM(view); assert(cm); Vim.handleKey(cm, "i", "user"); assert(inVimInsertMode(view));
  view.contentDOM.dispatchEvent(event("s", { ctrlKey: true })); equal(useMinibufferStore.getState().request, null);
  view.contentDOM.dispatchEvent(event("[", { ctrlKey: true })); equal(inVimInsertMode(view), false);
  view.contentDOM.dispatchEvent(event("s", { ctrlKey: true }));
  equal(useMinibufferStore.getState().request?.kind, "swiper");
});

test("viewer ; and , repeat ]c / [c across j/k, hand back to Vim f/t even on same char, and keep modals isolated", () => {
  defineNavVim();
  const changed = file({
    path: "a.ts",
    hunks: [
      hunk({ id: "h1", header: "@@ -1,1 +1,1 @@", oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [line("added", null, 2, "x")] }),
      hunk({ id: "h2", header: "@@ -4,1 +4,1 @@", oldStart: 4, oldLines: 1, newStart: 4, newLines: 1, lines: [line("added", null, 5, "y")] }),
      hunk({ id: "h3", header: "@@ -7,1 +7,1 @@", oldStart: 7, oldLines: 1, newStart: 7, newLines: 1, lines: [line("added", null, 8, "z")] }),
    ],
  });
  repoFixture(undefined, summary(undefined, [changed]));
  const a = openFile("a.ts"); useWindowStore.getState().show(1, a.id);
  const doc = [
    "a:b:c:d",
    "change one",
    "context",
    "context",
    "change two",
    "context",
    "context",
    "change three",
  ].join("\n");
  const parent = document.body.appendChild(document.createElement("div")); parent.className = "keyboard-fixture";
  view = new EditorView({ parent, state: EditorState.create({ doc, extensions: [viewerKeymap, vimEscapeKeymap, vim()] }) });
  registerFileView(1, a.id, view); unregister = () => registerFileView(1, a.id, null);
  const cm = getCM(view); assert(cm);

  // Before any bracket jump, f: and ; / , work as native Vim character search.
  Vim.handleKey(cm, "f", "user");
  assert(cm.state.vim?.expectLiteralNext, "f should keep Vim expectLiteralNext for f:");
  Vim.handleKey(cm, ":", "user");
  equal(projectCursor(), { line: 1, col: 1 });
  Vim.handleKey(cm, ";", "user"); equal(projectCursor(), { line: 1, col: 3 });
  Vim.handleKey(cm, ",", "user"); equal(projectCursor(), { line: 1, col: 1 });

  // ]c takes over ; / , — and persists across j / k movement and counts.
  Vim.handleKey(cm, "]", "user"); Vim.handleKey(cm, "c", "user"); equal(projectCursor()?.line, 2);
  Vim.handleKey(cm, "j", "user"); equal(projectCursor()?.line, 3);
  Vim.handleKey(cm, ";", "user"); equal(projectCursor()?.line, 5);
  Vim.handleKey(cm, ";", "user"); equal(projectCursor()?.line, 8);
  Vim.handleKey(cm, "2", "user"); Vim.handleKey(cm, ",", "user"); equal(projectCursor()?.line, 2);

  // A modal editor's f/t and ;/, stay pure Vim and never clobber the viewer's bracket repeat.
  const modalParent = document.body.appendChild(document.createElement("div")); modalParent.className = "keyboard-fixture";
  extraView = new EditorView({ parent: modalParent, state: EditorState.create({ doc: "p:q:r", extensions: [vim()] }) });
  const modalCm = getCM(extraView); assert(modalCm);
  useUIStore.getState().beginModal();
  Vim.handleKey(modalCm, "f", "user"); Vim.handleKey(modalCm, ":", "user");
  equal(extraView.state.selection.main.head, 1);
  Vim.handleKey(modalCm, ";", "user"); equal(extraView.state.selection.main.head, 3);
  useUIStore.getState().endModal();
  // Back in the viewer, ; still repeats ]c.
  Vim.handleKey(cm, ";", "user"); equal(projectCursor()?.line, 5);

  // Running f: again in the viewer (same character as before!) hands ; / , back to Vim.
  Vim.handleKey(cm, "g", "user"); Vim.handleKey(cm, "g", "user");
  Vim.handleKey(cm, "f", "user"); Vim.handleKey(cm, ":", "user"); equal(projectCursor(), { line: 1, col: 1 });
  Vim.handleKey(cm, ";", "user"); equal(projectCursor(), { line: 1, col: 3 });
  Vim.handleKey(cm, ",", "user"); equal(projectCursor(), { line: 1, col: 1 });
});

test("viewer and tree ; / , repeat ]u across files, and tree keeps its own repeat after viewer ]c", async () => {
  defineNavVim();
  const a = file({ path: "a.ts" });
  const b = file({ path: "b.ts" });
  const c = file({ path: "c.ts" });
  repoFixture(undefined, summary(undefined, [a, b, c]));
  mock("read_file", ({ path }) => `// ${path as string}\nchanged line\nend`);
  const opened = openFile("a.ts"); useWindowStore.getState().show(1, opened.id);
  const parent = document.body.appendChild(document.createElement("div")); parent.className = "keyboard-fixture";
  view = new EditorView({ parent, state: EditorState.create({ doc: "// a.ts\nchanged line\nend", extensions: [viewerKeymap, vimEscapeKeymap, vim()] }) });
  registerFileView(1, opened.id, view); unregister = () => registerFileView(1, opened.id, null);
  const cm = getCM(view); assert(cm);

  const syncView = () => {
    const shown = useWindowStore.getState().shown[1];
    if (typeof shown === "string" && shown.startsWith("file:")) {
      registerFileView(1, shown as `file:${number}`, view);
      unregister = () => registerFileView(1, shown as `file:${number}`, null);
    }
  };
  const currentPath = () => useFilesStore.getState().buffers.find(f => f.id === useWindowStore.getState().shown[1])?.path;

  // ]u in viewer, then ; / , steps through unreviewed files.
  Vim.handleKey(cm, "]", "user"); Vim.handleKey(cm, "u", "user");
  await waitFor(() => currentPath() === "b.ts"); syncView();
  Vim.handleKey(cm, ";", "user");
  await waitFor(() => currentPath() === "c.ts"); syncView();
  Vim.handleKey(cm, ",", "user");
  await waitFor(() => currentPath() === "b.ts"); syncView();

  // ]c in viewer switches viewer repeat to change, while the tree still remembers ]u.
  Vim.handleKey(cm, "]", "user"); Vim.handleKey(cm, "c", "user");
  const treeEl = document.body.appendChild(document.createElement("div")); treeEl.className = "keyboard-fixture";
  useWindowStore.getState().setTreeFocused(true);
  useProjectStore.getState().setTreeCursor("a.ts");
  treeRoot = createRoot(treeEl); treeRoot.render(createElement(ProjectTree, { hidden: false }));
  await waitFor(() => treeEl.querySelector(".project-tree"));
  const treeDiv = treeEl.querySelector<HTMLElement>(".project-tree")!;
  treeDiv.dispatchEvent(event(";"));
  await waitFor(() => useProjectStore.getState().treeCursor === "b.ts");
  treeDiv.dispatchEvent(event(";"));
  await waitFor(() => useProjectStore.getState().treeCursor === "c.ts");
  treeDiv.dispatchEvent(event(","));
  await waitFor(() => useProjectStore.getState().treeCursor === "b.ts");
});

void run();
