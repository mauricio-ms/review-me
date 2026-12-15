import { afterEach, assert, beforeEach, equal, mock, run, test, waitFor } from "./support";
import { file, openFile, OID, repoFixture, resetState, summary, tags } from "./fixtures";
import { createRoot, type Root } from "react-dom/client";
import AppShell from "../src/components/AppShell";
import { display, focusTree, otherWindowFor, showProject, splitWindow } from "../src/lib/windows";
import { showDiff } from "../src/lib/buffers";
import { useMinibufferStore } from "../src/state/minibuffer";
import { useRepoStore } from "../src/state/repo";
import { useUIStore } from "../src/state/ui";
import { inProjectMode, useWindowStore } from "../src/state/windows";

// The keyboard must always be somewhere a key works: the buffer the selected window shows,
// or the file tree while it is on screen. These are the ways it used to end up on <body>,
// where only a click got it back.

const ws = () => useWindowStore.getState();
const LIBRARY = { recent: [], discovered: [], searchPaths: [], lastScannedAt: null };
let root: Root | null = null;
let parent: HTMLElement | null = null;

beforeEach(() => {
  resetState();
  repoFixture({ kind: "worktree" }, summary(undefined, [file({ path: "src/a.ts" }), file({ path: "b.ts" })]));
  mock("read_file", () => "one\ntwo\nthree");
  mock("symbol_occurrences", () => null);
  mock("list_repo_dir", ({ path }) => ({ path, entries: [] }));
  mock("list_commits", () => ({ range: { kind: "all" }, commits: [{ oid: OID, shortOid: OID.slice(0, 7),
    summary: "A change", authorName: "Ada", timestamp: 1, parentCount: 1, isMerge: false, isHead: true, refs: [] }] }));
  mock("commit_reviews", () => []);
  mock("log_coverage", () => ({ total: 1, reviewed: 0, flagged: 0, ignored: 0 }));
  mock("load_tags", () => tags());
  mock("list_project_library", () => LIBRARY);
});
afterEach(() => { root?.unmount(); root = null; parent?.remove(); parent = null; resetState(); });

async function mount() {
  parent = document.body.appendChild(document.createElement("div"));
  parent.className = "fixture";
  root = createRoot(parent);
  root.render(<AppShell />);
  await waitFor(() => document.querySelector(".app-shell"));
}
function key(chord: string) {
  const [, ctrl, alt, name] = /^(C-)?(M-)?(.+)$/.exec(chord)!;
  const named: Record<string, string> = { RET: "Enter", "<left>": "ArrowLeft" };
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", {
    key: named[name] ?? name, ctrlKey: !!ctrl, altKey: !!alt, bubbles: true, cancelable: true,
  }));
}
function type(value: string) {
  const input = document.activeElement;
  assert(input instanceof HTMLInputElement, `typing into ${input?.tagName}`);
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}
const has = (selector: string) => () => !!document.activeElement?.closest(selector);
const where = () => {
  const a = document.activeElement;
  return a === document.body ? "<body>" : `${a?.tagName}.${a?.className}`;
};
async function keyboardIn(selector: string) {
  try {
    await waitFor(has(selector));
  } catch {
    throw new Error(`the keyboard should be in ${selector}, but is on ${where()}`);
  }
}
/** `M-x name RET`: run a command from the minibuffer. */
async function mx(name: string) {
  key("M-x"); await waitFor(() => document.activeElement?.id === "minibuffer-input");
  type(name); key("RET");
  await waitFor(() => !useMinibufferStore.getState().request && useUIStore.getState().modalDepth === 0);
}

test("the diff takes the keyboard back after an M-x command that had nothing to do", async () => {
  await mount(); await keyboardIn(".diff-buffer");
  await mx("back");
  equal(useUIStore.getState().flash, "Nowhere further back");
  await keyboardIn(".diff-buffer");
  await mx("kill-buffer");
  await keyboardIn(".diff-buffer");
});

test("the log and help take the keyboard back after an M-x command that had nothing to do", async () => {
  ws().show(1, "log");
  await mount(); await keyboardIn(".log-buffer");
  await mx("other-window");
  equal(useUIStore.getState().flash, "No other window");
  await keyboardIn(".log-buffer");
  ws().show(1, "help");
  await keyboardIn(".help-buffer");
  await mx("back");
  await keyboardIn(".help-buffer");
});

test("the tree takes the keyboard back after an M-x command that had nothing to do", async () => {
  await mount();
  showProject(); await keyboardIn(".project-tree");
  await mx("back");
  await keyboardIn(".project-tree");
});

test("a minibuffer closed by anything but a command still hands the keyboard back", async () => {
  await mount(); await keyboardIn(".diff-buffer");
  useMinibufferStore.getState().open({ kind: "command" });
  await waitFor(() => document.activeElement?.id === "minibuffer-input");
  useMinibufferStore.getState().close();
  await keyboardIn(".diff-buffer");
});

test("the start screen takes the keyboard back when the minibuffer closes", async () => {
  useRepoStore.getState().closeRepo();
  await mount(); await keyboardIn(".startup-dashboard");
  useMinibufferStore.getState().open({ kind: "command" });
  await waitFor(() => document.activeElement?.id === "minibuffer-input");
  useMinibufferStore.getState().close();
  await keyboardIn(".startup-dashboard");
});

test("C-x 0 from the tree leaves the keyboard with the window that remains", async () => {
  await mount();
  const log = ws().split(1, "row", "log");
  display(openFile("src/a.ts").id, 1); focusTree();
  assert(inProjectMode(ws())); await keyboardIn(".project-tree");
  // C-x 0 closes the window the tree opens files in: here the main one, which ends
  // project mode and hides the tree.
  key("C-x"); key("0");
  await waitFor(() => !ws().shown[1]);
  equal(ws().selected, log); equal(ws().treeFocused, false);
  await keyboardIn(".log-buffer");
});

test("C-x <left> in a window beside the diff keeps the keyboard in that window", async () => {
  await mount();
  showProject(); showDiff();
  const a = openFile("src/a.ts");
  const side = display(a.id, otherWindowFor(a.id, 1));
  await keyboardIn(`[data-window="${side}"] .cm-editor`);
  key("C-x"); key("<left>");
  await waitFor(() => ws().shown[side] !== a.id);
  assert(ws().shown[side] !== "project", "no file open belongs to the main window");
  equal(ws().treeFocused, false);
  await keyboardIn(`[data-window="${side}"]`);
});

test("a split never strands the keyboard in a window showing no file", async () => {
  await mount();
  showProject(); showDiff();
  splitWindow("row");
  const side = Object.keys(ws().shown).map(Number).find((w) => w !== 1)!;
  assert(ws().shown[side] !== "project", "no file open belongs to the main window");
  key("C-x"); key("o");
  await waitFor(() => ws().selected === side);
  equal(ws().treeFocused, false);
  await keyboardIn(`[data-window="${side}"]`);
});

test("no file open in a window without the tree beside it keeps the keyboard there", async () => {
  // Only the main window has the tree beside it; a window beside the diff showing no file
  // (as a picker's temporary preview window does) holds the keyboard itself.
  const side = ws().split(1, "row", "project"); ws().select(side);
  await mount();
  await keyboardIn(`[data-window="${side}"] .project-viewer`);
  equal(ws().treeFocused, false);
  await mx("back");
  await keyboardIn(`[data-window="${side}"] .project-viewer`);
});

void run();
