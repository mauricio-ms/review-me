import { useCallback } from "react";

import { swiperHere } from "../editor/swiper";
import { resetBracketRepeat } from "../lib/bracket-repeat";
import {
  killCurrentBuffer,
  openHelp,
  showDiff,
  stepBuffer,
  useCurrentFile,
} from "../lib/buffers";
import { visitCounterpart } from "../lib/counterpart";
import { openGrep, resetGrep } from "../lib/grep";
import { contextScope, startDescribeKey } from "../lib/key-dispatch";
import { showLog } from "../lib/log";
import {
  exportNotes,
  openCommitNoteEditor,
  openFileNoteEditor,
  openNoteEditor,
} from "../lib/notes";
import { isSvgPath, toggleImageDisplay } from "../lib/images";
import { isMarkdownPath } from "../lib/markdown";
import { applyComparison, refreshDiff } from "../lib/open-repo";
import { resizeTree, revealFile, toggleChangedOnly, toggleTree } from "../lib/project";
import { flagHere, gotoFileToReview, resolveInProject } from "../lib/project-review";
import { ignoreGeneratedFiles } from "../lib/review-actions";
import { resolveAtCursor } from "../lib/resolve-flags";
import { reviewCommitHere } from "../lib/whole-commit";
import { adjustTextScale } from "../lib/text-scale";
import { cleanupProjects, discoverProjects } from "../lib/tauri";
import { versionLine } from "../lib/version";
import {
  deleteOtherWindows,
  deleteWindow,
  otherWindow,
  showProject,
  splitWindow,
  windmove,
  type Direction,
} from "../lib/windows";
import { goBack, goForward } from "../lib/history";
import { recordJump } from "../lib/jumps";
import { auditImports, findUsages, gotoDefinition } from "../lib/xref";
import { useFilesStore } from "../state/files";
import { useHistoryStore } from "../state/history";
import { useLogStore } from "../state/log";
import { useMinibufferStore } from "../state/minibuffer";
import { useProjectStore } from "../state/project";
import { useRecentStore } from "../state/recent";
import { useRepoStore } from "../state/repo";
import { useTagsStore } from "../state/tags";
import { useUIStore } from "../state/ui";
import {
  activeBuffer as activeBufferOf,
  inProjectMode,
  useWindowStore,
  type BufferName,
} from "../state/windows";
import { readsCommittedHistory, shortOid, WORKTREE_SPEC } from "../types/diff";

/** Closes the minibuffer that ran a command (a no-op when a key ran it). */
export type CommandClose = (options?: { restoreFocus?: boolean }) => void;

export type CommandId =
  | "open"
  | "recent"
  | "project-paths"
  | "discover-projects"
  | "cleanup-projects"
  | "find"
  | "grep"
  | "refresh"
  | "diff-mode"
  | "flag"
  | "resolve"
  | "review-commit"
  | "note"
  | "note-file"
  | "note-commit"
  | "export-notes"
  | "goto-def"
  | "find-refs"
  | "xref-audit"
  | "swiper"
  | "search-next"
  | "search-prev"
  | "back"
  | "forward"
  | "changed"
  | "markdown-markup"
  | "image-toggle-display"
  | "next-unreviewed"
  | "prev-unreviewed"
  | "close"
  | "checkout"
  | "compare"
  | "log"
  | "commit-diff"
  | "worktree"
  | "commit-reviewed"
  | "clear"
  | "ignore-generated"
  | "diff"
  | "project"
  | "switch-buffer"
  | "kill-buffer"
  | "previous-buffer"
  | "next-buffer"
  | "other-window"
  | "windmove-left"
  | "windmove-right"
  | "windmove-up"
  | "windmove-down"
  | "split-window-right"
  | "split-window-below"
  | "delete-window"
  | "delete-other-windows"
  | "definition-other-window"
  | "find-file-other-window"
  | "switch-buffer-other-window"
  | "test-or-code"
  | "test-or-code-other-window"
  | "help"
  | "describe-mode"
  | "describe-key"
  | "shrink-tree"
  | "enlarge-tree"
  | "toggle-tree"
  | "reveal"
  | "text-scale-increase"
  | "text-scale-decrease"
  | "text-scale-reset"
  | "version";

export type AppCommand = {
  /** Stable identity, e.g. "open"; what key bindings (`lib/keymap.ts`) refer to. */
  id: CommandId;
  /** Name typed in `M-x`, e.g. "open". */
  name: string;
  /** Extra names that also match in `M-x`. */
  aliases: string[];
  /** Human-readable description, shown beside the name. */
  label: string;
  /** If set, the command is only available while this buffer is active. */
  buffer?: BufferName;
  enabled: boolean;
  run: () => void | Promise<void>;
};

/**
 * Single source of truth for the app's commands: `M-x` lists them, key bindings
 * (`lib/keymap.ts`) run them by id, and the help buffer documents them. Each consumer
 * passes its own `close` — the minibuffer closes itself; a key has nothing to close.
 */
export function useCommands(close: CommandClose): {
  /** The commands available in the active buffer. */
  commands: AppCommand[];
  /** Every command, whatever the buffer — for the help buffer and key dispatch. */
  all: AppCommand[];
} {
  const activeBuffer = useWindowStore(activeBufferOf);
  const treeFocused = useWindowStore((s) => s.treeFocused);
  // The tree is project mode's: its commands only mean something there.
  const projectMode = useWindowStore(inProjectMode);
  const openPicker = useUIStore((s) => s.openPicker);
  const requestFocus = useUIStore((s) => s.requestFocus);
  const repo = useRepoStore((s) => s.repo);
  const reviewBranch = useRepoStore((s) => s.reviewBranch);
  const comparison = useRepoStore((s) => s.comparison);
  const closeRepo = useRepoStore((s) => s.closeRepo);
  // A branch pair or a single commit: both sides are already committed history.
  const comparingHistory = readsCommittedHistory(comparison);
  const openFile = useCurrentFile();
  const openPath = openFile?.path ?? null;
  const openMarkdown = openPath != null && isMarkdownPath(openPath);
  const openSvg = openPath != null && isSvgPath(openPath);
  const rawMarkup = useFilesStore((s) => (openFile ? s.rawMarkup.has(openFile.id) : false));
  const projectFilter = useProjectStore((s) => s.filter);
  // Selecting lengths, not the arrays: the labels only need how far there is to go,
  // and a length never trips the fresh-reference rerender trap.
  const backDepth = useHistoryStore((s) => s.back.length);
  const forwardDepth = useHistoryStore((s) => s.forward.length);
  const places = (n: number) => (n === 0 ? "nothing yet" : `${n} place${n === 1 ? "" : "s"}`);
  const diffHighlight = useUIStore((s) => s.diffHighlight);
  const toggleDiffHighlight = useUIStore((s) => s.toggleDiffHighlight);
  const openMinibuffer = useMinibufferStore((s) => s.open);

  const handleOpenRepo = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("openRepo");
  }, [close, openPicker]);

  const handleRecentRepos = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("recentRepos");
  }, [close, openPicker]);

  const handleProjectPaths = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("projectPaths");
  }, [close, openPicker]);

  const handleDiscoverProjects = useCallback(async () => {
    close();
    try {
      const updated = await discoverProjects();
      useRecentStore.getState().setLibrary(updated);
      const roots = updated.searchPaths.length;
      if (roots === 0) {
        useUIStore
          .getState()
          .showFlash("No search paths configured — use M-x project-paths to add one");
        return;
      }
      const total = updated.recent.length + updated.discovered.length;
      useUIStore
        .getState()
        .showFlash(
          `Discovered ${total} ${total === 1 ? "project" : "projects"} across ${roots} search ${roots === 1 ? "path" : "paths"}`,
        );
    } catch (e) {
      useUIStore.getState().showFlash(String(e));
    }
  }, [close]);

  const handleCleanupProjects = useCallback(async () => {
    close();
    try {
      const result = await cleanupProjects();
      useRecentStore.getState().setLibrary(result.library);
      const removed = result.removedRecent + result.removedDiscovered;
      useUIStore
        .getState()
        .showFlash(
          removed === 0
            ? "All remembered and discovered projects still exist on disk"
            : `Removed ${removed} missing ${removed === 1 ? "project" : "projects"}`,
        );
    } catch (e) {
      useUIStore.getState().showFlash(String(e));
    }
  }, [close]);

  const handleRefresh = useCallback(async () => {
    close({ restoreFocus: false });
    try {
      await refreshDiff();
    } finally {
      requestFocus();
    }
  }, [close, requestFocus]);

  const handleCloseRepo = useCallback(() => {
    close({ restoreFocus: false });
    resetGrep();
    resetBracketRepeat();
    closeRepo();
    useTagsStore.getState().clear();
    useLogStore.getState().reset();
    useProjectStore.getState().reset();
    useFilesStore.getState().reset();
    useWindowStore.getState().reset();
    requestFocus();
  }, [close, closeRepo, requestFocus]);

  const handleFind = useCallback(
    (other: boolean) => {
      close({ restoreFocus: false });
      openPicker("fuzzyFiles", other);
    },
    [close, openPicker],
  );

  const handleGrep = useCallback(() => {
    close({ restoreFocus: false });
    openGrep();
  }, [close]);

  const handleClearTags = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("clearTags");
  }, [close, openPicker]);

  const handleIgnoreGenerated = useCallback(async () => {
    close({ restoreFocus: false });
    try {
      const n = await ignoreGeneratedFiles();
      useUIStore
        .getState()
        .showFlash(
          n === 0
            ? "No generated files left to review"
            : `Ignored ${n} generated file${n === 1 ? "" : "s"}`,
        );
    } finally {
      requestFocus();
    }
  }, [close, requestFocus]);

  const handleCommitReviewed = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("commitReviewed");
  }, [close, openPicker]);

  const handleCompareBranches = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("branchCompare");
  }, [close, openPicker]);

  const handlePickCommit = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("commitPick");
  }, [close, openPicker]);

  const handleShowLog = useCallback(() => {
    close({ restoreFocus: false });
    recordJump();
    showLog();
  }, [close]);

  const handleCheckoutBranch = useCallback(() => {
    close({ restoreFocus: false });
    openPicker("checkoutBranch");
  }, [close, openPicker]);

  const handleWorktreeDiff = useCallback(async () => {
    close({ restoreFocus: false });
    try {
      // applyComparison records the failure in the diff status.
      await applyComparison(WORKTREE_SPEC).catch(() => {});
    } finally {
      requestFocus();
    }
  }, [close, requestFocus]);

  const handleToggleDiffMode = useCallback(() => {
    toggleDiffHighlight();
    close();
    const ui = useUIStore.getState();
    ui.showFlash(`Diff highlighting: ${ui.diffHighlight}`);
  }, [close, toggleDiffHighlight]);

  const handleToggleProjectFilter = useCallback(() => {
    toggleChangedOnly();
    close();
  }, [close]);

  const handleProjectFlag = useCallback(async () => {
    close({ restoreFocus: false });
    try {
      await flagHere();
    } finally {
      requestFocus();
    }
  }, [close, requestFocus]);

  const handleNote = useCallback(
    (open: () => boolean) => {
      close({ restoreFocus: false });
      // Nothing to annotate on a section header: hand focus straight back.
      if (!open()) requestFocus();
    },
    [close, requestFocus],
  );

  const handleExportNotes = useCallback(() => {
    close();
    void exportNotes();
  }, [close]);

  const handleGotoDef = useCallback(
    (other: boolean) => {
      close({ restoreFocus: false });
      void gotoDefinition(other);
    },
    [close],
  );

  const handleFindRefs = useCallback(() => {
    close({ restoreFocus: false });
    void findUsages();
  }, [close]);

  const handleAuditImports = useCallback(() => {
    close({ restoreFocus: false });
    void auditImports();
  }, [close]);

  const handleSwiper = useCallback(() => {
    close({ restoreFocus: false });
    swiperHere();
  }, [close]);

  const handleBack = useCallback(() => {
    close({ restoreFocus: false });
    goBack();
  }, [close]);

  const handleForward = useCallback(() => {
    close({ restoreFocus: false });
    goForward();
  }, [close]);

  const handleSwitchBuffer = useCallback(
    (other: boolean) => {
      close({ restoreFocus: false });
      openMinibuffer({ kind: "buffer", other });
    },
    [close, openMinibuffer],
  );

  // A window command: close the minibuffer, then act (the action requests focus).
  const windowCommand = useCallback(
    (action: () => void | Promise<void>) => () => {
      close({ restoreFocus: false });
      void action();
    },
    [close],
  );
  const move = (dir: Direction) => windowCommand(() => windmove(dir));

  const handleOtherWindow = useCallback(() => {
    close({ restoreFocus: false });
    otherWindow();
  }, [close]);

  // Read before closing: the keymap that was active is what help starts from.
  const handleHelp = useCallback(
    (only: boolean) => {
      const from = contextScope();
      close({ restoreFocus: false });
      openHelp(from, only);
    },
    [close],
  );

  const handleDescribeKey = useCallback(() => {
    close();
    startDescribeKey();
  }, [close]);

  const handleShowDiff = useCallback(() => {
    close({ restoreFocus: false });
    recordJump();
    showDiff();
  }, [close]);

  const commands: AppCommand[] = [
    {
      id: "open",
      name: "open",
      aliases: ["edit"],
      label: "open repository",
      enabled: true,
      run: handleOpenRepo,
    },
    {
      id: "recent",
      name: "projects",
      aliases: ["recent", "repos", "switch-project"],
      label: "switch project (fuzzy search recent & discovered)",
      enabled: true,
      run: handleRecentRepos,
    },
    {
      id: "project-paths",
      name: "project-paths",
      aliases: ["search-paths", "project-roots"],
      label: "configure directories to auto-discover git projects",
      enabled: true,
      run: handleProjectPaths,
    },
    {
      id: "discover-projects",
      name: "discover-projects",
      aliases: ["refresh-projects", "scan-projects"],
      label: "rescan search paths for git projects",
      enabled: true,
      run: handleDiscoverProjects,
    },
    {
      id: "cleanup-projects",
      name: "cleanup-projects",
      aliases: ["prune-projects"],
      label: "remove missing repositories from recent and discovered lists",
      enabled: true,
      run: handleCleanupProjects,
    },
    {
      id: "find",
      name: "find",
      aliases: ["files", "ff"],
      label: "find file (fuzzy)",
      enabled: !!repo,
      run: () => handleFind(false),
    },
    {
      id: "grep",
      name: "grep",
      aliases: ["project-search"],
      label: "search text across the revision under review",
      enabled: !!repo,
      run: handleGrep,
    },
    {
      id: "refresh",
      name: "refresh",
      aliases: ["reload", "g"],
      label: "refresh diff",
      enabled: !!repo,
      run: handleRefresh,
    },
    {
      id: "diff-mode",
      name: "diffmode",
      aliases: ["highlight", "worddiff", "hl"],
      label: `diff highlight → ${diffHighlight === "word" ? "line" : "word"}`,
      enabled: !!repo && (activeBuffer === "diff" || activeBuffer === "project"),
      run: handleToggleDiffMode,
    },
    {
      id: "flag",
      name: "flag",
      aliases: ["mark"],
      label: openPath ? "flag selection" : "flag (open a file first)",
      buffer: "project",
      enabled: !!openPath,
      run: handleProjectFlag,
    },
    {
      id: "resolve",
      name: "resolve",
      aliases: ["resolve-flags"],
      label: "resolve flags at the cursor or in the visual selection (asks first)",
      enabled:
        !!repo && (activeBuffer === "diff" || activeBuffer === "log" || activeBuffer === "project"),
      run: () => {
        close({ restoreFocus: false });
        if (activeBuffer === "project") resolveInProject();
        else resolveAtCursor();
      },
    },
    {
      id: "review-commit",
      name: "review-commit",
      aliases: ["mark-commit-reviewed", "review-whole-commit"],
      label:
        activeBuffer === "log"
          ? "mark the commit at the cursor, or the selected commits, reviewed as a whole (asks first)"
          : comparison.kind === "commit"
            ? `mark ${shortOid(comparison.oid)} reviewed as a whole (asks first)`
            : "mark a whole commit reviewed (in the log, or while reviewing one)",
      enabled: !!repo && (activeBuffer === "log" || comparison.kind === "commit"),
      run: () => {
        close({ restoreFocus: false });
        reviewCommitHere();
      },
    },
    {
      id: "note",
      name: "note",
      aliases: ["annotate", "comment", "todo"],
      label:
        comparison.kind !== "commit"
          ? "note (while reviewing a commit)"
          : activeBuffer === "project"
            ? treeFocused
              ? "note on the file at the cursor (a fix for later)"
              : openPath
                ? "note on the selected lines, else the cursor's (a fix for later)"
                : "note (open a file first)"
            : "note on what's at the cursor — lines, or a file or the commit on its row",
      // `M-x note` only, no key — in keeping with `show` and `export`.
      // A note is exported per commit, so it only exists while reviewing one.
      enabled:
        !!repo &&
        comparison.kind === "commit" &&
        (activeBuffer === "diff" ||
          (activeBuffer === "project" && (treeFocused || !!openPath))),
      run: () => handleNote(openNoteEditor),
    },
    {
      id: "note-file",
      name: "note-file",
      aliases: ["file-note", "annotate-file"],
      label:
        comparison.kind !== "commit"
          ? "note on a whole file (while reviewing a commit)"
          : "note on the whole file at the cursor (a fix for later)",
      enabled:
        !!repo &&
        comparison.kind === "commit" &&
        (activeBuffer === "diff" ||
          (activeBuffer === "project" && (treeFocused || !!openPath))),
      run: () => handleNote(openFileNoteEditor),
    },
    {
      id: "note-commit",
      name: "note-commit",
      aliases: ["commit-note", "annotate-commit"],
      label:
        comparison.kind !== "commit"
          ? "note on a whole commit (while reviewing one)"
          : `note on ${shortOid(comparison.oid)} as a whole (a fix for later)`,
      enabled: !!repo && comparison.kind === "commit",
      run: () => handleNote(openCommitNoteEditor),
    },
    {
      id: "export-notes",
      name: "export",
      aliases: ["notes", "export-notes"],
      label: `export notes on ${reviewBranch?.display ?? "HEAD"} to Markdown`,
      enabled: !!repo,
      run: handleExportNotes,
    },
    {
      id: "goto-def",
      name: "definition",
      aliases: ["def", "gd"],
      label: "go to definition",
      buffer: "project",
      enabled: !!openPath,
      run: () => handleGotoDef(false),
    },
    {
      id: "xref-audit",
      name: "xref-audit",
      aliases: ["audit-imports", "imports"],
      label: "list the JavaScript/TypeScript imports cross-references can't follow",
      enabled: !!repo,
      run: handleAuditImports,
    },
    {
      id: "definition-other-window",
      name: "definition-other-window",
      aliases: ["def-other", "xref-find-definitions-other-window"],
      label: "go to definition in the other window, keeping this file in view",
      buffer: "project",
      enabled: !!openPath,
      run: () => handleGotoDef(true),
    },
    {
      id: "find-refs",
      name: "references",
      aliases: ["refs", "gr", "usages"],
      label: "find references",
      buffer: "project",
      enabled: !!openPath,
      run: handleFindRefs,
    },
    {
      id: "swiper",
      name: "swiper",
      aliases: ["search", "isearch"],
      label:
        activeBuffer === "diff"
          ? "search the diff, folded files too"
          : activeBuffer === "log"
            ? "find a commit by subject (separate from global search)"
            : openPath
              ? "search the file, its removed lines too"
              : "search a file (open one first)",
      enabled:
        !!repo && (activeBuffer === "diff" || activeBuffer === "log" || !!openPath),
      run: handleSwiper,
    },
    ...([1, -1] as const).map((direction): AppCommand => ({
      id: direction === 1 ? "search-next" : "search-prev",
      name: direction === 1 ? "search-next" : "search-prev",
      aliases: [],
      label: direction === 1 ? "next search match" : "previous search match",
      enabled: !!repo && (activeBuffer === "diff" || activeBuffer === "log" || activeBuffer === "help" || (projectMode && treeFocused) || !!openPath),
      run: () => { close(); swiperHere({ direction }); },
    })),
    {
      id: "back",
      name: "back",
      aliases: ["pop", "jumpback", "go-back"],
      label: `back to where you were: a file, the diff, the log (${places(backDepth)})`,
      // Always runnable: at the end it says so, rather than "isn't available here".
      enabled: !!repo,
      run: handleBack,
    },
    {
      id: "forward",
      name: "forward",
      aliases: ["go-forward"],
      label: `forward again, to where back came from (${places(forwardDepth)})`,
      enabled: !!repo,
      run: handleForward,
    },
    {
      id: "changed",
      name: "changed",
      aliases: ["filter", "allfiles", "changedfiles"],
      label:
        projectFilter === "changed"
          ? "changed: on → off (all files, hide deleted lines)"
          : "changed: off → on (changed files, show deleted lines)",
      enabled: !!repo,
      run: handleToggleProjectFilter,
    },
    {
      id: "markdown-markup",
      name: "markdown-markup",
      aliases: ["markdown-toggle-markup-hiding", "markup", "raw", "render"],
      label: rawMarkup
        ? "render this Markdown file in place"
        : "show this Markdown file's raw markup",
      buffer: "project",
      enabled: openMarkdown,
      run: () => {
        close();
        if (openFile) useFilesStore.getState().toggleRawMarkup(openFile.id);
      },
    },
    {
      id: "image-toggle-display",
      name: "image-toggle-display",
      aliases: ["svg", "image-source", "raw", "render"],
      label: rawMarkup ? "show this SVG as a picture" : "show this SVG's source",
      buffer: "project",
      enabled: openSvg,
      run: () => {
        close();
        toggleImageDisplay();
      },
    },
    {
      id: "next-unreviewed",
      name: "next-unreviewed",
      aliases: ["next-to-review", "unreviewed"],
      label: "next file still to review, at what's left in it",
      buffer: "project",
      enabled: !!repo,
      run: () => {
        close();
        gotoFileToReview(1);
      },
    },
    {
      id: "prev-unreviewed",
      name: "prev-unreviewed",
      aliases: ["previous-unreviewed", "prev-to-review"],
      label: "previous file still to review, at what's left in it",
      buffer: "project",
      enabled: !!repo,
      run: () => {
        close();
        gotoFileToReview(-1);
      },
    },
    {
      id: "close",
      name: "close",
      aliases: ["bd"],
      label: "close repository",
      enabled: !!repo,
      run: handleCloseRepo,
    },
    {
      id: "checkout",
      name: "checkout",
      aliases: ["co", "switch", "branch"],
      label: reviewBranch
        ? `branch to review → ${reviewBranch.display}`
        : "branch to review",
      enabled: !!repo,
      run: handleCheckoutBranch,
    },
    {
      id: "compare",
      name: "compare",
      aliases: ["branches", "cmp", "base"],
      label: reviewBranch
        ? `compare ${reviewBranch.display} against a base`
        : "compare branches (no branch to review)",
      // Both pickers review the branch the app is on; without one there is nothing
      // to compare or to list commits from.
      enabled: !!repo && !!reviewBranch,
      run: handleCompareBranches,
    },
    {
      id: "log",
      name: "log",
      aliases: ["commits", "history"],
      label: `commits on ${reviewBranch?.display ?? "HEAD"}`,
      enabled: !!repo,
      run: handleShowLog,
    },
    {
      id: "commit-diff",
      name: "show",
      aliases: ["revision", "sha"],
      label: "review a commit by sha or subject",
      // The log is the way into a commit; this picker remains for searching and for
      // a sha outside the listed history.
      enabled: !!repo,
      run: handlePickCommit,
    },
    {
      id: "worktree",
      name: "worktree",
      aliases: ["wt", "working", "uncommitted"],
      label: "working-tree diff",
      // Already the working-tree diff — nothing to switch back to.
      enabled: !!repo && comparingHistory,
      run: handleWorktreeDiff,
    },
    {
      id: "commit-reviewed",
      name: "commit",
      aliases: ["commitreviewed", "reviewed-commit", "gitcommit", "gc"],
      label: comparingHistory
        ? "commit reviewed changes (working-tree diff only)"
        : "commit reviewed changes",
      // Committed history has nothing to stage — neither side of a branch pair nor a
      // commit's own diff is something the reviewer could mean by committing here.
      enabled: !!repo && !comparingHistory,
      run: handleCommitReviewed,
    },
    {
      id: "clear",
      name: "clear",
      aliases: ["clear-tags", "reset-tags"],
      label: "clear this comparison's review, flag & ignore tags",
      // `M-x` only — no key for a destructive action.
      enabled: !!repo,
      run: handleClearTags,
    },
    {
      id: "ignore-generated",
      name: "ignore-generated",
      aliases: ["generated", "ignore-lockfiles"],
      label: "ignore the generated files still to review (lockfiles, bundles, codegen)",
      enabled: !!repo,
      run: handleIgnoreGenerated,
    },
    {
      id: "diff",
      name: "diff",
      aliases: [],
      label: "diff buffer",
      enabled: !!repo,
      run: handleShowDiff,
    },
    {
      id: "project",
      name: "project",
      aliases: [],
      label: "project buffer",
      enabled: !!repo,
      run: () => {
        close({ restoreFocus: false });
        recordJump();
        showProject();
      },
    },
    {
      id: "switch-buffer",
      name: "switch-buffer",
      aliases: ["buffer", "buffers"],
      label: "switch to another buffer",
      enabled: !!repo,
      run: () => handleSwitchBuffer(false),
    },
    {
      id: "switch-buffer-other-window",
      name: "switch-buffer-other-window",
      aliases: ["buffer-other-window"],
      label: "switch to a file buffer in the other window",
      enabled: !!repo,
      run: () => handleSwitchBuffer(true),
    },
    {
      id: "find-file-other-window",
      name: "find-file-other-window",
      aliases: ["find-other", "ff-other"],
      label: "find a file, into the other window",
      enabled: !!repo,
      run: () => handleFind(true),
    },
    {
      id: "test-or-code",
      name: "test-or-code",
      aliases: ["toggle-test", "find-test", "counterpart"],
      label: "from a test to the code it tests, or from code to its test",
      enabled: !!repo,
      run: windowCommand(() => visitCounterpart()),
    },
    {
      id: "test-or-code-other-window",
      name: "test-or-code-other-window",
      aliases: ["toggle-test-other-window", "counterpart-other-window"],
      label: "the code a test tests, or a file's test, in the other window",
      enabled: !!repo,
      run: windowCommand(() => visitCounterpart({ other: true })),
    },
    {
      id: "split-window-right",
      name: "split-window-right",
      aliases: ["vsplit", "split-right"],
      label: "split the window: a new one to the right",
      enabled: !!repo,
      run: windowCommand(() => splitWindow("row")),
    },
    {
      id: "split-window-below",
      name: "split-window-below",
      aliases: ["split", "split-below"],
      label: "split the window: a new one below",
      enabled: !!repo,
      run: windowCommand(() => splitWindow("column")),
    },
    {
      id: "delete-window",
      name: "delete-window",
      aliases: ["close-window"],
      label: "close this window",
      enabled: !!repo,
      run: windowCommand(deleteWindow),
    },
    {
      id: "delete-other-windows",
      name: "delete-other-windows",
      aliases: ["only", "one-window"],
      label: "close every other window",
      enabled: !!repo,
      run: windowCommand(deleteOtherWindows),
    },
    {
      id: "windmove-left",
      name: "windmove-left",
      aliases: [],
      label: "the window to the left (or the file tree)",
      enabled: !!repo,
      run: move("left"),
    },
    {
      id: "windmove-right",
      name: "windmove-right",
      aliases: [],
      label: "the window to the right",
      enabled: !!repo,
      run: move("right"),
    },
    {
      id: "windmove-up",
      name: "windmove-up",
      aliases: [],
      label: "the window above",
      enabled: !!repo,
      run: move("up"),
    },
    {
      id: "windmove-down",
      name: "windmove-down",
      aliases: [],
      label: "the window below",
      enabled: !!repo,
      run: move("down"),
    },
    {
      id: "kill-buffer",
      name: "kill-buffer",
      aliases: ["kill", "close-file"],
      label: "close the file in this window",
      enabled: !!repo,
      run: () => {
        close({ restoreFocus: false });
        killCurrentBuffer();
      },
    },
    {
      id: "previous-buffer",
      name: "previous-buffer",
      aliases: ["prev-buffer"],
      label: "back to what this window showed before (then <left>, <right> keep going)",
      enabled: !!repo,
      run: () => {
        close({ restoreFocus: false });
        stepBuffer("back");
      },
    },
    {
      id: "next-buffer",
      name: "next-buffer",
      aliases: [],
      label: "forward again, to what previous-buffer stepped back from",
      enabled: !!repo,
      run: () => {
        close({ restoreFocus: false });
        stepBuffer("ahead");
      },
    },
    {
      id: "other-window",
      name: "other-window",
      aliases: ["window", "pane"],
      label: "the next window (the file tree first)",
      enabled: !!repo,
      run: handleOtherWindow,
    },
    {
      id: "help",
      name: "help",
      aliases: ["describe-bindings", "keys", "bindings", "cheatsheet"],
      label: "every key binding and command",
      enabled: true,
      run: () => handleHelp(false),
    },
    {
      id: "describe-mode",
      name: "describe-mode",
      aliases: ["mode", "buffer-keys"],
      label: "the current buffer's keys",
      enabled: true,
      run: () => handleHelp(true),
    },
    {
      id: "describe-key",
      name: "describe-key",
      aliases: ["what-key"],
      label: "press a key to see what it runs",
      enabled: true,
      run: handleDescribeKey,
    },
    {
      id: "shrink-tree",
      name: "shrink-window-horizontally",
      aliases: ["shrink-tree", "narrower"],
      label: "narrower file tree",
      buffer: "project",
      enabled: projectMode,
      run: () => {
        close();
        resizeTree(-1);
      },
    },
    {
      id: "enlarge-tree",
      name: "enlarge-window-horizontally",
      aliases: ["enlarge-tree", "wider"],
      label: "wider file tree",
      buffer: "project",
      enabled: projectMode,
      run: () => {
        close();
        resizeTree(1);
      },
    },
    {
      id: "toggle-tree",
      name: "toggle-tree",
      aliases: ["hide-tree", "show-tree", "tree"],
      label: "hide or show the file tree (the viewer alone)",
      buffer: "project",
      enabled: projectMode,
      run: () => {
        close({ restoreFocus: false });
        toggleTree();
      },
    },
    {
      id: "reveal",
      name: "reveal",
      aliases: ["dired-jump", "find-in-tree", "locate"],
      label:
        activeBuffer === "diff"
          ? "the file at the cursor in the file tree"
          : "the current file in the file tree",
      enabled: !!repo,
      run: () => {
        close({ restoreFocus: false });
        revealFile();
      },
    },
    {
      id: "text-scale-increase",
      name: "text-scale-increase",
      aliases: ["bigger", "zoom-in", "font-bigger"],
      label: "bigger text, everywhere",
      enabled: true,
      run: () => {
        close();
        adjustTextScale(1);
      },
    },
    {
      id: "text-scale-decrease",
      name: "text-scale-decrease",
      aliases: ["smaller", "zoom-out", "font-smaller"],
      label: "smaller text, everywhere",
      enabled: true,
      run: () => {
        close();
        adjustTextScale(-1);
      },
    },
    {
      id: "text-scale-reset",
      name: "text-scale-reset",
      aliases: ["reset-text", "zoom-reset"],
      label: "back to the default text size",
      enabled: true,
      run: () => {
        close();
        adjustTextScale(0);
      },
    },
    {
      id: "version",
      name: "version",
      aliases: ["about", "build"],
      label: "which build is running, and when it was built",
      enabled: true,
      run: () => {
        close();
        useUIStore.getState().showFlash(versionLine());
      },
    },
  ];

  // Buffer-scoped commands are only offered in their buffer.
  const visibleCommands = commands.filter(
    (c) => !c.buffer || c.buffer === activeBuffer,
  );

  return { commands: visibleCommands, all: commands };
}
