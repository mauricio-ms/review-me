import { useRepoStore } from "../state/repo";
import { useTagsStore } from "../state/tags";
import { useUIStore } from "../state/ui";
import { activeBuffer, useWindowStore } from "../state/windows";
import { shortOid } from "../types/diff";
import { scopeForSpec } from "../types/tags";
import { refreshCommitReviews } from "./log";
import { yOrN } from "./review-actions";
import { hasNote } from "./notes";
import { flagsForCommits, markCommitsReviewed, unmarkCommits, wholeCommitPlan } from "./tauri";

/** A commit as the question names it. */
export type WholeCommitTarget = { oid: string; shortOid: string };

/** The log's cursor or visual selection, for `M-x review-commit` there; it registers this. */
let logHandler: (() => void) | null = null;

export function setLogReviewHandler(handler: () => void): () => void {
  logHandler = handler;
  return () => {
    if (logHandler === handler) logHandler = null;
  };
}

/**
 * `M-x review-commit`: in the log, the commit at the cursor or the selected commits;
 * anywhere else, the commit under review.
 */
export function reviewCommitHere(): void {
  if (activeBuffer(useWindowStore.getState()) === "log" && logHandler) {
    logHandler();
    return;
  }
  const { comparison, comparisonEpoch, repoPath } = useRepoStore.getState();
  if (comparison.kind !== "commit") {
    tell("Not reviewing a commit: run it from the log, or while reviewing one");
    return;
  }
  void reviewWholeCommits([{ oid: comparison.oid, shortOid: shortOid(comparison.oid) }], () => {
    const now = useRepoStore.getState();
    return now.repoPath === repoPath && now.comparisonEpoch === comparisonEpoch;
  });
}

function tell(message: string): void {
  useUIStore.getState().showFlash(message);
  useUIStore.getState().requestFocus();
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** One request at a time, from the first count to the write; not while the question is open. */
let busy = false;

/**
 * Mark whole commits reviewed: every change in them, as `r` on each of their files
 * would. Counts first, so the question says how much it marks (and a commit with
 * nothing left isn't asked about), then asks `y` / `n` in the minibuffer and marks
 * them all in one write. `isCurrent` is whether what asked is still on screen; a reply
 * that arrives after it isn't changes nothing. Says whether it marked anything.
 */
export async function reviewWholeCommits(
  commits: WholeCommitTarget[],
  isCurrent: () => boolean,
): Promise<boolean> {
  const repo = useRepoStore.getState().repoPath;
  if (!repo || commits.length === 0 || busy) return false;
  const oids = commits.map((c) => c.oid);
  const one = commits.length === 1;
  const what = one ? `commit ${commits[0].shortOid}` : `${commits.length} commits`;

  busy = true;
  let total = 0;
  let unreviewed = 0;
  try {
    for (const commit of await wholeCommitPlan(repo, oids)) {
      total += commit.total;
      unreviewed += commit.unreviewed;
    }
  } catch (error) {
    if (isCurrent()) tell(`Could not read ${what}: ${errorMessage(error)}`);
    return false;
  } finally {
    busy = false;
  }
  if (!isCurrent()) return false;
  if (total === 0) {
    tell(`${one ? `Commit ${commits[0].shortOid} has` : `${what} have`} no changes to review`);
    return false;
  }
  if (unreviewed === 0) {
    tell(`Every change in ${what} is already marked reviewed`);
    return false;
  }

  const changes = total === 1 ? "the 1 change" : `all ${total} changes`;
  if (!(await yOrN(`Mark ${changes} in ${what} reviewed?`))) return false;
  if (!isCurrent() || busy) return false;

  busy = true;
  const before = useRepoStore.getState();
  try {
    const store = await markCommitsReviewed(repo, scopeForSpec(before.comparison), oids);
    const now = useRepoStore.getState();
    if (now.repoPath !== repo) return false;
    if (now.comparisonEpoch === before.comparisonEpoch) useTagsStore.getState().setStore(store);
    await refreshCommitReviews(oids);
    if (useRepoStore.getState().repoPath === repo) {
      useUIStore.getState().showFlash(`Marked ${what} reviewed`);
    }
    return true;
  } catch (error) {
    if (isCurrent()) tell(`Could not mark ${what} reviewed: ${errorMessage(error)}`);
    return false;
  } finally {
    busy = false;
  }
}

/**
 * `u` in the log: every mark off whole commits — reviewed, flagged and ignored, notes
 * included, as `u` on a file does for one file. Always asks first, and says how many
 * notes go with them, since a note is writing nothing can bring back; the flags
 * `x` resolved stay in their archive. Marks go in one write. `isCurrent` is whether
 * what asked is still on screen. Says whether it unmarked.
 */
export async function unmarkWholeCommits(
  commits: WholeCommitTarget[],
  isCurrent: () => boolean,
): Promise<boolean> {
  const repo = useRepoStore.getState().repoPath;
  if (!repo || commits.length === 0 || busy) return false;
  const oids = commits.map((c) => c.oid);
  const what =
    commits.length === 1 ? `commit ${commits[0].shortOid}` : `${commits.length} commits`;

  busy = true;
  let notes = 0;
  try {
    notes = (await flagsForCommits(repo, oids)).filter(hasNote).length;
  } catch (error) {
    if (isCurrent()) tell(`Could not read ${what}: ${errorMessage(error)}`);
    return false;
  } finally {
    busy = false;
  }
  if (!isCurrent()) return false;

  const taking = notes === 0 ? "" : ` and delete ${notes === 1 ? "the note" : `${notes} notes`}`;
  if (!(await yOrN(`Unmark every mark on ${what}${taking}?`))) return false;
  if (!isCurrent() || busy) return false;

  busy = true;
  const before = useRepoStore.getState();
  try {
    const store = await unmarkCommits(repo, scopeForSpec(before.comparison), oids);
    const now = useRepoStore.getState();
    if (now.repoPath !== repo) return false;
    if (now.comparisonEpoch === before.comparisonEpoch) useTagsStore.getState().setStore(store);
    await refreshCommitReviews(oids);
    if (useRepoStore.getState().repoPath === repo) {
      useUIStore.getState().showFlash(`Unmarked ${what}`);
    }
    return true;
  } catch (error) {
    if (isCurrent()) tell(`Could not unmark ${what}: ${errorMessage(error)}`);
    return false;
  } finally {
    busy = false;
  }
}
