import { useEffect, useRef, useState } from "react";

import { dispatchKey, type KeyHandler } from "../lib/key-dispatch";
import { KEYMAP, type StartAction } from "../lib/keymap";
import { openRepoByPath } from "../lib/open-repo";
import { discoverProjects, listProjectLibrary } from "../lib/tauri";
import { timeAgo } from "../lib/time";
import { versionLine } from "../lib/version";
import { useRecentStore } from "../state/recent";
import { useUIStore } from "../state/ui";
import type { ProjectEntry } from "../types/repo";

const GLASS_GLYPH = [
  "011110000",
  "110011000",
  "100001000",
  "100001000",
  "110011000",
  "011111000",
  "000011100",
  "000001110",
  "000000110",
] as const;

function PixelGlyph({
  glyph,
  className,
}: {
  glyph: readonly string[];
  className?: string;
}) {
  const columns = glyph[0]?.length ?? 0;

  return (
    <span
      className={`startup-pixel-glyph ${className ?? ""}`}
      style={{
        gridTemplateColumns: `repeat(${columns}, var(--startup-logo-pixel))`,
        gridTemplateRows: `repeat(${glyph.length}, var(--startup-logo-pixel))`,
      }}
    >
      {glyph.map((row, rowIndex) =>
        Array.from(row).map((cell, columnIndex) => (
          <span
            key={`${rowIndex}-${columnIndex}`}
            className={`startup-logo-pixel ${cell === "1" ? "is-on" : ""}`}
          />
        )),
      )}
    </span>
  );
}

// 5×7 pixel glyphs for the wordmark, drawn in the same grid style as the logo
// mark so the title reads as pixel-art rather than a system font.
const PIXEL_FONT: Record<string, readonly string[]> = {
  r: ["00000", "00000", "10100", "11000", "10000", "10000", "10000"],
  e: ["00000", "00000", "01110", "10001", "11111", "10000", "01110"],
  v: ["00000", "00000", "10001", "10001", "10001", "01010", "00100"],
  i: ["00100", "00000", "00100", "00100", "00100", "00100", "00100"],
  w: ["00000", "00000", "10001", "10001", "10101", "10101", "01010"],
  m: ["00000", "00000", "11111", "10101", "10101", "10101", "10101"],
  "-": ["00000", "00000", "00000", "00000", "01110", "00000", "00000"],
  " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
};

function PixelWord({ text, className }: { text: string; className?: string }) {
  return (
    <span
      className={`startup-pixel-word ${className ?? ""}`}
      role="img"
      aria-label={text}
    >
      {Array.from(text).map((char, index) => (
        <PixelGlyph key={index} glyph={PIXEL_FONT[char] ?? PIXEL_FONT[" "]} />
      ))}
    </span>
  );
}

/** Most recent first; the start screen lists this many (1–9 open them directly). */
const PROJECTS_SHOWN = 9;

/**
 * The start screen: recent repositories (or discovered projects if none have been
 * opened yet), ready to open from the keyboard, and the keys that lead everywhere else.
 */
export default function StartupDashboard() {
  const focusRequest = useUIStore((s) => s.focusRequest);
  const openPicker = useUIStore((s) => s.openPicker);
  // Shared with `C-x p p` and `M-x project-paths`, so changes update this screen at once.
  const library = useRecentStore((s) => s.library);
  const setLibrary = useRecentStore((s) => s.setLibrary);

  const showingDiscovered =
    library !== null && library.recent.length === 0 && library.discovered.length > 0;
  const projects: ProjectEntry[] | null = library
    ? (showingDiscovered ? library.discovered : library.recent).slice(0, PROJECTS_SHOWN)
    : null;
  const discoveredCount = library?.discovered.length ?? 0;

  const [cursor, setCursor] = useState(0);
  const [opening, setOpening] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let cancelled = false;
    listProjectLibrary()
      .then((cached) => {
        if (cancelled) return;
        setLibrary(cached);
        if (cached.searchPaths.length === 0) return;
        void discoverProjects()
          .then((fresh) => {
            if (!cancelled) setLibrary(fresh);
          })
          .catch(() => {});
      })
      .catch((e) => {
        if (!cancelled) setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [setLibrary]);

  useEffect(() => {
    rootRef.current?.focus({ preventScroll: true });
  }, [focusRequest]);

  const open = async (repo: ProjectEntry | undefined) => {
    if (!repo || opening) return false;
    setOpening(repo.path);
    setError(null);
    try {
      await openRepoByPath(repo.path);
    } catch (e) {
      setError(String(e));
      setOpening(null);
    }
  };

  const count = projects?.length ?? 0;
  // Forgetting the last rows can leave the cursor past the end.
  const at = Math.min(cursor, Math.max(0, count - 1));
  const handlers: Record<StartAction, KeyHandler> = {
    down: () => setCursor(Math.min(at + 1, Math.max(0, count - 1))),
    up: () => setCursor(Math.max(0, at - 1)),
    open: () => void open(projects?.[at]),
    "open-nth": (keys) => {
      const repo = projects?.[Number(keys) - 1];
      if (!repo) return false;
      setCursor(Number(keys) - 1);
      void open(repo);
    },
    search: () => openPicker("recentRepos"),
  };

  return (
    <div
      ref={rootRef}
      className="startup-dashboard"
      tabIndex={-1}
      onKeyDown={(e) => dispatchKey("start", e, KEYMAP.start, handlers)}
    >
      <div className="startup-inner">
        <div className="startup-logo">
          <span className="startup-logo-mark" aria-hidden="true">
            <PixelGlyph glyph={GLASS_GLYPH} className="startup-logo-glass" />
          </span>
          <PixelWord text="review-me" className="startup-logo-word" />
        </div>

        <section className="startup-section" aria-labelledby="startup-recent">
          <div className="startup-section-head">
            <h2 id="startup-recent">
              {showingDiscovered ? "Discovered projects" : "Recent repositories"}
            </h2>
            {count > 0 && (
              <span>
                j/k move · RET open · 1–{count} open by number
                {!showingDiscovered && discoveredCount > 0
                  ? ` · +${discoveredCount} discovered (/)`
                  : ""}
              </span>
            )}
          </div>
          {projects === null && !error && <div className="startup-empty">loading…</div>}
          {projects !== null && count === 0 && (
            <div className="startup-empty">
              nothing opened yet — M-x open to pick one, or M-x project-paths to discover projects
            </div>
          )}
          {projects?.map((repo, index) => (
            <div
              key={repo.path}
              className={`startup-repo${index === at ? " is-selected" : ""}`}
              onClick={() => {
                setCursor(index);
                void open(repo);
              }}
            >
              <span className="startup-repo-n">{index + 1}</span>
              <span className="startup-repo-where">
                <span className="startup-repo-name">
                  {repo.name}
                  {repo.isWorktree && <span className="project-badge">worktree</span>}
                </span>
                <span className="startup-repo-path">{repo.displayPath}</span>
              </span>
              <span className="startup-repo-when">
                {opening === repo.path
                  ? "opening…"
                  : repo.lastOpenedAt != null
                    ? timeAgo(repo.lastOpenedAt / 1000)
                    : ""}
              </span>
            </div>
          ))}
          {error && <div className="startup-error">{error}</div>}
        </section>

        <section className="startup-section" aria-labelledby="startup-start">
          <div className="startup-section-head">
            <h2 id="startup-start">Start</h2>
          </div>
          <div className="startup-keys">
            <kbd>C-x p p</kbd>
            <span>fuzzy search projects (or press / here)</span>
            <kbd>M-x project-paths</kbd>
            <span>configure directories to auto-discover git projects</span>
            <kbd>M-x open</kbd>
            <span>open a repository from disk</span>
            <kbd>M-x</kbd>
            <span>every command, by name</span>
            <kbd>C-h b</kbd>
            <span>every key binding</span>
          </div>
        </section>

        <div className="startup-version">{versionLine()}</div>
      </div>
    </div>
  );
}
