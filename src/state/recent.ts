import { create } from "zustand";

import type { ProjectLibrary, RememberedRepo } from "../types/repo";

/**
 * The remembered and auto-discovered project library as the backend last answered.
 * Shared by the start screen, `C-x p p` (project switcher), and `M-x project-paths`,
 * so forgetting/ignoring/discovering updates every surface at once.
 */
type RecentState = {
  /** Null until first read. */
  repos: RememberedRepo[] | null;
  /** Full library snapshot (recent + discovered + search roots), null until read. */
  library: ProjectLibrary | null;
  setRepos: (repos: RememberedRepo[]) => void;
  setLibrary: (library: ProjectLibrary) => void;
};

export const useRecentStore = create<RecentState>((set) => ({
  repos: null,
  library: null,
  setRepos: (repos) => set({ repos }),
  setLibrary: (library) =>
    set({
      library,
      repos: library.recent.map((entry) => ({
        path: entry.path,
        name: entry.name,
        lastOpenedAt: entry.lastOpenedAt ?? 0,
        isWorktree: entry.isWorktree,
      })),
    }),
}));
