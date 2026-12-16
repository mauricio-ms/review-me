import { afterEach, assert, beforeEach, calls, deferred, equal, mock, run, test, waitFor } from "./support";
import { commit, commitSpec, file, OID, PARENT, repoFixture, resetState, summary, tags } from "./fixtures";
import { createRoot, type Root } from "react-dom/client";
import AppShell from "../src/components/AppShell";
import { fitScale, formatBytes, isImagePath, isSvgPath, pictureChange, rasterImageMime } from "../src/lib/images";
import { gotoChangedFile } from "../src/lib/project-diff";
import { openFileFromDiff, reconcileFileBuffers, visitFile } from "../src/lib/project";
import { activeView } from "../src/lib/project-view";
import { useFilesStore } from "../src/state/files";
import { useRepoStore } from "../src/state/repo";
import { useUIStore } from "../src/state/ui";
import { useWindowStore } from "../src/state/windows";
import type { ChangedFile, Comparison } from "../src/types/diff";
import type { ProjectSource } from "../src/types/repo";

let root: Root | null = null;
let parent: HTMLElement | null = null;
const NEXT = "c".repeat(40);
const at = (oid: string): ProjectSource => ({ kind: "commit", oid });
const image = (patch: Partial<ChangedFile>) =>
  file({ binary: true, hunks: [], addedLines: 0, removedLines: 0, ...patch });
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5"><rect width="10" height="5" fill="red"/></svg>';

/** A real PNG of `w`×`h` pixels, as `read_image` sends it. */
async function png(w: number, h: number): Promise<ArrayBuffer> {
  const canvas = document.createElement("canvas");
  canvas.width = w; canvas.height = h;
  canvas.getContext("2d")!.fillRect(0, 0, 1, 1);
  const blob = await new Promise<Blob>((resolve) => canvas.toBlob((b) => resolve(b!), "image/png"));
  return blob.arrayBuffer();
}

/** Pictures by revision and path; a missing one is a read error. */
let pictures: Record<string, ArrayBuffer | Promise<ArrayBuffer>> = {};
const picture = (source: ProjectSource, path: string) =>
  `${source.kind === "commit" ? source.oid : "worktree"}:${path}`;
const imageReads = () => calls.filter((c) => c.command === "read_image").map((c) =>
  picture(c.args.source as ProjectSource, c.args.path as string));

beforeEach(() => {
  resetState(); pictures = {};
  mock("read_image", ({ source, path }) => {
    const found = pictures[picture(source as ProjectSource, path as string)];
    if (!found) throw new Error(`${path as string} is not in this revision`);
    return found;
  });
  mock("read_file", ({ path }) => (path === "icon.svg" ? SVG : "one\ntwo"));
  mock("symbol_occurrences", () => null);
  mock("list_repo_dir", ({ path }) => ({ path, entries: [] }));
  mock("list_recent_repos", () => []);
  mock("list_project_library", () => ({ recent: [], discovered: [], searchPaths: [], lastScannedAt: null }));
  mock("list_commits", () => ({ range: { kind: "all" }, commits: [] }));
  mock("log_coverage", () => ({ total: 0, reviewed: 0, flagged: 0, ignored: 0 }));
  mock("commit_reviews", () => []);
});
afterEach(async () => {
  root?.unmount(); root = null; parent?.remove(); parent = null;
  resetState();
  await new Promise((resolve) => setTimeout(resolve, 0));
});

async function mount() {
  parent = document.body.appendChild(document.createElement("div")); parent.className = "fixture";
  root = createRoot(parent); root.render(<AppShell />);
  await waitFor(() => document.querySelector(".app-shell"));
}
function key(key: string, mods: KeyboardEventInit = {}) {
  assert(document.activeElement instanceof HTMLElement, "No keyboard target");
  document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...mods }));
}
const panes = () => [...document.querySelectorAll<HTMLElement>(".image-pane")];
const caption = (pane: HTMLElement) => pane.querySelector(".image-caption")?.textContent ?? "";
const dims = () => panes().map((pane) => pane.querySelector(".image-dims")?.textContent ?? null);
const header = () => document.querySelector(".project-viewer-change")?.textContent ?? null;
const shown = () => {
  const ws = useWindowStore.getState();
  const key = ws.shown[ws.selected];
  return useFilesStore.getState().buffers.find((b) => b.id === key)?.path ?? key;
};
/** A commit comparison changing `files`, with `a.ts` beside them. */
function reviewing(files: ChangedFile[]) {
  repoFixture(commitSpec(), summary(commit(), [...files, file()]));
}

test("image paths are recognised by extension, and fitted by whole multiples", () => {
  equal(["a.PNG", "b.jpeg", "c.jpg", "d.gif", "e.webp", "f.avif", "g.bmp", "h.ico", "i.apng"].map(rasterImageMime),
    ["image/png", "image/jpeg", "image/jpeg", "image/gif", "image/webp", "image/avif", "image/bmp", "image/x-icon", "image/apng"]);
  equal(["x.svg", "x.ts", "png", ".png", "dir.png/readme", "x.tiff"].map(isImagePath), [true, false, false, false, false, false]);
  equal([isSvgPath("icons/logo.SVG"), rasterImageMime("icons/logo.svg")], [true, null]);
  // Enlarged by whole multiples, unless it's a vector; shrunk exactly; never divided by zero.
  equal([fitScale(16, 16, 100, 70, false), fitScale(16, 16, 100, 70, true), fitScale(400, 100, 200, 300, false),
    fitScale(0, 10, 100, 100, false), fitScale(10, 10, 0, 100, false)], [4, 4.375, 0.5, 1, 1]);
  equal([formatBytes(0), formatBytes(1023), formatBytes(1536), formatBytes(20 * 1024), formatBytes(3.5 * 1024 * 1024)],
    ["0 B", "1023 B", "1.5 KiB", "20 KiB", "3.5 MiB"]);
});

test("a picture's change knows where the image was before it", () => {
  const diff = summary(commit(), [image({ path: "new.png", status: "added" }), image({ path: "mod.png" }),
    image({ path: "moved.png", oldPath: "old.png", status: "renamed" }), image({ path: "gone.png", status: "deleted" })]);
  const before = (source: ProjectSource, path: string) => {
    const change = pictureChange(diff, source, path);
    return change && [change.file.status, change.before?.path ?? null, change.before?.choice.source ?? null];
  };
  equal(before(at(OID), "new.png"), ["added", null, null]);
  equal(before(at(OID), "mod.png"), ["modified", "mod.png", at(PARENT)]);
  equal(before(at(OID), "moved.png"), ["renamed", "old.png", at(PARENT)]);
  // A deletion is read on the old side, as it was; nowhere else is it a change.
  equal(before(at(PARENT), "gone.png"), ["deleted", null, null]);
  equal([before(at(OID), "gone.png"), before(at(PARENT), "mod.png"), before(at(NEXT), "mod.png"),
    before(at(OID), "unchanged.png"), pictureChange(null, at(OID), "mod.png")], [null, null, null, null, null]);
  // A root commit has no old side: nothing was there before.
  const root = summary(commit({ parentOid: null }), [image({ path: "mod.png" })]);
  equal(pictureChange(root, at(OID), "mod.png")?.before, null);
});

test("a raster image opens as its picture, read as bytes at the buffer's revision", async () => {
  reviewing([image({ path: "img/new.png", status: "added" })]);
  pictures[picture(at(OID), "img/new.png")] = await png(3, 2);
  await mount();
  openFileFromDiff("img/new.png", "new");
  await waitFor(() => dims()[0] === "3 × 2 px", "the picture did not load");
  equal(calls.find((c) => c.command === "read_image")?.args, { repo: "/fixture", source: at(OID), path: "img/new.png" });
  equal(calls.filter((c) => c.command === "read_file").length, 0);
  assert(!document.querySelector(".window .cm-editor"), "an image must not open in the editor");
  equal(header(), "added");
  assert(document.activeElement?.classList.contains("image-view"), "the picture should take the keyboard");
  // A small image is enlarged by a whole multiple, its pixels kept square — once its pane
  // has been measured, which may come a frame after the picture loads.
  const img = document.querySelector<HTMLImageElement>(".image-view img")!;
  await waitFor(() => img.style.imageRendering === "pixelated", "the picture was not fitted to its pane");
  const scale = parseFloat(img.style.width) / 3;
  assert(Number.isInteger(scale) && scale > 1, `expected a whole enlargement, got ${scale}`);
  equal([img.style.height, img.style.imageRendering], [`${2 * scale}px`, "pixelated"]);
  assert(caption(panes()[0]).includes(`${scale * 100}%`));
  equal(panes().length, 1);
});

test("a changed image shows the picture before the change beside it", async () => {
  reviewing([image({ path: "img/logo.png" }), image({ path: "img/moved.png", oldPath: "img/old.png", status: "renamed" })]);
  pictures[picture(at(PARENT), "img/logo.png")] = await png(2, 2);
  pictures[picture(at(OID), "img/logo.png")] = await png(4, 2);
  pictures[picture(at(PARENT), "img/old.png")] = await png(5, 5);
  pictures[picture(at(OID), "img/moved.png")] = await png(6, 6);
  await mount();
  openFileFromDiff("img/logo.png", "new");
  await waitFor(() => dims().join() === "2 × 2 px,4 × 2 px", "both pictures did not load");
  equal(panes().map((pane) => pane.querySelector(".image-label")?.textContent), ["before", "after"]);
  equal(panes().map((pane) => pane.querySelector(".image-rev")?.textContent),
    ["@ aaaaaaa (parent of bbbbbbb)", "@ bbbbbbb"]);
  equal(header(), "modified");
  // One scale for both, so the picture that grew looks bigger.
  const scales = () => [...document.querySelectorAll<HTMLImageElement>(".image-view img")]
    .map((img) => parseFloat(img.style.width) / img.naturalWidth);
  await waitFor(() => { const [a, b] = scales(); return a > 1 && a === b; }, `before and after should share a scale, got ${scales()}`);
  assert(caption(panes()[0]).includes(`${scales()[0] * 100}%`) && caption(panes()[1]).includes(`${scales()[0] * 100}%`));

  openFileFromDiff("img/moved.png", "new");
  await waitFor(() => dims().join() === "5 × 5 px,6 × 6 px", "the renamed picture's old side did not load");
  equal(panes()[0].querySelector(".image-label")?.textContent, "before — img/old.png");
  equal(imageReads(), [`${OID}:img/logo.png`, `${PARENT}:img/logo.png`, `${OID}:img/moved.png`, `${PARENT}:img/old.png`]);
});

test("an image that can't be read or decoded says why, and the rest still shows", async () => {
  reviewing([image({ path: "lost.png" }), image({ path: "huge.png", status: "added" }), image({ path: "bad.png", status: "added" })]);
  pictures[picture(at(OID), "lost.png")] = await png(4, 4);
  pictures[picture(at(OID), "bad.png")] = new TextEncoder().encode("not a png").buffer as ArrayBuffer;
  mock("read_image", ({ source, path }) => {
    if (path === "huge.png") throw new Error("huge.png is over the 32 MiB limit");
    const found = pictures[picture(source as ProjectSource, path as string)];
    if (!found) throw new Error(`${path as string} is not in this revision`);
    return found;
  });
  await mount();
  openFileFromDiff("lost.png", "new");
  await waitFor(() => dims()[1] === "4 × 4 px" && panes()[0].textContent!.includes("lost.png is not in this revision"));
  equal(dims()[0], null);

  // A read that fails leaves the failure in the buffer, read as text.
  openFileFromDiff("huge.png", "new");
  await waitFor(() => document.querySelector(".window .cm-content")?.textContent?.includes("over the 32 MiB limit"));
  equal(panes().length, 0);
  equal(useFilesStore.getState().buffers.find((b) => b.path === "huge.png")?.image, undefined);

  openFileFromDiff("bad.png", "new");
  await waitFor(() => panes()[0]?.textContent?.includes("can't be shown"), "an undecodable image should say so");
  assert(!document.querySelector(".image-view img"));
});

test("a late read of the old side never replaces the one the comparison now names", async () => {
  repoFixture({ kind: "worktree" }, summary(undefined, [image({ path: "logo.png" })]));
  const stale = deferred<ArrayBuffer>();
  pictures[picture({ kind: "worktree" }, "logo.png")] = await png(4, 4);
  pictures[picture(at(PARENT), "logo.png")] = stale.promise;
  pictures[picture(at(NEXT), "logo.png")] = await png(3, 3);
  await mount();
  openFileFromDiff("logo.png", "new");
  await waitFor(() => dims()[1] === "4 × 4 px" && imageReads().includes(`${PARENT}:logo.png`));
  // HEAD moves on while the old side is still being read.
  const moved: Comparison = { kind: "worktree", head: "ccccccc", branch: "main", headOid: NEXT };
  useRepoStore.getState().applyComparison({ kind: "worktree" }, summary(moved, [image({ path: "logo.png" })]));
  await waitFor(() => dims()[0] === "3 × 3 px", "the new old side did not load");
  stale.resolve(await png(9, 9));
  await new Promise((resolve) => setTimeout(resolve, 50));
  equal(dims(), ["3 × 3 px", "4 × 4 px"]);
  equal(panes()[0].querySelector(".image-rev")?.textContent, "@ HEAD@ccccccc");
});

test("a working-tree image is read again on refresh, and a failed re-read says why", async () => {
  repoFixture({ kind: "worktree" }, summary(undefined, [image({ path: "shot.png", status: "added" })]));
  pictures[picture({ kind: "worktree" }, "shot.png")] = await png(4, 4);
  await mount();
  openFileFromDiff("shot.png", "new");
  await waitFor(() => dims()[0] === "4 × 4 px");
  const comparison = useRepoStore.getState().diff!.comparison;
  pictures[picture({ kind: "worktree" }, "shot.png")] = await png(8, 4);
  reconcileFileBuffers(comparison, comparison, true);
  await waitFor(() => dims()[0] === "8 × 4 px", "the refreshed picture did not show");
  delete pictures[picture({ kind: "worktree" }, "shot.png")];
  reconcileFileBuffers(comparison, comparison, true);
  await waitFor(() => document.querySelector(".window .cm-content")?.textContent?.includes("failed to read shot.png"));
  equal(useFilesStore.getState().buffers[0].image, undefined);
});

test("in a picture, the review keys take the whole file and the line keys say there are none", async () => {
  reviewing([image({ path: "img/logo.png" }), image({ path: "data.bin" })]);
  pictures[picture(at(PARENT), "img/logo.png")] = await png(2, 2);
  pictures[picture(at(OID), "img/logo.png")] = await png(2, 2);
  const saved = tags();
  mock("add_reviewed_tag", () => structuredClone(saved));
  mock("add_flag_tag", () => structuredClone(saved));
  await mount();
  // `] f` from nowhere starts at the first changed file it can open: an image is one, other
  // binary files are not.
  gotoChangedFile(1);
  await waitFor(() => dims().length === 2 && document.activeElement?.classList.contains("image-view"));
  equal(shown(), "img/logo.png");
  const file = { repo: "/fixture", scope: { kind: "commit", oid: OID }, file: "img/logo.png", startLine: 0, endLine: 0 };

  key("r");
  await waitFor(() => calls.some((c) => c.command === "add_reviewed_tag"));
  equal(calls.find((c) => c.command === "add_reviewed_tag")?.args, { ...file, kind: "file", side: "file" });
  key("!");
  await waitFor(() => calls.some((c) => c.command === "add_flag_tag"));
  equal(calls.find((c) => c.command === "add_flag_tag")?.args, { ...file, kind: "file", side: "file", note: null, severity: null });

  key("n");
  assert(useUIStore.getState().flash?.includes("no lines"), `unexpected echo: ${useUIStore.getState().flash}`);
  // A half-typed sequence is the shared one: C-g quits it.
  key("]"); key("g", { ctrlKey: true });
  equal(useUIStore.getState().flash, "Quit");
  key("]"); key("f");
  await waitFor(() => shown() === "a.ts" && activeView() != null, "] f should open the next changed file");
  equal(calls.filter((c) => c.command === "read_image" && c.args.path === "data.bin").length, 0);

  gotoChangedFile(-1);
  await waitFor(() => shown() === "img/logo.png" && document.activeElement?.classList.contains("image-view"));
  key(";");
  await waitFor(() => shown() === "a.ts" && activeView() != null, "; should repeat ] f from an image");
  gotoChangedFile(-1);
  await waitFor(() => shown() === "img/logo.png" && document.activeElement?.classList.contains("image-view"));
  key("q");
  await waitFor(() => useWindowStore.getState().shown[useWindowStore.getState().selected] === "diff");
});

test("an SVG shows as its picture, and C-c C-c switches to its source and back", async () => {
  reviewing([]);
  await mount();
  visitFile("icon.svg", { source: at(OID), label: null });
  await waitFor(() => dims()[0] === "10 × 5 px", "the SVG did not render");
  const img = document.querySelector<HTMLImageElement>(".image-view img")!;
  assert(img.src.startsWith("data:image/svg+xml"), "an SVG is drawn from its own text");
  equal(img.style.imageRendering, "auto");
  equal(calls.filter((c) => c.command === "read_image").length, 0);
  assert(caption(panes()[0]).includes(`${new TextEncoder().encode(SVG).length} B`));

  key("c", { ctrlKey: true }); key("c", { ctrlKey: true });
  await waitFor(() => activeView()?.hasFocus, "the source should open in the editor, with the keyboard");
  equal(activeView()!.state.doc.toString(), SVG);
  assert(!document.querySelector(".image-view"));

  key("c", { ctrlKey: true }); key("c", { ctrlKey: true });
  await waitFor(() => document.activeElement?.classList.contains("image-view"), "C-c C-c should show the picture again");
  equal(activeView(), null);

  // On a file that isn't an SVG there is nothing to switch.
  visitFile("a.ts", { source: at(OID), label: null });
  await waitFor(() => activeView()?.hasFocus);
  key("c", { ctrlKey: true }); key("c", { ctrlKey: true });
  assert(useUIStore.getState().flash?.startsWith("Only an SVG"), `unexpected echo: ${useUIStore.getState().flash}`);
  assert(!document.querySelector(".image-view"));
});

void run();
