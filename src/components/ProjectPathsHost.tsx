import { useCallback, useEffect, useMemo, useState } from "react";

import { fileIcon } from "../lib/file-icons";
import {
  discoverProjects,
  listProjectLibrary,
  removeProjectSearchPath,
  setProjectSearchPathDepth,
} from "../lib/tauri";
import { useRecentStore } from "../state/recent";
import { useUIStore } from "../state/ui";
import type { SearchPathEntry } from "../types/repo";
import NeoPicker from "./NeoPicker";

const MIN_DEPTH = 1;
const MAX_DEPTH = 8;

type PathRow =
  | { kind: "root"; entry: SearchPathEntry }
  | { kind: "add" };

export default function ProjectPathsHost() {
  const open = useUIStore((s) => s.picker === "projectPaths");
  const closePicker = useUIStore((s) => s.closePicker);
  const openPicker = useUIStore((s) => s.openPicker);
  const requestFocus = useUIStore((s) => s.requestFocus);
  const showFlash = useUIStore((s) => s.showFlash);

  const library = useRecentStore((s) => s.library);
  const setLibrary = useRecentStore((s) => s.setLibrary);

  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setQuery("");
    setError(null);
    void listProjectLibrary()
      .then((lib) => {
        if (!cancelled) setLibrary(lib);
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [open, setLibrary]);

  const close = useCallback(() => {
    closePicker();
    requestFocus();
  }, [closePicker, requestFocus]);

  const adjustDepth = useCallback(
    async (entry: SearchPathEntry, delta: number) => {
      const nextDepth = Math.min(MAX_DEPTH, Math.max(MIN_DEPTH, entry.maxDepth + delta));
      if (nextDepth === entry.maxDepth || busy) return;
      setBusy(true);
      setError(null);
      try {
        const updated = await setProjectSearchPathDepth(entry.path, nextDepth);
        setLibrary(updated);
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
    },
    [busy, setLibrary],
  );

  const removeRoot = useCallback(
    async (entry: SearchPathEntry) => {
      if (busy) return;
      setBusy(true);
      setError(null);
      try {
        const updated = await removeProjectSearchPath(entry.path);
        setLibrary(updated);
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
    },
    [busy, setLibrary],
  );

  const rescan = useCallback(async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await discoverProjects();
      setLibrary(updated);
      const total = updated.recent.length + updated.discovered.length;
      showFlash(`Discovered ${total} ${total === 1 ? "project" : "projects"}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, [busy, setLibrary, showFlash]);

  const needle = query.trim().toLowerCase();
  const rows = useMemo<PathRow[]>(() => {
    const roots = (library?.searchPaths ?? []).filter(
      (entry) =>
        !needle ||
        entry.displayPath.toLowerCase().includes(needle) ||
        entry.path.toLowerCase().includes(needle),
    );
    return [
      ...roots.map((entry): PathRow => ({ kind: "root", entry })),
      { kind: "add" },
    ];
  }, [library?.searchPaths, needle]);

  if (!open) return null;

  const folder = fileIcon("", true);
  const footer = busy
    ? "scanning…"
    : error
      ? error
      : "+/- depth · C-d remove · M-r rescan · RET add · C-g quit";

  return (
    <NeoPicker<PathRow>
      open={open}
      className="project-paths-picker"
      title="Project search paths"
      query={query}
      onQueryChange={setQuery}
      placeholder="filter search paths…"
      rows={rows}
      rowKey={(row) => (row.kind === "root" ? row.entry.path : "action:add")}
      onActivate={(row) => {
        if (row.kind === "add") openPicker("addSearchPath");
        else void rescan();
      }}
      onClose={close}
      renderCount={() => library?.searchPaths.length ?? 0}
      footer={footer}
      emptyText="no search paths configured"
      onExtraKeyDown={(e, { selected }) => {
        const row = rows[selected];
        if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "d") {
          if (row?.kind === "root") {
            e.preventDefault();
            void removeRoot(row.entry);
            return true;
          }
        }
        if (e.altKey && !e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "r") {
          e.preventDefault();
          void rescan();
          return true;
        }
        if (!e.ctrlKey && !e.metaKey && !e.altKey && query === "" && row?.kind === "root") {
          if (e.key === "+" || e.key === "=") {
            e.preventDefault();
            void adjustDepth(row.entry, 1);
            return true;
          }
          if (e.key === "-") {
            e.preventDefault();
            void adjustDepth(row.entry, -1);
            return true;
          }
        }
        return false;
      }}
      renderRow={(row) => {
        if (row.kind === "add") {
          return (
            <>
              <span className="neo-icon">+</span>
              <span className="neo-name">add search path…</span>
              <span className="neo-detail">pick a directory to scan for git repos</span>
            </>
          );
        }
        const { entry } = row;
        return (
          <>
            <span className="neo-icon" style={{ color: folder.color }}>
              {folder.glyph}
            </span>
            <span className="neo-name" title={entry.path}>
              {entry.displayPath}
            </span>
            <span className="neo-detail">
              depth {entry.maxDepth} · {entry.projectCount}{" "}
              {entry.projectCount === 1 ? "project" : "projects"}
            </span>
          </>
        );
      }}
    />
  );
}
