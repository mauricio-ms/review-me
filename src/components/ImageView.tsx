import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";

import { lastViewerBracket } from "../lib/bracket-repeat";
import { quitFile } from "../lib/buffers";
import {
  fitScale,
  formatBytes,
  isSvgPath,
  readPicture,
  toggleImageDisplay,
  type Picture,
  type PictureChange,
} from "../lib/images";
import { dispatchKey, type KeyHandler } from "../lib/key-dispatch";
import { KEYMAP, type ViewerAction } from "../lib/keymap";
import { gotoChangedFile } from "../lib/project-diff";
import { flagFile, gotoFileToReview, resolveHere, reviewHere, unmarkHere } from "../lib/project-review";
import { openSearchCommand } from "../lib/search";
import type { FileBuffer } from "../state/files";
import { useRepoStore } from "../state/repo";
import { useUIStore } from "../state/ui";
import { useWindowStore, type WindowId } from "../state/windows";
import { useKeyboardFocus } from "./useKeyboardFocus";

type Loaded =
  | { state: "reading" }
  | { state: "read"; picture: Picture }
  | { state: "failed"; error: string };

const READING: Loaded = { state: "reading" };

/**
 * The image as it was before the comparison changed it, read from the old side. A read
 * that finishes after the file (or the comparison) moved on is dropped.
 */
function useBefore(before: PictureChange["before"]): Loaded | null {
  const repo = useRepoStore((s) => s.repoPath);
  const key = before && repo ? JSON.stringify([repo, before.choice.source, before.path]) : null;
  const [loaded, setLoaded] = useState<{ key: string; value: Loaded } | null>(null);
  useEffect(() => {
    if (!key || !before || !repo) return;
    let cancelled = false;
    readPicture(repo, before.choice.source, before.path).then(
      (picture) => !cancelled && setLoaded({ key, value: { state: "read", picture } }),
      (error) => !cancelled && setLoaded({ key, value: { state: "failed", error: String(error) } }),
    );
    return () => {
      cancelled = true;
    };
    // `key` names everything the read depends on.
  }, [key]);
  if (!key) return null;
  return loaded?.key === key ? loaded.value : READING;
}

/** One picture, fitted to its pane, with what it is underneath: its size in pixels and bytes. */
function Pane({
  label,
  revision,
  loaded,
  vector,
  scaleTo,
  onFit,
}: {
  label: string | null;
  revision: string | null;
  loaded: Loaded;
  /** An SVG: it scales without pixels to keep square. */
  vector: boolean;
  /** The scale to show it at, in place of its own fit: the one it shares with its pair. */
  scaleTo?: number | null;
  /** Told the scale that would fit it alone, once known. */
  onFit?: (scale: number | null) => void;
}) {
  const frameRef = useRef<HTMLDivElement | null>(null);
  const [frame, setFrame] = useState<{ w: number; h: number } | null>(null);
  const [size, setSize] = useState<{ url: string; w: number; h: number } | null>(null);
  const [broken, setBroken] = useState<string | null>(null);
  const picture = loaded.state === "read" ? loaded.picture : null;
  const url = picture?.url ?? null;
  const known = url != null && size?.url === url ? size : null;

  useLayoutEffect(() => {
    const el = frameRef.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setFrame((was) => (was?.w === width && was.h === height ? was : { w: width, h: height }));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // Fitted exactly, rather than by `object-fit`, so the checkerboard is the picture's
  // own box. An SVG with no size of its own just fills the pane.
  const sized = known != null && known.w > 0 && known.h > 0 && frame != null;
  const fit = sized ? fitScale(known.w, known.h, frame.w, frame.h, vector) : null;
  useEffect(() => onFit?.(fit), [fit, onFit]);
  const scale = fit != null ? (scaleTo ?? fit) : null;
  const style: CSSProperties | undefined =
    scale != null && known
      ? {
          width: known.w * scale,
          height: known.h * scale,
          maxWidth: "none",
          maxHeight: "none",
          // Enlarged pixels stay square; a shrunk photo is smoothed as usual.
          imageRendering: scale > 1 && !vector ? "pixelated" : "auto",
        }
      : known && (known.w === 0 || known.h === 0)
        ? { width: "100%", height: "100%", objectFit: "contain" }
        : undefined;

  return (
    <figure className="image-pane">
      <div ref={frameRef} className="image-frame">
        {loaded.state === "reading" ? (
          <span className="image-note">reading…</span>
        ) : loaded.state === "failed" ? (
          <span className="image-note">{loaded.error}</span>
        ) : broken === loaded.picture.url ? (
          <span className="image-note">This image can't be shown: the webview can't decode it.</span>
        ) : (
          <img
            src={loaded.picture.url}
            alt={label ?? ""}
            draggable={false}
            style={style}
            onLoad={(e) => {
              const img = e.currentTarget;
              setSize({ url: loaded.picture.url, w: img.naturalWidth, h: img.naturalHeight });
            }}
            onError={() => setBroken(loaded.picture.url)}
          />
        )}
      </div>
      <figcaption className="image-caption">
        {label && <span className="image-label">{label}</span>}
        {revision && <span className="image-rev">@ {revision}</span>}
        {known && known.w > 0 && known.h > 0 && (
          <span className="image-dims">{known.w} × {known.h} px</span>
        )}
        {picture && <span className="image-bytes">{formatBytes(picture.bytes)}</span>}
        {scale != null && scale !== 1 && (
          <span className="image-scale" title="shown fitted to the window">
            {Math.round(scale * 100)}%
          </span>
        )}
      </figcaption>
    </figure>
  );
}

const flash = (message: string) => useUIStore.getState().showFlash(message);

/**
 * A file buffer that is a picture — a raster image, or an SVG drawn from its text — in
 * place of the editor: fitted to the window, on a checkerboard so transparency shows. When
 * the comparison on screen changed it, the picture before the change sits beside it.
 * Reviewing is by the whole file, as for any binary change: `r`, `!` and `u` take the file;
 * the keys that need lines say there are none.
 */
export default function ImageView({
  win,
  buffer,
  picture,
  change,
  peek,
}: {
  win: WindowId;
  buffer: FileBuffer;
  picture: Picture;
  change: PictureChange | null;
  /** In a picker's preview: shown, never focused. */
  peek: boolean;
}) {
  const windowFocused = useWindowStore((s) => s.selected === win && !s.treeFocused);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const before = useBefore(change?.before ?? null);
  // Before and after share one scale — the smaller of their fits — so a picture that
  // changed size looks it.
  const [fits, setFits] = useState<{ before: number | null; after: number | null }>({
    before: null,
    after: null,
  });
  const fitBefore = useCallback((fit: number | null) => setFits((f) => (f.before === fit ? f : { ...f, before: fit })), []);
  const fitAfter = useCallback((fit: number | null) => setFits((f) => (f.after === fit ? f : { ...f, after: fit })), []);
  const shared =
    before && fits.before != null && fits.after != null ? Math.min(fits.before, fits.after) : null;

  useKeyboardFocus(rootRef, windowFocused && !peek);

  const svg = isSvgPath(buffer.path);
  const noText = () =>
    flash(svg ? "An image has no lines for that — C-c C-c shows its source" : "An image has no lines for that");
  const repeatBracket = (step: 1 | -1) => {
    switch (lastViewerBracket()) {
      case "file":
        gotoChangedFile(step);
        return;
      case "to-review":
        gotoFileToReview(step);
        return;
      case "change":
        noText();
        return;
      default:
        return;
    }
  };
  const handlers: Record<ViewerAction, KeyHandler> = {
    "search-next": noText,
    "search-prev": noText,
    "search-command": () => openSearchCommand(),
    "next-change": noText,
    "prev-change": noText,
    "next-file": () => gotoChangedFile(1),
    "prev-file": () => gotoChangedFile(-1),
    "next-to-review": () => gotoFileToReview(1),
    "prev-to-review": () => gotoFileToReview(-1),
    "repeat-next": () => repeatBracket(1),
    "repeat-prev": () => repeatBracket(-1),
    review: () => void reviewHere(),
    flag: () => void flagFile(buffer.path),
    resolve: () => void resolveHere(false),
    unmark: () => void unmarkHere(false),
    definition: noText,
    references: noText,
    "follow-link": noText,
    "toggle-display": () => toggleImageDisplay(),
    "goto-line": noText,
    swiper: noText,
    quit: () => quitFile(),
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    dispatchKey("viewer", e, KEYMAP.viewer, handlers);
  };

  const after: Loaded = { state: "read", picture };
  const renamed = change?.before && change.before.path !== buffer.path;
  return (
    <div
      ref={rootRef}
      className={`image-view${before ? " is-compare" : ""}`}
      tabIndex={peek ? -1 : 0}
      onKeyDown={peek ? undefined : onKeyDown}
      data-image-path={buffer.path}
    >
      {before && change?.before && (
        <Pane
          label={renamed ? `before — ${change.before.path}` : "before"}
          revision={change.before.choice.label}
          loaded={before}
          vector={isSvgPath(change.before.path)}
          scaleTo={shared}
          onFit={fitBefore}
        />
      )}
      <Pane
        label={before ? "after" : null}
        revision={before ? (buffer.sourceLabel ?? "working tree") : null}
        loaded={after}
        vector={svg}
        scaleTo={shared}
        onFit={fitAfter}
      />
    </div>
  );
}
