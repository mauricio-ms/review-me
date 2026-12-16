import { createRoot, type Root } from "react-dom/client";

import AppShell from "../src/components/AppShell";
import { bufferNames } from "../src/lib/buffers";
import { visitCounterpart } from "../src/lib/counterpart";
import { goBack } from "../src/lib/history";
import { reconcileFileBuffers, revealFile } from "../src/lib/project";
import {
  flagHere,
  projectFileNoteTarget,
  resolveHere,
  reviewHere,
  unmarkHere,
  viewerNoteTarget,
} from "../src/lib/project-review";
import { activeView } from "../src/lib/project-view";
import { findUsages, gotoDefinitionAt } from "../src/lib/xref";
import { useFilesStore } from "../src/state/files";
import { useProjectStore } from "../src/state/project";
import { useRepoStore } from "../src/state/repo";
import { useTagsStore } from "../src/state/tags";
import { useUIStore } from "../src/state/ui";
import { useWindowStore } from "../src/state/windows";
import { useXrefStore } from "../src/state/xref";
import { sameSource, type ProjectSource } from "../src/types/repo";
import type { XrefResult } from "../src/types/xref";
import { commit, openFile, repoFixture, resetState, summary, tag } from "./fixtures";
import { afterEach, assert, beforeEach, calls, equal, mock, run, test, waitFor } from "./support";

let root: Root | null = null;
let parent: HTMLElement | null = null;

const COMMIT_OID = "b".repeat(40);
const DEP_SOURCE: ProjectSource = {
  kind: "external",
  root: { kind: "dir", path: "/fixture/node_modules/zustand" },
  origin: { kind: "worktree" },
};
const DEP_LABEL = "dep: zustand@5.0.0";
const DEP_COMMIT_SOURCE: ProjectSource = {
  kind: "external",
  root: { kind: "dir", path: "/fixture/node_modules/zustand" },
  origin: { kind: "commit", oid: COMMIT_OID },
};

function mount() {
  parent = document.body.appendChild(document.createElement("div"));
  root = createRoot(parent);
  root.render(<AppShell />);
}

function key(k: string, init: KeyboardEventInit = {}) {
  (document.activeElement ?? document.body).dispatchEvent(
    new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init }),
  );
}

beforeEach(() => {
  resetState();
  useXrefStore.getState().close();
  repoFixture();
  useProjectStore.setState({ treeHidden: true });
  mock("list_repo_dir", ({ path }) => ({ path, entries: [] }));
  mock("list_recent_repos", () => []);
  mock("list_project_library", () => ({
    recent: [],
    discovered: [],
    searchPaths: [],
    lastScannedAt: null,
  }));
  mock("symbol_occurrences", () => null);
});

afterEach(() => {
  root?.unmount();
  root = null;
  parent?.remove();
  parent = null;
  useXrefStore.getState().close();
  resetState();
});

test("M-. opens an external dependency buffer, keeps project source intact, and M-, jumps back", async () => {
  const origin = openFile("src/store.ts", { kind: "worktree" });
  useFilesStore.getState().update(origin.id, { content: "import { create } from 'zustand';\n" });
  useWindowStore.getState().show(1, origin.id);
  useProjectStore.setState({ source: { kind: "worktree" }, sourceLabel: null, treeCursor: "src/store.ts" });

  const depText = "export declare function create<T>(): T;\n";
  mock("symbol_at", () => ({
    name: "create",
    kind: "function",
    file: "src/store.ts",
    line: 1,
    col: 9,
  }));
  mock("find_definition", (): XrefResult[] => [
    {
      file: "index.d.ts",
      line: 1,
      col: 24,
      snippet: depText.trim(),
      kind: "definition",
      symbolKind: "function",
      confirmed: true,
      source: DEP_SOURCE,
      sourceLabel: DEP_LABEL,
    },
  ]);
  mock("read_file", ({ source, path }) => {
    assert(sameSource(source as ProjectSource, DEP_SOURCE), "reads from external source");
    equal(path, "index.d.ts");
    return depText;
  });

  mount();
  await waitFor(() => activeView()?.state.doc.toString().includes("zustand"));

  await gotoDefinitionAt(1, 9);
  await waitFor(() => document.querySelector(".project-viewer-dep")?.textContent === DEP_LABEL);
  await waitFor(() => activeView()?.state.doc.toString() === depText);

  // Project tree source & cursor must stay on the repo, never switching to the external dep.
  equal(useProjectStore.getState().source, { kind: "worktree" });
  equal(useProjectStore.getState().treeCursor, "src/store.ts");

  // Jump back restores the originating project file.
  goBack();
  await waitFor(() => activeView()?.state.doc.toString().includes("zustand"));
  equal(document.querySelector(".project-viewer-dep"), null);
});

test("XrefHost previews and opens external dependency candidates using each candidate's source", async () => {
  const origin = openFile("src/app.ts", { kind: "worktree" });
  useFilesStore.getState().update(origin.id, { content: "const x = create();\n" });
  useWindowStore.getState().show(1, origin.id);

  const depA = DEP_SOURCE;
  const depB: ProjectSource = {
    kind: "external",
    root: { kind: "dir", path: "/fixture/node_modules/other" },
    origin: { kind: "worktree" },
  };
  mock("read_preview", ({ source, path }) =>
    sameSource(source as ProjectSource, depA) ? `// A ${path}\nexport const a = 1;` : `// B ${path}\nexport const b = 2;`,
  );
  mock("read_file", ({ source, path }) =>
    sameSource(source as ProjectSource, depA) ? `// A ${path}\nexport const a = 1;` : `// B ${path}\nexport const b = 2;`,
  );

  mount();
  await waitFor(() => activeView() != null);

  useXrefStore.getState().show(
    "2 candidates for create",
    [
      {
        file: "index.d.ts",
        line: 2,
        col: 13,
        snippet: "export const a = 1;",
        kind: "definition",
        symbolKind: "function",
        confirmed: true,
        source: depA,
        sourceLabel: "dep: zustand@5.0.0",
      },
      {
        file: "index.d.ts",
        line: 2,
        col: 13,
        snippet: "export const b = 2;",
        kind: "definition",
        symbolKind: "function",
        confirmed: true,
        source: depB,
        sourceLabel: "dep: other@1.0.0",
      },
    ],
    { source: { kind: "worktree" }, label: null },
    true,
  );

  await waitFor(() => calls.some((c) => c.command === "read_preview" && sameSource(c.args.source as ProjectSource, depA)));
  key("j");
  await waitFor(() => calls.some((c) => c.command === "read_preview" && sameSource(c.args.source as ProjectSource, depB)));
  key("Enter");
  await waitFor(() => !useXrefStore.getState().open);
  await waitFor(() => activeView()?.state.doc.toString().includes("// B index.d.ts"));
});

test("external dependency buffers refuse review marks, tree reveal, references, and counterpart lookups", async () => {
  // Even if the dependency's relative path collides with a changed repo file, marks must be refused.
  const dep = openFile("a.txt", DEP_SOURCE);
  useFilesStore.getState().update(dep.id, { content: "line 1\nline 2\n", sourceLabel: DEP_LABEL });
  useWindowStore.getState().show(1, dep.id);
  useTagsStore.setState({
    flags: [tag({ file: "a.txt", startLine: 1, endLine: 1, kind: "range", side: "new" }, { id: "f1" })],
  });

  mount();
  await waitFor(() => activeView() != null);

  await reviewHere();
  equal(useUIStore.getState().flash, "External dependency files are read-only");
  await flagHere();
  equal(useUIStore.getState().flash, "External dependency files are read-only");
  await unmarkHere(false);
  equal(useUIStore.getState().flash, "External dependency files are read-only");
  await resolveHere(false);
  equal(useUIStore.getState().flash, "External dependency files are read-only");
  equal(viewerNoteTarget(), null);
  equal(projectFileNoteTarget(), null);

  revealFile();
  equal(useUIStore.getState().flash, "External dependency files aren't in the project tree");
  await findUsages();
  equal(useUIStore.getState().flash, "References are only indexed for project files");
  await visitCounterpart();
  equal(useUIStore.getState().flash, "External dependency files have no test counterpart");

  // No mutating IPC calls were issued.
  equal(
    calls.filter((c) =>
      ["add_reviewed_tag", "add_flag_tag", "unmark_range", "remove_tag", "resolve_flags", "find_references", "find_counterpart"].includes(c.command),
    ).length,
    0,
  );
});

test("bufferNames disambiguates colliding external buffers and reconcileFileBuffers tracks origin", () => {
  const b1 = openFile("index.d.ts", DEP_SOURCE);
  const b2 = openFile("index.d.ts", {
    kind: "external",
    root: { kind: "dir", path: "/fixture/node_modules/react" },
    origin: { kind: "worktree" },
  });
  useFilesStore.getState().update(b1.id, { sourceLabel: "dep: zustand@5.0.0" });
  useFilesStore.getState().update(b2.id, { sourceLabel: "dep: react@18.3.1" });

  const names = bufferNames(useFilesStore.getState().buffers);
  equal(names.get(b1.id), "index.d.ts<dep: zustand@5.0.0>");
  equal(names.get(b2.id), "index.d.ts<dep: react@18.3.1>");

  // Refreshing the same worktree comparison preserves external buffers whose origin is worktree.
  const wt = summary().comparison;
  useRepoStore.setState({ diff: summary(wt, []) });
  reconcileFileBuffers(wt, wt, true);
  equal(useFilesStore.getState().buffers.length, 2);

  // Switching to a commit comparison kills external buffers from the old worktree comparison,
  // while keeping ones whose origin is that commit.
  const cBuf = openFile("index.d.ts", DEP_COMMIT_SOURCE);
  const cc = commit({ oid: COMMIT_OID });
  reconcileFileBuffers(wt, cc, false);
  equal(
    useFilesStore.getState().buffers.map((b) => b.id),
    [cBuf.id],
  );
});

void run();
