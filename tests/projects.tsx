import { afterEach, assert, beforeEach, calls, equal, mock, run, test, waitFor } from "./support";
import { resetState } from "./fixtures";
import { createRoot, type Root } from "react-dom/client";
import AppShell from "../src/components/AppShell";
import { useUIStore } from "../src/state/ui";
import type { ProjectLibrary, ProjectMatch } from "../src/types/repo";

let root: Root | null = null;
let parent: HTMLDivElement | null = null;

function sampleLibrary(patch: Partial<ProjectLibrary> = {}): ProjectLibrary {
  return {
    recent: [
      {
        path: "/home/u/dev/review-me",
        name: "review-me",
        displayPath: "~/dev/review-me",
        recent: true,
        lastOpenedAt: 1_700_000_000_000,
        isWorktree: false,
      },
    ],
    discovered: [
      {
        path: "/home/u/dev/review-me-wt",
        name: "review-me-wt",
        displayPath: "~/dev/review-me-wt",
        recent: false,
        lastOpenedAt: null,
        isWorktree: true,
      },
      {
        path: "/home/u/work/billing-api",
        name: "billing-api",
        displayPath: "~/work/billing-api",
        recent: false,
        lastOpenedAt: null,
        isWorktree: false,
      },
    ],
    searchPaths: [
      {
        path: "/home/u/dev",
        displayPath: "~/dev",
        maxDepth: 3,
        projectCount: 2,
      },
    ],
    lastScannedAt: 1_700_000_000_000,
    ...patch,
  };
}

beforeEach(() => {
  resetState();
});

afterEach(() => {
  root?.unmount();
  root = null;
  parent?.remove();
  parent = null;
  resetState();
});

async function mount() {
  parent = document.body.appendChild(document.createElement("div"));
  parent.className = "fixture";
  root = createRoot(parent);
  root.render(<AppShell />);
  await waitFor(() => document.querySelector(".app-shell"));
}

function key(k: string, mods: KeyboardEventInit = {}, target: Element | null = document.activeElement) {
  assert(target);
  target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
}

function type(input: HTMLInputElement, value: string) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

test("C-x p p lists projects cleanly without group headers or icons and fuzzy-searches globally", async () => {
  const lib = sampleLibrary();
  mock("list_project_library", () => lib);
  mock("discover_projects", () => lib);
  mock("search_projects", ({ query }) => {
    equal(query, "bill");
    const hit: ProjectMatch = {
      path: "/home/u/work/billing-api",
      name: "billing-api",
      displayPath: "~/work/billing-api",
      recent: false,
      lastOpenedAt: null,
      isWorktree: false,
      score: 120,
      indices: [7, 8, 9, 10],
    };
    return [hit];
  });

  await mount();
  useUIStore.getState().openPicker("recentRepos");
  await waitFor(() => document.querySelectorAll(".projects-picker .project-row").length === 3);

  equal(document.querySelector(".projects-picker .mb-prompt")?.textContent, "Select project:");
  equal(document.querySelectorAll(".projects-picker .neo-group").length, 0);
  equal(document.querySelectorAll(".projects-picker .neo-icon").length, 0);

  const projectNames = [...document.querySelectorAll(".projects-picker .project-name-text")].map(
    (el) => el.textContent,
  );
  equal(projectNames, ["review-me", "review-me-wt", "billing-api"]);

  const actionRows = [...document.querySelectorAll(".projects-picker .project-action-row .neo-name")].map(
    (el) => el.textContent,
  );
  equal(actionRows, ["... (choose a dir)"]);

  const badges = [...document.querySelectorAll(".projects-picker .project-badge")].map((el) => el.textContent);
  equal(badges, ["worktree"]);

  const input = document.querySelector<HTMLInputElement>("#picker-input");
  assert(input);
  equal(input.getAttribute("placeholder"), null);
  type(input, "bill");

  await waitFor(() => document.querySelectorAll(".projects-picker .project-row").length === 1);
  equal(document.querySelectorAll(".projects-picker .neo-group").length, 0);
  const hits = [...document.querySelectorAll(".projects-picker .fz-hit")].map((el) => el.textContent).join("");
  equal(hits, "bill");
});

test("C-d forgets recent repos and hides discovered projects; M-r rescans", async () => {
  let lib = sampleLibrary();
  mock("list_project_library", () => lib);
  mock("discover_projects", () => lib);
  mock("forget_repo", ({ path }) => {
    equal(path, "/home/u/dev/review-me");
    lib = sampleLibrary({
      recent: [],
      discovered: [
        {
          path: "/home/u/dev/review-me",
          name: "review-me",
          displayPath: "~/dev/review-me",
          recent: false,
          lastOpenedAt: null,
          isWorktree: false,
        },
        ...lib.discovered,
      ],
    });
    return [];
  });
  mock("ignore_discovered_project", ({ path }) => {
    equal(path, "/home/u/dev/review-me");
    lib = { ...lib, discovered: lib.discovered.filter((d) => d.path !== path) };
    return lib;
  });

  await mount();
  useUIStore.getState().openPicker("recentRepos");
  await waitFor(
    () =>
      document.querySelector(".projects-picker .neo-row.is-selected") &&
      document.activeElement === document.querySelector(".projects-picker #picker-input"),
  );

  // First row is the recent repo: C-d forgets it (falls back to discovered).
  const beforeLists = calls.filter((c) => c.command === "list_project_library").length;
  key("d", { ctrlKey: true });
  await waitFor(() => calls.some((c) => c.command === "forget_repo"));
  await waitFor(() => calls.filter((c) => c.command === "list_project_library").length > beforeLists);

  // Now first row is discovered: C-d ignores it.
  key("d", { ctrlKey: true });
  await waitFor(() => calls.some((c) => c.command === "ignore_discovered_project"));
  await waitFor(() => document.querySelectorAll(".projects-picker .project-row").length === 2);

  const beforeScans = calls.filter((c) => c.command === "discover_projects").length;
  key("r", { altKey: true });
  await waitFor(() => calls.filter((c) => c.command === "discover_projects").length === beforeScans + 1);
});

test("project-paths adjusts depth, removes roots, and adds a new root via folder browser", async () => {
  let lib = sampleLibrary();
  mock("list_project_library", () => lib);
  mock("discover_projects", () => lib);
  mock("set_project_search_path_depth", ({ path, maxDepth }) => {
    equal(path, "/home/u/dev");
    lib = {
      ...lib,
      searchPaths: lib.searchPaths.map((s) => (s.path === path ? { ...s, maxDepth: Number(maxDepth) } : s)),
    };
    return lib;
  });
  mock("remove_project_search_path", ({ path }) => {
    lib = { ...lib, searchPaths: lib.searchPaths.filter((s) => s.path !== path), discovered: [] };
    return lib;
  });
  mock("list_file_system_entries", () => ({
    path: "/home/u",
    parent: "/home",
    isRepo: false,
    entries: [{ name: "code", path: "/home/u/code", isSymlink: false, kind: "directory", isRepo: false }],
  }));
  mock("add_project_search_path", ({ path }) => {
    equal(path, "/home/u/code");
    lib = {
      ...lib,
      searchPaths: [{ path: "/home/u/code", displayPath: "~/code", maxDepth: 3, projectCount: 1 }],
    };
    return lib;
  });

  await mount();
  useUIStore.getState().openPicker("projectPaths");
  await waitFor(
    () =>
      document.querySelector(".project-paths-picker .neo-detail")?.textContent?.includes("depth 3") &&
      document.activeElement === document.querySelector(".project-paths-picker #picker-input"),
  );

  // '+' increases depth to 4.
  key("+");
  await waitFor(() => document.querySelector(".project-paths-picker .neo-detail")?.textContent?.includes("depth 4"));

  // 'C-d' removes the selected root.
  key("d", { ctrlKey: true });
  await waitFor(() => calls.some((c) => c.command === "remove_project_search_path"));
  await waitFor(() => document.querySelectorAll(".project-paths-picker .neo-row").length === 1);

  // RET on "add search path…" opens the folder picker in addSearchPath mode.
  key("Enter");
  await waitFor(() => useUIStore.getState().picker === "addSearchPath");
  await waitFor(
    () =>
      document.querySelector(".open-repo .neo-row.is-selected .neo-name")?.textContent === "code" &&
      document.activeElement === document.querySelector(".open-repo #picker-input"),
  );

  // RET on "code" adds it as a search root and returns to projectPaths.
  key("Enter");
  await waitFor(() => useUIStore.getState().picker === "projectPaths");
  await waitFor(() => document.querySelector(".project-paths-picker .neo-name")?.textContent === "~/code");
});

test("the folder picker hides dot-folders until the filter starts with a dot", async () => {
  mock("list_project_library", () => sampleLibrary());
  const dir = (name: string) => ({ name, path: `/home/u/${name}`, isSymlink: false, kind: "directory", isRepo: false });
  mock("list_file_system_entries", () => ({
    path: "/home/u", parent: "/home", isRepo: false,
    entries: [dir(".cache"), dir(".local"), dir("code"), dir("my.notes")],
  }));
  mock("add_project_search_path", () => sampleLibrary());
  mock("discover_projects", () => sampleLibrary());

  await mount();
  useUIStore.getState().openPicker("addSearchPath");
  const input = () => document.querySelector<HTMLInputElement>(".open-repo #picker-input");
  const names = () => Array.from(document.querySelectorAll(".open-repo .neo-row .neo-name"), (n) => n.textContent);
  await waitFor(() => names().includes("code") && document.activeElement === input());
  equal(names(), ["add this directory", "..", "code", "my.notes"]);
  assert(document.querySelector(".open-repo")?.textContent?.includes(". hidden"), "the footer doesn't say how to show them");

  // A dot in the middle still matches only visible names; a leading dot shows the hidden.
  type(input()!, "notes");
  await waitFor(() => names().length === 3);
  equal(names(), ["add this directory", "..", "my.notes"]);
  type(input()!, ".");
  await waitFor(() => names().includes(".local"));
  equal(names(), ["add this directory", "..", ".cache", ".local", "my.notes"]);
  type(input()!, ".loca");
  await waitFor(() => names().length === 3);
  equal(names(), ["add this directory", "..", ".local"]);

  key("Enter");
  await waitFor(() => calls.some((c) => c.command === "add_project_search_path"));
  equal(calls.find((c) => c.command === "add_project_search_path")?.args, { path: "/home/u/.local", maxDepth: null });
  await waitFor(() => useUIStore.getState().picker === "projectPaths");
});

test("start screen falls back to discovered projects and '/' opens the global project switcher", async () => {
  const lib = sampleLibrary({ recent: [] });
  mock("list_project_library", () => lib);
  mock("discover_projects", () => lib);

  await mount();
  await waitFor(() => document.querySelector("#startup-recent")?.textContent === "Discovered projects");
  equal(document.querySelectorAll(".startup-repo").length, 2);

  // Pressing '/' on the start screen opens the unified project switcher.
  const dashboard = document.querySelector(".startup-dashboard");
  assert(dashboard);
  key("/", {}, dashboard);
  await waitFor(() => useUIStore.getState().picker === "recentRepos");
});

run();
