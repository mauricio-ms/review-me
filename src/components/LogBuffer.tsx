import { useEffect, useRef, useState } from "react";

import type { ShowOptions } from "../lib/buffers";
import { dispatchKey, type KeyHandler } from "../lib/key-dispatch";
import { KEYMAP, type LogAction } from "../lib/keymap";
import { loadMoreLog, refreshCommitReviews, setLogHandle } from "../lib/log";
import { enterCommit, enterLogRange } from "../lib/open-repo";
import { currentPlace, recordJump } from "../lib/jumps";
import { confirmAndResolve, setResolveHandler } from "../lib/resolve-flags";
import { reviewWholeCommits, setLogReviewHandler, unmarkWholeCommits } from "../lib/whole-commit";
import { flagsForCommits } from "../lib/tauri";
import { compileSwiper, nextSwiperHit, type SearchRepeat, type SwiperMatcher } from "../lib/swiper";
import { setListSwiper } from "../lib/swiper-list";
import { timeAgo } from "../lib/time";
import { useLogStore } from "../state/log";
import { useRepoStore } from "../state/repo";
import { useMinibufferStore, type SwiperRequest } from "../state/minibuffer";
import { useTagsStore } from "../state/tags";
import { useUIStore } from "../state/ui";
import { hasKeyboard, isShown, useWindowStore } from "../state/windows";
import { usePickerPreviewStore } from "../state/picker-preview";
import type { CommitInfo, CommitReview, Decoration, LogRange } from "../types/repo";
import { useKeyboardFocus } from "./useKeyboardFocus";

/** Start paging in more history once the cursor is this many rows from the end. */
const PREFETCH_ROWS = 30;
/** The same for mouse scrolling: this many pixels from the bottom. */
const PREFETCH_PX = 600;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * A commit's review at a glance: `✓` when every change is reviewed or ignored,
 * otherwise `done/total`, plus its flags and notes. Untouched commits show nothing.
 */
function ReviewBadges({ review }: { review: CommitReview | undefined }) {
  if (!review) return null;
  const { total, reviewed, ignored, flagged } = review.coverage;
  const done = reviewed + ignored;
  return (
    <span className="log-review">
      {total > 0 && flagged === 0 && done === total ? (
        <span className="mark-reviewed" title="every change reviewed">
          ✓
        </span>
      ) : (
        total > 0 && (
          <span
            className="log-progress"
            title={`${done} of ${total} changes reviewed or ignored`}
          >
            {done}/{total}
          </span>
        )
      )}
      {review.flags > 0 && (
        <span className="mark-flagged" title={`${review.flags} flagged`}>
          ⚑ {review.flags}
        </span>
      )}
      {review.notes > 0 && (
        <span className="log-notes" title={`${review.notes} with a note`}>
          ✎ {review.notes}
        </span>
      )}
    </span>
  );
}

/** Pinned above the scrolling history; the denominator covers the entire log range. */
function ReviewProgress() {
  const coverage = useLogStore((s) => s.coverage);
  const loading = useLogStore((s) => s.coverageLoading);
  const error = useLogStore((s) => s.coverageError);
  const done = coverage ? coverage.reviewed + coverage.ignored : 0;
  // Never display 100% while even one change remains unfinished.
  const percent = coverage?.total ? Math.floor((done * 100) / coverage.total) : 0;
  return (
    <div className="log-review-progress" aria-label="Review progress" aria-busy={loading}>
      <span className="log-status-label">Review progress</span>
      {loading ? (
        <span className="log-status-hint" role="status">calculating…</span>
      ) : error ? (
        <span className="diff-header-error" role="status" title={error}>progress unavailable</span>
      ) : coverage && coverage.total > 0 ? (
        <>
          <progress aria-label="Changes complete" max={coverage.total} value={done} />
          <span className="log-progress">{percent}%</span>
          <span className="log-review-count" title="Each text hunk or binary file is one change. Reviewed and ignored changes are complete; flagged changes remain pending.">
            {done}/{coverage.total} changes complete
          </span>
          <span className="mark-flagged">· {coverage.flagged} flagged</span>
          <span className="status-ignored">· {coverage.ignored} ignored</span>
        </>
      ) : (
        <span className="log-status-hint">{coverage ? "no changes to review" : "progress not loaded"}</span>
      )}
    </div>
  );
}

/** A ref decoration; the branch under review is boxed, as magit boxes the current one. */
function RefLabel({ decoration, current }: { decoration: Decoration; current: boolean }) {
  return (
    <span
      className={`log-ref is-${decoration.kind}${current ? " is-current" : ""}`}
      title={decoration.name}
    >
      {decoration.name}
    </span>
  );
}

/** The commits section's title, magit-style, for the range the log lists. */
function rangeTitle(range: LogRange | null): string {
  switch (range?.kind) {
    case "unmerged":
      return `Unmerged into ${range.baseName}`;
    case "unpushed":
      return `Unpushed to ${range.upstreamName}`;
    default:
      return "Recent commits";
  }
}

/** Style a status-line ref by where it lives: a local branch or a remote-tracking one. */
function refKind(ref: string): "local" | "remote" {
  return ref.startsWith("refs/remotes/") ? "remote" : "local";
}

/**
 * The commits buffer: the commits the review branch introduced over its base — its
 * unpushed ones when it is its own base, else its whole history — as a magit-style
 * list. `Enter` opens the commit under the cursor in the diff buffer (against its first
 * parent), `b` the whole listed range as one `base...branch` diff, and `q` there comes
 * back here. Stays mounted while no window shows it, so the cursor is still on the
 * commit you left.
 * It is also where a clean checkout opens, having no changes to show.
 */
export default function LogBuffer() {
  const repo = useRepoStore((s) => s.repo);
  const repoPath = useRepoStore((s) => s.repoPath);
  const reviewBranch = useRepoStore((s) => s.reviewBranch);
  const uncommitted = useRepoStore((s) =>
    s.comparison.kind === "worktree" ? (s.diff?.files.length ?? 0) : 0,
  );
  const range = useLogStore((s) => s.range);
  const logRef = useLogStore((s) => s.ref);
  const logBase = useLogStore((s) => s.base);
  const logEpoch = useLogStore((s) => s.epoch);
  const commits = useLogStore((s) => s.commits);
  const reviews = useLogStore((s) => s.reviews);
  const loading = useLogStore((s) => s.loading);
  const error = useLogStore((s) => s.error);
  const complete = useLogStore((s) => s.complete);
  const displayed = useWindowStore((s) => isShown(s, "log"));
  const previewed = usePickerPreviewStore((s) => s.frame === "log");
  const visible = displayed || previewed;
  const focused = useWindowStore((s) => hasKeyboard(s, "log"));

  const rootRef = useRef<HTMLDivElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef(new Map<string, HTMLDivElement>());
  // Tracked by oid, not index, so a reload (the branch moved, a page arrived) keeps
  // the cursor on the same commit.
  const [cursorOid, setCursorOid] = useState<string | null>(null);
  const [visualAnchorOid, setVisualAnchorOid] = useState<string | null>(null);
  const resolving = useRef(false);
  // What is being opened, for the header: a short oid or `base...branch`.
  const [entering, setEntering] = useState<string | null>(null);
  const [enterError, setEnterError] = useState<string | null>(null);

  const found = cursorOid ? commits.findIndex((c) => c.oid === cursorOid) : -1;
  const cursor = found >= 0 ? found : 0;
  const anchor = visualAnchorOid ? commits.findIndex((c) => c.oid === visualAnchorOid) : -1;
  const visual = anchor >= 0 && found >= 0;
  const lo = visual ? Math.min(anchor, cursor) : cursor;
  const hi = visual ? Math.max(anchor, cursor) : cursor;
  const selected = commits.slice(lo, hi + 1);
  const selectedFlags = selected.reduce((n, c) => n + (reviews[c.oid]?.flags ?? 0), 0);

  useEffect(() => setVisualAnchorOid(null), [repoPath, logRef, logBase]);
  useEffect(() => {
    if (visualAnchorOid && (anchor < 0 || found < 0)) setVisualAnchorOid(null);
  }, [anchor, found, visualAnchorOid]);

  // History (`M-,`) reads the commit under the cursor and puts it back there.
  const cursorCommit = commits[cursor]?.oid ?? null;
  useEffect(() => {
    setLogHandle({ cursor: () => cursorCommit, move: setCursorOid });
    return () => setLogHandle(null);
  }, [cursorCommit]);

  useKeyboardFocus(rootRef, focused);

  // A split can show the log while marks change in a commit's diff or project file.
  // Hidden logs refresh on return through leaveHistory/loadLog instead.
  useEffect(() => {
    if (!visible) return;
    return useTagsStore.subscribe(() => {
      const { comparison } = useRepoStore.getState();
      if (comparison.kind === "commit") void refreshCommitReviews([comparison.oid]);
    });
  }, [visible]);

  useEffect(() => {
    if (!visible) return;
    const oid = commits[cursor]?.oid;
    if (oid) rowRefs.current.get(oid)?.scrollIntoView({ block: "nearest" });
  }, [commits, cursor, visible]);

  useEffect(() => {
    if (!complete && commits.length > 0 && cursor >= commits.length - PREFETCH_ROWS) {
      void loadMoreLog();
    }
  }, [commits.length, complete, cursor]);

  // The commit finder starts empty and keeps its repeat query private to this log.
  // It never filters or highlights the log itself, or reads/writes global search.
  const [localSearch, setLocalSearch] = useState<{ query: string; matcher: SwiperMatcher } | null>(null);
  const searchRequest = useRef<SwiperRequest | null>(null);
  useEffect(() => {
    setLocalSearch(null);
    return () => {
      if (searchRequest.current && useMinibufferStore.getState().request === searchRequest.current) {
        useMinibufferStore.getState().close();
        useUIStore.getState().requestFocus();
      }
    };
  }, [repoPath, logRef, logBase, logEpoch]);

  const startSwiper = (repeat?: SearchRepeat) => {
    if (commits.length === 0) {
      useUIStore.getState().showFlash("Nothing here to search");
      return;
    }
    const listed = commits;
    const lines = listed.map((c) => c.summary);
    if (repeat) {
      if (!localSearch) {
        useUIStore.getState().showFlash("No previous log search");
        return;
      }
      const hit = nextSwiperHit(lines, localSearch.matcher, { index: cursor, column: 0 }, repeat);
      if (hit) setCursorOid(listed[hit.index].oid);
      else useUIStore.getState().showFlash(`No matching commits: ${localSearch.query}`);
      return;
    }
    const from = cursorOid;
    const origin = currentPlace();
    const scrollTop = listRef.current?.scrollTop ?? 0;
    const current = () => useRepoStore.getState().repoPath === repoPath &&
      useLogStore.getState().ref === logRef && useLogStore.getState().base === logBase && useLogStore.getState().epoch === logEpoch;
    const request: SwiperRequest = {
      kind: "swiper",
      shareSearch: false,
      prompt: "Search commits",
      lines,
      labels: listed.map((c) => c.shortOid),
      start: cursor,
      atPoint: null,
      onMove: (hit) => {
        if (current() && hit) setCursorOid(listed[hit.index].oid);
      },
      onAccept: (hit, query) => {
        if (!current()) return;
        const matcher = compileSwiper(query);
        setLocalSearch(matcher ? { query, matcher } : null);
        setCursorOid(listed[hit.index].oid);
        recordJump(origin);
      },
      onCancel: () => {
        if (!current()) return;
        setCursorOid(from);
        if (listRef.current) listRef.current.scrollTop = scrollTop;
      },
    };
    searchRequest.current = request;
    useMinibufferStore.getState().open(request);
  };
  useEffect(() => setListSwiper("log", startSwiper));
  useEffect(() => () => setListSwiper("log", null), []);

  const moveTo = (index: number) => {
    const commit = commits[Math.min(Math.max(0, index), commits.length - 1)];
    if (commit) setCursorOid(commit.oid);
  };

  const opening = async (label: string, open: () => Promise<void>) => {
    if (entering) return;
    setEntering(label);
    setEnterError(null);
    try {
      await open();
    } catch (e) {
      setEnterError(errorMessage(e));
    } finally {
      setEntering(null);
    }
  };

  const enter = (commit: CommitInfo | undefined, options: ShowOptions = {}) => {
    if (!commit || entering) return;
    setVisualAnchorOid(null);
    setCursorOid(commit.oid);
    void opening(commit.shortOid, () => enterCommit(commit.oid, options));
  };

  const rangeBase =
    range?.kind === "unmerged"
      ? { ref: range.baseRef, name: range.baseName }
      : range?.kind === "unpushed"
        ? { ref: range.upstreamRef, name: range.upstreamName }
        : null;
  const branchName = reviewBranch?.display ?? repo?.branch ?? "HEAD";
  const listed = `${commits.length}${complete ? "" : "+"}`;
  const plural = commits.length === 1 ? "" : "s";

  // The whole listed range as one diff — only when there is a base to diff against.
  const enterRange = () => {
    if (!rangeBase) return;
    setVisualAnchorOid(null);
    void opening(`${rangeBase.name}...${branchName}`, enterLogRange);
  };

  const doResolve = async () => {
    if (!repoPath || resolving.current) return;
    if (selected.length === 0) {
      useUIStore.getState().showFlash("No commits here to resolve");
      useUIStore.getState().requestFocus();
      return;
    }
    const oids = selected.map((c) => c.oid);
    const isCurrent = () => {
      const log = useLogStore.getState();
      return useRepoStore.getState().repoPath === repoPath &&
        log.ref === logRef && log.base === logBase &&
        oids.every((oid) => log.commits.some((c) => c.oid === oid));
    };
    resolving.current = true;
    try {
      const flags = await flagsForCommits(repoPath, oids);
      const where = visual
        ? `across ${oids.length} selected commit${oids.length === 1 ? "" : "s"}`
        : `on commit ${selected[0].shortOid}`;
      if (await confirmAndResolve(repoPath, flags, where, isCurrent)) {
        if (isCurrent()) setVisualAnchorOid(null);
      }
    } catch (error) {
      if (isCurrent()) {
        useUIStore.getState().showFlash(`Could not resolve flags: ${errorMessage(error)}`);
        useUIStore.getState().requestFocus();
      }
    } finally {
      resolving.current = false;
    }
  };
  useEffect(() => setResolveHandler("log", () => { void doResolve(); }));

  // `r`: the commit at the cursor, or the selected ones, reviewed as a whole — asked
  // first. A `n` keeps the selection; marking them ends it.
  const doReview = async () => {
    if (!repoPath) return;
    if (selected.length === 0) {
      useUIStore.getState().showFlash("No commits here to review");
      useUIStore.getState().requestFocus();
      return;
    }
    const oids = selected.map((c) => c.oid);
    const isCurrent = () => {
      const log = useLogStore.getState();
      return useRepoStore.getState().repoPath === repoPath &&
        log.ref === logRef && log.base === logBase &&
        oids.every((oid) => log.commits.some((c) => c.oid === oid));
    };
    if (await reviewWholeCommits(selected, isCurrent) && isCurrent()) setVisualAnchorOid(null);
  };
  useEffect(() => setLogReviewHandler(() => { void doReview(); }));

  // `u`: every mark off the commit at the cursor, or the selected ones — asked first.
  const doUnmark = async () => {
    if (!repoPath) return;
    if (selected.length === 0) {
      useUIStore.getState().showFlash("No commits here to unmark");
      useUIStore.getState().requestFocus();
      return;
    }
    const oids = selected.map((c) => c.oid);
    const isCurrent = () => {
      const log = useLogStore.getState();
      return useRepoStore.getState().repoPath === repoPath &&
        log.ref === logRef && log.base === logBase &&
        oids.every((oid) => log.commits.some((c) => c.oid === oid));
    };
    if (await unmarkWholeCommits(selected, isCurrent) && isCurrent()) setVisualAnchorOid(null);
  };

  const handlers: Record<LogAction, KeyHandler> = {
    down: () => moveTo(cursor + 1),
    up: () => moveTo(cursor - 1),
    first: () => moveTo(0),
    last: () => moveTo(commits.length - 1),
    visual: () => {
      const commit = commits[cursor];
      if (!commit) return;
      setCursorOid(commit.oid);
      setVisualAnchorOid((oid) => oid == null ? commit.oid : null);
    },
    escape: () => {
      if (!visual) return false;
      setVisualAnchorOid(null);
    },
    resolve: () => { void doResolve(); },
    review: () => { void doReview(); },
    unmark: () => { void doUnmark(); },
    open: () => enter(commits[cursor]),
    // magit's way: the log stays, the commit opens beside it.
    "open-other": () => enter(commits[cursor], { other: true }),
    range: enterRange,
    swiper: () => startSwiper(),
    "search-next": () => startSwiper({ direction: 1 }),
    "search-prev": () => startSwiper({ direction: -1 }),
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    dispatchKey("log", e, KEYMAP.log, handlers);
  };

  const onScroll = (e: React.UIEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < PREFETCH_PX) {
      void loadMoreLog();
    }
  };

  if (!repo) return null;

  const isCurrent = (d: Decoration) =>
    d.kind !== "tag" && reviewBranch != null && d.name === reviewBranch.display;
  const headCommit = commits.find((c) => c.isHead);
  // The log lists the review branch, so its first row is that branch's tip.
  const reviewingElsewhere = reviewBranch != null && reviewBranch.display !== repo.branch;
  const shownError = enterError ?? error;

  return (
    <div
      ref={rootRef}
      className="buffer log-buffer"
      tabIndex={0}
      onKeyDown={onKeyDown}
    >
      <div className="diff-header">
        <span className="diff-header-branch">
          {reviewBranch?.display ?? repo.branch}
        </span>
        <span className="diff-header-count">
          {listed} commit{plural}
        </span>
        {visual && (
          <span className="diff-header-count">
            {selected.length} commit{selected.length === 1 ? "" : "s"} selected · {selectedFlags} flag{selectedFlags === 1 ? "" : "s"}
          </span>
        )}
        {entering && <span className="diff-header-status">opening {entering}…</span>}
        {loading && !entering && <span className="diff-header-status">loading…</span>}
        {shownError && <span className="diff-header-error">{shownError}</span>}
      </div>

      <ReviewProgress />

      <div className="log-list" ref={listRef} onScroll={onScroll} role="listbox" aria-label="Commits" aria-multiselectable="true">
        <div className="log-status">
          <div className="log-status-line">
            <span className="log-status-label">Head:</span>
            <span className="log-ref is-local">{repo.branch}</span>
            <span className="log-status-text">{headCommit?.summary ?? repo.head}</span>
          </div>
          {reviewingElsewhere && (
            <div className="log-status-line">
              <span className="log-status-label">Review:</span>
              <span className="log-ref is-local is-current">{reviewBranch.display}</span>
              <span className="log-status-text">{commits[0]?.summary ?? ""}</span>
            </div>
          )}
          {rangeBase && (
            <div className="log-status-line">
              <span className="log-status-label">
                {range?.kind === "unpushed" ? "Upstream:" : "Base:"}
              </span>
              <span className={`log-ref is-${refKind(rangeBase.ref)}`}>{rangeBase.name}</span>
              <span className="log-status-text">
                {range?.kind === "unpushed"
                  ? `${listed} unpushed commit${plural}`
                  : `${listed} commit${plural} introduced by ${branchName}`}
              </span>
              <span className="log-status-hint">
                b {range?.kind === "unpushed" ? "all unpushed" : "whole branch"}
              </span>
            </div>
          )}
          {uncommitted > 0 && (
            <div className="log-status-line">
              <span className="log-status-label">Changes:</span>
              <span className="log-status-text">
                {uncommitted} uncommitted file{uncommitted === 1 ? "" : "s"}
              </span>
              <span className="log-status-hint">C-x b diff</span>
            </div>
          )}
        </div>

        <div className="diff-row diff-section-header log-section-header">
          <span className="diff-section-label">{rangeTitle(range)}</span>
          <span className="diff-section-count">{listed}</span>
        </div>

        {commits.map((commit, index) => (
          <div
            key={commit.oid}
            ref={(el) => {
              if (el) rowRefs.current.set(commit.oid, el);
              else rowRefs.current.delete(commit.oid);
            }}
            className={`diff-row log-row${index === cursor ? " is-selected" : ""}${visual && index >= lo && index <= hi ? " is-visual-sel" : ""}`}
            role="option"
            aria-selected={visual ? index >= lo && index <= hi : index === cursor}
            onClick={() => setCursorOid(commit.oid)}
            onDoubleClick={() => enter(commit)}
          >
            <span className="log-oid">{commit.shortOid}</span>
            {commit.refs.map((d) => (
              <RefLabel key={`${d.kind}:${d.name}`} decoration={d} current={isCurrent(d)} />
            ))}
            <span className="log-summary">{commit.summary}</span>
            <ReviewBadges review={reviews[commit.oid]} />
            <span className="log-meta">
              {commit.isMerge && <span className="commit-badge is-merge">merge</span>}
              <span className="log-author">{commit.authorName}</span>
              <span className="log-when">{timeAgo(commit.timestamp)}</span>
            </span>
          </div>
        ))}

        {commits.length === 0 && !loading && (
          <div className="log-empty">
            {error
              ? "no history to show"
              : rangeBase
                ? `${branchName} has no commits beyond ${rangeBase.name}`
                : "no commits yet"}
          </div>
        )}
        {!complete && commits.length > 0 && (
          <div className="log-empty">{loading ? "loading more…" : "…"}</div>
        )}
      </div>
    </div>
  );
}
