import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { LanguageDescription } from "@codemirror/language";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { getCM, vim } from "@replit/codemirror-vim";
import CodeMirror from "@uiw/react-codemirror";

import { vimEscapeKeymap, vimNavKeymap } from "../editor/cm-shared";
import { diffMarks, setDeletedFile, setDiffMarks } from "../editor/diff-marks";
import { flagDecorations, setFlagLines } from "../editor/flag-decorations";
import { gruberDarkerTheme } from "../editor/gruber-darker";
import { jsdocHighlight } from "../editor/jsdoc";
import { languages } from "../editor/languages";
import { markdownView } from "../editor/markdown-view";
import { occurrenceHighlight } from "../editor/occurrences";
import { overviewRuler } from "../editor/overview-ruler";
import { previewLocation, setPreviewLocation } from "../editor/preview-location";
import { swiperHighlight } from "../editor/swiper";
import { viewerKeymap } from "../editor/viewer-keymap";
import { defineNavVim } from "../editor/vim-nav";
import { visualLines } from "../editor/visual-lines";
import { xrefClick } from "../editor/xref-click";
import { clipboardYank } from "../editor/yank";
import { isSvgPath, pictureChange, svgPicture } from "../lib/images";
import { isMarkdownPath } from "../lib/markdown";
import { changeBlocks, changeForFile, deletionForFile } from "../lib/project-diff";
import { sideRead } from "../lib/project-review";
import { occurrenceLookup } from "../lib/xref";
import {
  applyPosition,
  positionOf,
  registerFileView,
  savePosition,
  topLine,
} from "../lib/project-view";
import { bufferOnScreen, useFilesStore } from "../state/files";
import { useProjectStore } from "../state/project";
import type { PickerPreview } from "../state/picker-preview";
import { useRepoStore } from "../state/repo";
import { useTagsStore } from "../state/tags";
import { useUIStore, type VimMode } from "../state/ui";
import { useWindowStore, type FileBufferId, type WindowId } from "../state/windows";
import { isExternalSource } from "../types/repo";
import ImageView from "./ImageView";
import PathLabel from "./PathLabel";

// Identity-stable: the CodeMirror wrapper reconfigures whenever this object changes.
// No search keymap: its `C-f` panel would shadow vim's page down, and `C-s` (Swiper)
// is the search.
const BASIC_SETUP = {
  lineNumbers: true,
  foldGutter: false,
  highlightActiveLine: true,
  highlightSelectionMatches: true,
  searchKeymap: false,
};

const VIM_MODE_MAP: Record<string, VimMode> = {
  normal: "normal",
  insert: "insert",
  visual: "visual",
  replace: "replace",
};

/**
 * Remember where window `win` stands in `buffer` as the reader moves and scrolls, so
 * coming back to the buffer — in this window — finds the same place. A document change
 * is a re-read (a refresh), not the reader moving; it keeps the place it had.
 */
function trackPosition(win: WindowId, buffer: FileBufferId): Extension {
  let frame: number | null = null;
  const save = (view: EditorView) => {
    const head = view.state.selection.main.head;
    const line = view.state.doc.lineAt(head);
    savePosition(win, buffer, { line: line.number, col: head - line.from, top: topLine(view) });
    useUIStore.getState().setFileLine(win, buffer, line.number);
  };
  return [
    EditorView.updateListener.of((update) => {
      if (update.selectionSet && !update.docChanged) save(update.view);
    }),
    EditorView.domEventHandlers({
      scroll: (_event, view) => {
        if (frame != null) return;
        frame = requestAnimationFrame(() => {
          frame = null;
          save(view);
        });
      },
    }),
  ];
}

/**
 * One window's view of a file buffer: the path line, then the file read-only in
 * CodeMirror with vim, its syntax (Markdown rendered in place), its changes in the
 * comparison under review, and its flags. Keyed by buffer, so each buffer gets a fresh editor that opens at the place
 * this window left it — and a preview that gets opened keeps the one it has.
 */
export default function FileView({ win, bufferId, peek }: { win: WindowId; bufferId: FileBufferId; peek?: PickerPreview }) {
  const transient = peek != null;
  const stored = useFilesStore((s) => bufferOnScreen(s, bufferId));
  const buffer = peek?.buffer ?? stored;
  // The tree's cursor is on it: shown here, not open yet.
  const preview = useWindowStore((s) => s.preview?.win === win && s.preview.key === bufferId);
  const diff = useRepoStore((s) => s.diff);
  const flags = useTagsStore((s) => s.flags);
  const changedOnly = useProjectStore((s) => s.filter === "changed");
  const diffHighlight = useUIStore((s) => s.diffHighlight);
  const windowFocused = useWindowStore((s) => s.selected === win && !s.treeFocused);
  const modalDepth = useUIStore((s) => s.modalDepth);
  const focused = windowFocused && modalDepth === 0 && !peek;
  const focusRequest = useUIStore((s) => s.focusRequest);
  const rawMarkup = useFilesStore((s) => s.rawMarkup.has(bufferId));
  const setVimMode = useUIStore((s) => s.setVimMode);

  // The view exists only once CodeMirror has mounted — after this component's first
  // effects — so it's state: every effect below re-runs when it arrives.
  const [view, setView] = useState<EditorView | null>(null);
  const [langExt, setLangExt] = useState<Extension | null>(null);

  const path = buffer?.path ?? null;
  // Markdown renders in place, unless asked for its raw text.
  const rendered = path != null && isMarkdownPath(path) && !rawMarkup;
  const source = buffer?.source;
  const external = source != null && isExternalSource(source);
  const content = buffer?.content ?? null;
  // An image shows as its picture: a raster one as read, an SVG drawn from its text —
  // unless asked for its source, or previewed at a line (a search's hit), which only the
  // source has.
  const svg = path != null && isSvgPath(path) && !rawMarkup && !peek?.position.center;
  const svgImage = useMemo(() => (svg && content != null ? svgPicture(content) : null), [svg, content]);
  const picture = buffer?.image ?? svgImage;
  const imageChange = useMemo(
    () => (!external && picture && source && path ? pictureChange(diff, source, path) : null),
    [diff, external, path, picture, source],
  );
  // This file's changes in the comparison on screen, as the viewer marks them.
  const change = useMemo(
    () => (!external && source ? changeForFile(diff, source, path) : null),
    [diff, external, path, source],
  );
  const blocks = useMemo(() => (change ? changeBlocks(change) : []), [change]);
  // Or the file as it was, when the comparison deletes it.
  const deletion = useMemo(
    () => (!external && source ? deletionForFile(diff, source, path) : null),
    [diff, external, path, source],
  );
  const deleted = deletion != null;

  // The viewer's vim mappings (`q` quits the window) are global to vim: defined once.
  useEffect(() => {
    defineNavVim();
  }, []);

  useEffect(() => {
    if (focused) view?.focus();
  }, [focused, focusRequest, view]);

  useEffect(() => () => { if (!transient) registerFileView(win, bufferId, null); }, [bufferId, win, transient]);

  // A picture replaces the editor (an SVG shown as one, an image read at last): the view
  // it unmounts must not linger, neither here nor for the commands that read the window's.
  const showingPicture = picture != null;
  useEffect(() => {
    if (!showingPicture) return;
    setView(null);
    if (!transient) registerFileView(win, bufferId, null);
  }, [bufferId, showingPicture, transient, win]);

  useEffect(() => {
    if (!peek || !view || content == null) return;
    applyPosition(view, peek.position);
    if (peek.position.center) view.dispatch({ effects: setPreviewLocation.of({ line: peek.position.line, ranges: peek.ranges }) });
  }, [peek, content, view]);

  // The flags on the side of the comparison this buffer reads: their line numbers count
  // that side's lines, so a revision that is neither side shows none.
  const side = useMemo(
    () => (source ? sideRead(diff?.comparison, source) : null),
    [diff, source],
  );
  useEffect(() => {
    if (!view) return;
    const ranges = flags
      .filter(
        (f) =>
          f.anchor.file === path && !f.anchor.stale && (f.anchor.side ?? "new") === side,
      )
      .map((f) => [f.anchor.startLine, f.anchor.endLine] as [number, number]);
    view.dispatch({ effects: setFlagLines.of(ranges) });
  }, [content, flags, path, side, view]);

  // The change marks; `content` re-pushes them onto a re-read document. `changed`
  // controls deleted-line visibility; word emphasis is an independent preference.
  useEffect(() => {
    if (!view) return;
    const shown = blocks.map((b) => ({
      ...b,
      showRemoved: changedOnly,
      words: diffHighlight === "word",
    }));
    view.dispatch({ effects: setDiffMarks.of(shown) });
  }, [blocks, changedOnly, content, diffHighlight, view]);

  useEffect(() => {
    view?.dispatch({ effects: setDeletedFile.of(deleted) });
  }, [deleted, view]);

  // A re-read replaces the whole document, which drops the cursor at its start: put it
  // back where the reader was. Only a re-read: a view just created opened where it was
  // asked to (`onCreateEditor`), and the place saved since then has no scroll yet — the
  // centring is still to be measured — so applying it again would undo the jump.
  const shownContent = useRef<{ view: EditorView; content: string } | null>(null);
  useEffect(() => {
    if (transient || !view || content == null) return;
    const was = shownContent.current;
    shownContent.current = { view, content };
    if (!was || was.view !== view || was.content === content) return;
    const pos = positionOf(win, bufferId);
    if (pos) applyPosition(view, pos);
  }, [bufferId, content, view, win, transient]);

  // Lazily load the CodeMirror language for the file, dispatched by file name
  // (extension, plus special names like Dockerfile). The Gruber Darker theme supplies
  // colors; this just supplies the grammar.
  useEffect(() => {
    setLangExt(null);
    if (!path) return;
    const name = path.split("/").pop() ?? path;
    const desc = LanguageDescription.matchFilename(languages, name);
    if (!desc) return;
    let cancelled = false;
    void desc.load().then((support) => {
      if (!cancelled) setLangExt(support);
    });
    return () => {
      cancelled = true;
    };
  }, [path]);

  const tracker = useMemo(() => transient ? [] : trackPosition(win, bufferId), [bufferId, win, transient]);
  const occurrences = useMemo(
    () => transient ? [] : occurrenceHighlight(source && path ? occurrenceLookup(source, path) : null),
    [path, source, transient],
  );
  const extensions = useMemo(() => {
    const ext = [
      vim(),
      ...(transient ? [] : [clipboardYank]),
      vimEscapeKeymap,
      vimNavKeymap,
      viewerKeymap,
      xrefClick,
      diffMarks,
      flagDecorations,
      overviewRuler,
      visualLines,
      occurrences,
      swiperHighlight,
      tracker,
      previewLocation,
      jsdocHighlight,
      EditorState.readOnly.of(true),
      EditorView.lineWrapping,
    ];
    if (langExt) ext.push(langExt);
    if (rendered) ext.push(markdownView);
    return ext;
  }, [langExt, occurrences, rendered, tracker, transient]);

  const onCreateEditor = useCallback(
    (created: EditorView) => {
      if (!transient) registerFileView(win, bufferId, created);
      applyPosition(created, peek?.position ?? positionOf(win, bufferId) ?? { line: 1, col: 0 });
      if (!transient) getCM(created)?.on("vim-mode-change", (e: { mode: string }) =>
        setVimMode(VIM_MODE_MAP[e.mode] ?? "normal"),
      );
      setView(created);
    },
    [bufferId, setVimMode, win, transient],
  );

  if (!buffer) return null;

  return (
    <div className={`project-viewer${preview || peek ? " is-preview" : ""}`}
      onMouseDownCapture={peek ? (event) => event.preventDefault() : undefined}>
      <div className="project-viewer-path">
        <PathLabel className="project-viewer-file" path={buffer.path} oldPath={change?.oldPath} />
        {change && (
          <span
            className="project-viewer-change"
            title="changed in the comparison on screen — C-x v c / M-x changed toggles deleted lines"
          >
            <span className="stat-add">+{change.addedLines}</span>{" "}
            <span className="stat-del">−{change.removedLines}</span>
          </span>
        )}
        {deletion && (
          <span
            className="project-viewer-change"
            title="deleted in the comparison on screen — read here as it was"
          >
            <span className="stat-del">deleted −{deletion.removedLines}</span>
          </span>
        )}
        {!change && !deletion && imageChange && (
          <span className="project-viewer-change" title="changed in the comparison on screen">
            <span className={imageChange.file.status === "deleted" ? "stat-del" : "stat-add"}>
              {imageChange.file.status}
            </span>
          </span>
        )}
        {external ? (
          <span
            className="project-viewer-dep"
            title="read-only external dependency file — M-, returns to your code"
          >
            {buffer.sourceLabel ?? "dep"}
          </span>
        ) : buffer.sourceLabel && (
          <span
            className="project-viewer-rev"
            title="reading a committed revision, not the working tree"
          >
            @ {buffer.sourceLabel}
          </span>
        )}
        {peek ? (
          <span className="project-viewer-preview">preview · <kbd>RET</kbd> opens · <kbd>C-g</kbd> cancels</span>
        ) : preview && (
          <span
            className="project-viewer-preview"
            title="the file under the tree's cursor — not open until you go into it"
          >
            preview · <kbd>RET</kbd> or a click opens it
          </span>
        )}
      </div>
      {peek?.error ? (
        <div className="project-viewer-empty" role="status">Preview unavailable: {peek.error}</div>
      ) : content == null ? (
        <div className="project-viewer-empty">reading {buffer.path}…</div>
      ) : picture ? (
        <ImageView win={win} buffer={buffer} picture={picture} change={imageChange} peek={transient} />
      ) : (
        <CodeMirror
          value={content}
          extensions={extensions}
          theme={gruberDarkerTheme}
          height="100%"
          onCreateEditor={onCreateEditor}
          basicSetup={BASIC_SETUP}
        />
      )}
    </div>
  );
}
