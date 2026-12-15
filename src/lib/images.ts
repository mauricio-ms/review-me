import { useFilesStore } from "../state/files";
import { useUIStore } from "../state/ui";
import type { ChangedFile, DiffSummary } from "../types/diff";
import { sameSource, type ProjectSource } from "../types/repo";
import { currentFile } from "./buffers";
import { ambientSource, baseSource, type SourceChoice } from "./project";
import { readFile, readImage } from "./tauri";

/**
 * Images in the viewer. A raster image is read as bytes (`read_image`) into a data URL;
 * an SVG is text — read as any file is, so its source stays one toggle away — drawn from
 * that text. Either way it goes through an `<img>`, which runs no script and fetches
 * nothing, so an image from the repo can't reach out of it.
 */

/** The raster formats the webview decodes, by extension. */
const RASTER: Record<string, string> = {
  png: "image/png",
  apng: "image/apng",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  bmp: "image/bmp",
  ico: "image/x-icon",
};

function extension(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

/** The MIME type of a raster image path, or null for anything else (SVG included). */
export function rasterImageMime(path: string): string | null {
  return RASTER[extension(path)] ?? null;
}

export function isSvgPath(path: string): boolean {
  return extension(path) === "svg";
}

/** A file the viewer shows as a picture: a raster image, or an SVG. */
export function isImagePath(path: string): boolean {
  return rasterImageMime(path) != null || isSvgPath(path);
}

/** A picture ready for an `<img>`: its URL, and how many bytes the file holds. */
export type Picture = { url: string; bytes: number };

function dataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error ?? new Error("could not encode the image"));
    reader.readAsDataURL(blob);
  });
}

/**
 * An SVG's text as a picture. Its own text, never a fetch: what the viewer draws is
 * exactly what the buffer holds.
 */
export function svgPicture(text: string): Picture {
  return {
    url: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`,
    bytes: new TextEncoder().encode(text).length,
  };
}

/** `path`'s picture at a revision: a raster image's bytes, or an SVG's text. */
export async function readPicture(
  repo: string,
  source: ProjectSource,
  path: string,
): Promise<Picture> {
  const mime = rasterImageMime(path);
  if (!mime) return svgPicture(await readFile(repo, source, path));
  const bytes = await readImage(repo, source, path);
  return { url: await dataUrl(new Blob([bytes as BlobPart], { type: mime })), bytes: bytes.length };
}

/**
 * How much a `w`×`h` picture is scaled to fit a `frameW`×`frameH` pane: shrunk to fit, or
 * enlarged to fill it — a raster one by whole multiples, so its pixels stay even squares.
 */
export function fitScale(
  w: number,
  h: number,
  frameW: number,
  frameH: number,
  vector: boolean,
): number {
  if (w <= 0 || h <= 0 || frameW <= 0 || frameH <= 0) return 1;
  const fit = Math.min(frameW / w, frameH / h);
  return fit > 1 && !vector ? Math.floor(fit) : fit;
}

/** `1.2 KiB`, `3.4 MiB`: a file's size as the viewer's caption gives it. */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KiB", "MiB", "GiB"];
  let n = bytes / 1024;
  let unit = 0;
  while (n >= 1024 && unit < units.length - 1) {
    n /= 1024;
    unit++;
  }
  return `${n < 10 ? n.toFixed(1) : Math.round(n)} ${units[unit]}`;
}

/**
 * What the comparison on screen did to the image a buffer reads, and where the image was
 * before it: `before` is set when the buffer reads the comparison's new side of a file it
 * modified or renamed — the old path at the old side's revision. A deletion is read at the
 * old side, as it was; an image the comparison didn't touch, or a revision that is neither
 * side, has no change.
 */
export type PictureChange = {
  file: ChangedFile;
  before: { path: string; choice: SourceChoice } | null;
};

export function pictureChange(
  diff: DiffSummary | null,
  source: ProjectSource,
  path: string,
): PictureChange | null {
  if (!diff) return null;
  const file = diff.files.find((f) => f.path === path);
  if (!file) return null;
  const base = baseSource(diff.comparison);
  if (sameSource(source, ambientSource(diff.comparison).source)) {
    if (file.status === "deleted") return null;
    const before =
      file.status === "added" || sameSource(base.source, source)
        ? null
        : { path: file.oldPath ?? file.path, choice: base };
    return { file, before };
  }
  return file.status === "deleted" && sameSource(source, base.source)
    ? { file, before: null }
    : null;
}

/**
 * `C-c C-c` / `M-x image-toggle-display` (Emacs's image-mode): the selected window's SVG
 * between its picture and its source — the text every line-anchored command reads.
 */
export function toggleImageDisplay(): void {
  const file = currentFile();
  const ui = useUIStore.getState();
  if (!file || !isSvgPath(file.path)) {
    ui.showFlash("Only an SVG shows either as a picture or as its source");
    return;
  }
  useFilesStore.getState().toggleRawMarkup(file.id);
  const name = file.path.slice(file.path.lastIndexOf("/") + 1);
  ui.showFlash(
    useFilesStore.getState().rawMarkup.has(file.id)
      ? `${name}: its source — C-c C-c for the picture`
      : `${name}: the picture — C-c C-c for its source`,
  );
}
