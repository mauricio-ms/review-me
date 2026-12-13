import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { openRepoByPath } from "../lib/open-repo";
import {
  discoverProjects,
  forgetRepo,
  ignoreDiscoveredProject,
  listProjectLibrary,
  searchProjects,
} from "../lib/tauri";
import { useRecentStore } from "../state/recent";
import { useRepoStore } from "../state/repo";
import { useUIStore } from "../state/ui";
import type { ProjectEntry, ProjectLibrary, ProjectMatch } from "../types/repo";
import NeoPicker from "./NeoPicker";

const SEARCH_LIMIT = 80;

type PickerRow =
  | { kind: "project"; match: ProjectMatch }
  | { kind: "openDir" };

function toMatch(entry: ProjectEntry): ProjectMatch {
  return {
    path: entry.path,
    name: entry.name,
    displayPath: entry.displayPath,
    recent: entry.recent,
    lastOpenedAt: entry.lastOpenedAt,
    isWorktree: entry.isWorktree,
    score: 0,
    indices: [],
  };
}

/** Highlight fuzzy-matched characters in a slice starting at character `offset`. */
function highlight(text: string, offset: number, hit: Set<number>) {
  if (hit.size === 0) return text;
  return [...text].map((ch, i) =>
    hit.has(offset + i) ? (
      <b key={i} className="fz-hit">
        {ch}
      </b>
    ) : (
      <span key={i}>{ch}</span>
    ),
  );
}

/** Split `displayPath` into its parent folders (including trailing `/`) and name. */
function splitDisplayPath(match: ProjectMatch): { dir: string; name: string; cut: number } {
  const slash = match.displayPath.lastIndexOf("/");
  if (slash < 0) return { dir: "", name: match.displayPath || match.name, cut: 0 };
  const dirPart = match.displayPath.slice(0, slash + 1);
  const cut = [...dirPart].length;
  const chars = [...match.displayPath];
  const name = chars.slice(cut).join("") || match.name;
  return { dir: dirPart, name, cut };
}

export default function RecentReposHost() {
  const open = useUIStore((s) => s.picker === "recentRepos");
  const closePicker = useUIStore((s) => s.closePicker);
  const openPicker = useUIStore((s) => s.openPicker);
  const requestFocus = useUIStore((s) => s.requestFocus);
  const showFlash = useUIStore((s) => s.showFlash);
  const currentRepoPath = useRepoStore((s) => s.repoPath);

  const library = useRecentStore((s) => s.library);
  const setLibrary = useRecentStore((s) => s.setLibrary);

  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<ProjectMatch[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const searchTicket = useRef(0);

  const refreshSearch = useCallback(async (q: string) => {
    const trimmed = q.trim();
    if (!trimmed) {
      setMatches(null);
      return;
    }
    const ticket = ++searchTicket.current;
    try {
      const next = await searchProjects(trimmed, SEARCH_LIMIT);
      if (ticket === searchTicket.current) setMatches(next);
    } catch (e) {
      if (ticket === searchTicket.current) setError(String(e));
    }
  }, []);

  const applyLibrary = useCallback(
    (next: ProjectLibrary, currentQuery: string) => {
      setLibrary(next);
      if (currentQuery.trim()) void refreshSearch(currentQuery);
    },
    [refreshSearch, setLibrary],
  );

  // Open instantaneously from cached library; quietly rescan search roots if any exist.
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setQuery("");
    setMatches(null);
    setError(null);
    void listProjectLibrary()
      .then((cached) => {
        if (cancelled) return;
        setLibrary(cached);
        if (cached.searchPaths.length === 0) return;
        setScanning(true);
        return discoverProjects()
          .then((fresh) => {
            if (!cancelled) setLibrary(fresh);
          })
          .catch(() => {})
          .finally(() => {
            if (!cancelled) setScanning(false);
          });
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [open, setLibrary]);

  // Re-run fuzzy search whenever query or library changes while searching.
  useEffect(() => {
    if (!open) return;
    const trimmed = query.trim();
    if (!trimmed) {
      searchTicket.current += 1;
      setMatches(null);
      return;
    }
    void refreshSearch(trimmed);
  }, [open, query, library, refreshSearch]);

  const close = useCallback(() => {
    closePicker();
    requestFocus();
  }, [closePicker, requestFocus]);

  const openSelected = useCallback(
    async (match: ProjectMatch) => {
      if (busy) return;
      setBusy(true);
      setError(null);
      try {
        await openRepoByPath(match.path);
        close();
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
    },
    [busy, close],
  );

  const dismiss = useCallback(
    async (row: PickerRow | undefined) => {
      if (!row || row.kind !== "project" || busy) return;
      setError(null);
      try {
        if (row.match.recent) {
          await forgetRepo(row.match.path);
          const next = await listProjectLibrary();
          applyLibrary(next, query);
        } else {
          const next = await ignoreDiscoveredProject(row.match.path);
          applyLibrary(next, query);
        }
      } catch (e) {
        setError(String(e));
      }
    },
    [applyLibrary, busy, query],
  );

  const rescan = useCallback(async () => {
    if (scanning) return;
    if ((library?.searchPaths.length ?? 0) === 0) {
      showFlash("No search paths configured — use M-x project-paths to add one");
      return;
    }
    setScanning(true);
    setError(null);
    try {
      const next = await discoverProjects();
      applyLibrary(next, query);
      const total = next.recent.length + next.discovered.length;
      showFlash(
        `Scanned ${next.searchPaths.length} search ${next.searchPaths.length === 1 ? "path" : "paths"} (${total} ${total === 1 ? "project" : "projects"})`,
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setScanning(false);
    }
  }, [applyLibrary, library?.searchPaths.length, query, scanning, showFlash]);

  const trimmed = query.trim();
  const rows = useMemo<PickerRow[]>(() => {
    if (trimmed) {
      const items: PickerRow[] = (matches ?? []).map((match) => ({ kind: "project", match }));
      const needle = trimmed.toLowerCase();
      if ("... (choose a dir)".includes(needle) || "… (choose a dir)".includes(needle)) {
        items.push({ kind: "openDir" });
      }
      return items;
    }
    const items: PickerRow[] = [];
    for (const entry of library?.recent ?? []) {
      items.push({ kind: "project", match: toMatch(entry) });
    }
    for (const entry of library?.discovered ?? []) {
      items.push({ kind: "project", match: toMatch(entry) });
    }
    items.push({ kind: "openDir" });
    return items;
  }, [library, matches, trimmed]);

  if (!open) return null;

  const hasSearchPaths = (library?.searchPaths.length ?? 0) > 0;

  const footer = busy
    ? "opening…"
    : scanning
      ? "scanning search paths…"
      : error
        ? error
        : hasSearchPaths
          ? "RET open · C-d forget/hide · M-r rescan · C-g quit"
          : "RET open · C-d forget · M-x project-paths to discover · C-g quit";

  return (
    <NeoPicker<PickerRow>
      open={open}
      className="fuzzy-finder projects-picker"
      title="Select project"
      query={query}
      onQueryChange={setQuery}
      rows={rows}
      rowKey={(row) =>
        row.kind === "project" ? row.match.path : `action:${row.kind}`
      }
      rowClassName={(row) => (row.kind === "project" ? "project-row" : "project-action-row")}
      onActivate={(row) => {
        if (row.kind === "openDir") openPicker("openRepo");
        else void openSelected(row.match);
      }}
      onClose={close}
      renderCount={(s, t) => {
        if (trimmed) return t === 0 ? "0" : `${s + 1}/${t}`;
        const projectTotal = (library?.recent.length ?? 0) + (library?.discovered.length ?? 0);
        return projectTotal;
      }}
      footer={footer}
      emptyText={trimmed ? "no matching projects" : "nothing here yet"}
      onExtraKeyDown={(e, { selected }) => {
        if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "d") {
          e.preventDefault();
          void dismiss(rows[selected]);
          return true;
        }
        if (e.altKey && !e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "r") {
          e.preventDefault();
          void rescan();
          return true;
        }
        return false;
      }}
      renderRow={(row) => {
        if (row.kind === "openDir") {
          return <span className="neo-name">... (choose a dir)</span>;
        }
        const { match } = row;
        const { dir, name, cut } = splitDisplayPath(match);
        const hit = new Set(match.indices);
        const isCurrent = currentRepoPath === match.path;
        return (
          <>
            <span className="fz-name project-name">
              <span className="project-name-text">{highlight(name, cut, hit)}</span>
              {match.isWorktree && <span className="project-badge">worktree</span>}
              {isCurrent && <span className="project-badge is-current">open</span>}
            </span>
            <span className="fz-dir" title={match.path}>
              <bdi>{highlight(dir, 0, hit)}</bdi>
            </span>
          </>
        );
      }}
    />
  );
}
