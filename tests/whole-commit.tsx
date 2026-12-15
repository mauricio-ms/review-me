import { createRoot, type Root } from "react-dom/client";
import DiffBuffer from "../src/components/DiffBuffer";
import LogBuffer from "../src/components/LogBuffer";
import Minibuffer from "../src/components/Minibuffer";
import { reviewCommitHere } from "../src/lib/whole-commit";
import { useLogStore } from "../src/state/log";
import { useMinibufferStore } from "../src/state/minibuffer";
import { useRepoStore } from "../src/state/repo";
import { useTagsStore } from "../src/state/tags";
import { useUIStore } from "../src/state/ui";
import { useWindowStore } from "../src/state/windows";
import type { CommitInfo, WholeCommit } from "../src/types/repo";
import type { ReviewScope, TagStore } from "../src/types/tags";
import { commit, commitSpec, file, OID, repoFixture, resetState, summary, tag, tags } from "./fixtures";
import { afterEach, assert, beforeEach, calls, deferred, equal, mock, run, test, waitFor } from "./support";

// Not "b": that is the fixtures' OID, the commit a diff reviews.
const commits: CommitInfo[] = ["c", "d", "e"].map((c, i) => ({
  oid: c.repeat(40), shortOid: c.repeat(7), summary: `Commit ${i + 1}`, authorName: "Ada",
  timestamp: 1, parentCount: 1, isMerge: false, isHead: i === 0, refs: [],
}));
const [A, B] = commits.map((c) => c.oid);

let root: Root | null = null;
let parent: HTMLDivElement | null = null;
/** The backend's view of each commit: its units, and how many no reviewed tag covers. */
let plans: Record<string, WholeCommit>;

beforeEach(() => {
  resetState(); repoFixture();
  plans = Object.fromEntries([...commits.map((c) => c.oid), OID].map((oid, i) =>
    [oid, { oid, total: i + 2, unreviewed: i + 2 }]));
  mock("whole_commit_plan", ({ oids }) => (oids as string[]).map((oid) => plans[oid]));
  mock("mark_commits_reviewed", ({ oids }) => {
    for (const oid of oids as string[]) plans[oid] = { ...plans[oid], unreviewed: 0 };
    return tags();
  });
  mock("commit_reviews", ({ oids }) => (oids as string[]).filter((oid) => plans[oid].unreviewed === 0)
    .map((oid) => ({ oid, flags: 0, notes: 0,
      coverage: { total: plans[oid].total, reviewed: plans[oid].total, ignored: 0, flagged: 0 } })));
  mock("log_coverage", () => ({ total: 9, reviewed: 0, ignored: 0, flagged: 0 }));
});
afterEach(() => {
  root?.unmount(); root = null; parent?.remove(); parent = null;
  resetState();
});

async function mount(buffer: "log" | "diff") {
  if (buffer === "log") useLogStore.getState().setPage("refs/heads/main", null, { kind: "all" }, commits, true);
  if (buffer === "diff") useRepoStore.getState().setExpanded(new Set(["a.ts"]));
  const windows = useWindowStore.getState(); windows.show(windows.selected, buffer);
  parent = document.body.appendChild(document.createElement("div")); parent.className = "fixture";
  root = createRoot(parent);
  root.render(<>{buffer === "log" ? <LogBuffer /> : <DiffBuffer />}<Minibuffer /></>);
  await waitFor(() => document.querySelector(`.${buffer}-buffer`));
  document.querySelector<HTMLElement>(`.${buffer}-buffer`)!.focus();
}
/** A key to whatever has the keyboard; an open question's input takes it, as in the app. */
async function key(key: string, init: KeyboardEventInit = {}) {
  document.querySelector<HTMLInputElement>("#minibuffer-input")?.focus();
  assert(document.activeElement instanceof HTMLElement, "No keyboard target");
  document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  await new Promise((resolve) => setTimeout(resolve, 0));
}
const prompt = () => {
  const request = useMinibufferStore.getState().request;
  return request?.kind === "confirm" ? request.prompt : null;
};
const asked = (question: string) => waitFor(() => prompt() === question, `Expected "${question}", got "${prompt()}"`);
const flashed = (message: string) =>
  waitFor(() => useUIStore.getState().flash === message, `Expected "${message}", got "${useUIStore.getState().flash}"`);
const marks = () => calls.filter((c) => c.command === "mark_commits_reviewed").map((c) => c.args);
const unmarks = () => calls.filter((c) => c.command === "unmark_commits").map((c) => c.args);
const selection = () => document.querySelectorAll(".log-row.is-visual-sel").length;
const logHasKeyboard = () => document.activeElement?.classList.contains("log-buffer");

test("r in the log asks how much it marks; n changes nothing, y marks the commit", async () => {
  await mount("log");
  await key("r");
  await asked("Mark all 2 changes in commit ccccccc reviewed?");
  equal(calls.find((c) => c.command === "whole_commit_plan")?.args, { repo: "/fixture", oids: [A] });
  await key("n");
  equal(prompt(), null); equal(marks(), []);
  await waitFor(logHasKeyboard, "the log did not get the keyboard back");

  await key("r"); await asked("Mark all 2 changes in commit ccccccc reviewed?");
  await key("y");
  await flashed("Marked commit ccccccc reviewed");
  equal(marks(), [{ repo: "/fixture", scope: { kind: "worktree" }, oids: [A] }]);
  await waitFor(() => document.querySelector(".log-row .mark-reviewed"), "the commit's row is not ✓");
  assert(calls.some((c) => c.command === "log_coverage"), "the log's progress was not refreshed");
});

test("a selection is asked about and marked as one batch; n keeps it, y ends it", async () => {
  await mount("log");
  await key("v"); await key("j");
  equal(selection(), 2);
  await key("r"); await asked("Mark all 5 changes in 2 commits reviewed?");
  await key("Escape");
  equal(prompt(), null); equal(selection(), 2); equal(marks(), []);
  await key("r"); await asked("Mark all 5 changes in 2 commits reviewed?");
  await key("y");
  await flashed("Marked 2 commits reviewed");
  equal(marks().map((m) => m.oids), [[A, B]]);
  await waitFor(() => selection() === 0, "the selection outlived the marking");
});

test("a commit with nothing left to mark is not asked about, and the log keeps the keyboard", async () => {
  plans[A] = { ...plans[A], unreviewed: 0 };
  await mount("log");
  await key("r");
  await flashed("Every change in commit ccccccc is already marked reviewed");
  equal(prompt(), null); equal(marks(), []);
  assert(logHasKeyboard(), "the log lost the keyboard");
  plans[A] = { ...plans[A], total: 0 };
  await key("r");
  await flashed("Commit ccccccc has no changes to review");
  equal(prompt(), null);
});

test("failures to count or to write are reported and keep the selection", async () => {
  mock("whole_commit_plan", () => { throw new Error("unknown revision"); });
  await mount("log");
  await key("v"); await key("j"); await key("r");
  await flashed("Could not read 2 commits: unknown revision");
  equal(prompt(), null);

  mock("whole_commit_plan", ({ oids }) => (oids as string[]).map((oid) => plans[oid]));
  mock("mark_commits_reviewed", () => { throw new Error("disk full"); });
  await key("r"); await asked("Mark all 5 changes in 2 commits reviewed?");
  await key("y");
  await flashed("Could not mark 2 commits reviewed: disk full");
  equal(selection(), 2);
});

test("r on the commit's row in its diff marks the whole commit, which then reads reviewed", async () => {
  repoFixture(commitSpec(), summary(commit(), [file()]));
  plans[OID] = { oid: OID, total: 1, unreviewed: 1 };
  mock("mark_commits_reviewed", ({ scope }) => tags({ reviewed: [tag({ scope: scope as ReviewScope })] }));
  await mount("diff");
  await key("g"); await key("g");
  assert(document.querySelector(".diff-commit-row.is-selected"), "the cursor is not on the commit's row");
  await key("r");
  await asked("Mark the 1 change in commit bbbbbbb reviewed?");
  await key("y");
  await waitFor(() => document.querySelector(".diff-section-header.section-reviewed"), "no Reviewed section");
  assert(!document.querySelector(".diff-section-header.section-toReview"), "a change is still to review");
  equal(marks(), [{ repo: "/fixture", scope: { kind: "commit", oid: OID }, oids: [OID] }]);
});

test("r on a file row of a commit still reviews just that file", async () => {
  repoFixture(commitSpec(), summary(commit(), [file()]));
  mock("add_reviewed_tag", () => tags());
  await mount("diff");
  document.querySelector<HTMLElement>(".diff-file-row")!.click();
  await waitFor(() => document.querySelector(".diff-file-row.is-selected"), "the file row was not selected");
  await key("r");
  await waitFor(() => calls.some((c) => c.command === "add_reviewed_tag"));
  equal(prompt(), null);
  assert(!calls.some((c) => c.command === "whole_commit_plan"), "a file row reviewed the whole commit");
});

test("a question answered after the comparison changed marks nothing", async () => {
  repoFixture(commitSpec(), summary(commit(), [file()]));
  await mount("diff");
  await key("r"); await asked("Mark all 5 changes in commit bbbbbbb reviewed?");
  repoFixture();
  await key("y");
  await new Promise((resolve) => setTimeout(resolve, 20));
  equal(marks(), []);
});

test("a mark that lands after the comparison changed leaves the new comparison's tags alone", async () => {
  repoFixture(commitSpec(), summary(commit(), [file()]));
  const reply = deferred<TagStore>();
  mock("mark_commits_reviewed", () => reply.promise);
  await mount("diff");
  await key("r"); await asked("Mark all 5 changes in commit bbbbbbb reviewed?");
  await key("y");
  await waitFor(() => marks().length === 1);
  repoFixture();
  useTagsStore.getState().setStore(tags({ flags: [tag({}, { id: "keep" })] }));
  reply.resolve(tags({ reviewed: [tag({ scope: { kind: "commit", oid: OID } })] }));
  await waitFor(() => calls.some((c) => c.command === "commit_reviews"), "the log's rows were not refreshed");
  equal(useTagsStore.getState().reviewed, []);
  equal(useTagsStore.getState().flags.map((f) => f.id), ["keep"]);
});

test("M-x review-commit takes the log's cursor there, and the commit under review elsewhere", async () => {
  await mount("log");
  await key("j");
  reviewCommitHere();
  await asked("Mark all 3 changes in commit ddddddd reviewed?");
  await key("n");
  root?.unmount(); root = null; parent?.remove(); parent = null;

  useWindowStore.getState().reset();
  await mount("diff");
  reviewCommitHere();
  await flashed("Not reviewing a commit: run it from the log, or while reviewing one");
  equal(prompt(), null);

  repoFixture(commitSpec(), summary(commit(), [file()]));
  reviewCommitHere();
  await asked("Mark all 5 changes in commit bbbbbbb reviewed?");
  equal(calls.filter((c) => c.command === "whole_commit_plan").map((c) => c.args.oids), [[B], [OID]]);
});

test("u in the log asks first, naming the notes it takes; n changes nothing, y unmarks the selection", async () => {
  mock("flags_for_commits", () => [tag({}, { id: "f1", note: "Fix this" }), tag({}, { id: "f2", note: null })]);
  mock("unmark_commits", ({ oids }) => {
    for (const oid of oids as string[]) plans[oid] = { ...plans[oid], unreviewed: plans[oid].total };
    return tags();
  });
  await mount("log");
  await key("u");
  await asked("Unmark every mark on commit ccccccc and delete the note?");
  equal(calls.find((c) => c.command === "flags_for_commits")?.args, { repo: "/fixture", oids: [A] });
  await key("n");
  equal(prompt(), null); equal(unmarks(), []);
  await waitFor(logHasKeyboard, "the log did not get the keyboard back");

  await key("v"); await key("j");
  await key("u"); await asked("Unmark every mark on 2 commits and delete the note?");
  await key("y");
  await flashed("Unmarked 2 commits");
  equal(unmarks(), [{ repo: "/fixture", scope: { kind: "worktree" }, oids: [A, B] }]);
  await waitFor(() => selection() === 0, "the selection outlived the unmarking");
  assert(calls.some((c) => c.command === "commit_reviews"), "the log's rows were not refreshed");
});

test("u in the log asks plainly when no note goes, and reports a failed write", async () => {
  mock("flags_for_commits", () => []);
  mock("unmark_commits", () => { throw new Error("disk full"); });
  await mount("log");
  await key("u"); await asked("Unmark every mark on commit ccccccc?");
  await key("y");
  await flashed("Could not unmark commit ccccccc: disk full");
});

void run();
