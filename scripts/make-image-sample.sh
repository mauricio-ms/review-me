#!/usr/bin/env bash
# An independent repository for exercising images in review-me: every way a change can
# touch one, in a branch's commits and in the working tree. Its README lists the checks.
#
#   ./scripts/make-image-sample.sh [dir]
#
# The default dir is sample-images/ in $REVIEW_ME_SAMPLES when that is set, else in the
# project (gitignored); a relative dir is taken from the project root.
#
# The images are drawn by python3's standard library (PNG, BMP, ICO, SVG). With
# ImageMagick installed, JPEG, GIF and WebP copies are added too.
set -euo pipefail
cd "$(dirname "$0")/.."
dest="${1:-${REVIEW_ME_SAMPLES:-.}/sample-images}"
if [[ -e "$dest" || -L "$dest" ]]; then
  echo "$dest already exists; keeping its contents."
  exit 0
fi
mkdir -p "$dest"
cd "$dest"

# Local identity and settings only: nothing here reads or writes the user's Git config.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME="Coding Agent" GIT_AUTHOR_EMAIL="agent@example.com"
export GIT_COMMITTER_NAME="Coding Agent" GIT_COMMITTER_EMAIL="agent@example.com"
git init --quiet --initial-branch=master
git config commit.gpgsign false
commit() { git add -A && git commit --quiet -m "$1"; }

# img <kind> <path>: draw one of the pictures below.
read -r -d '' DRAW <<'PY' || true
import struct, sys, zlib

kind, path = sys.argv[1], sys.argv[2]
RED, GREEN, AMBER = (255, 79, 88, 255), (115, 201, 54, 255), (255, 221, 51, 255)
TEAL, BLUE, VIOLET = (150, 166, 200, 255), (80, 120, 220, 255), (158, 149, 199, 255)
WHITE, CLEAR = (255, 255, 255, 255), (0, 0, 0, 0)

def canvas(w, h, fill=CLEAR):
    return [[fill] * w for _ in range(h)]

def rect(px, x0, y0, x1, y1, color):
    for y in range(y0, y1):
        for x in range(x0, x1):
            px[y][x] = color

def disc(px, cx, cy, r, color):
    for y, row in enumerate(px):
        for x in range(len(row)):
            if (x - cx + 0.5) ** 2 + (y - cy + 0.5) ** 2 <= r * r:
                row[x] = color

def gradient(w, h, marked=False):
    px = [[(x * 255 // (w - 1), y * 255 // (h - 1), 160, 255) for x in range(w)] for y in range(h)]
    if marked:  # the change: a white frame and a red block, easy to spot side by side
        rect(px, w // 8, h // 8, w - w // 8, h // 8 + 12, WHITE)
        rect(px, w // 2, h // 2, w // 2 + w // 5, h // 2 + h // 5, RED)
    return px

def png(px):
    h, w = len(px), len(px[0])
    raw = b"".join(b"\0" + bytes(c for p in row for c in p) for row in px)
    chunk = lambda tag, data: (struct.pack(">I", len(data)) + tag + data
                               + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))

def bmp(px):  # 24-bit, bottom-up, rows padded to 4 bytes
    h, w = len(px), len(px[0])
    pad = (4 - w * 3 % 4) % 4
    rows = b"".join(bytes(c for p in row for c in (p[2], p[1], p[0])) + b"\0" * pad for row in reversed(px))
    head = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(rows), 2835, 2835, 0, 0)
    return b"BM" + struct.pack("<IHHI", 14 + len(head) + len(rows), 0, 0, 54) + head + rows

def ico(px):  # one PNG-compressed entry
    data = png(px)
    w, h = len(px[0]) % 256, len(px) % 256
    return struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(data), 22) + data

def logo_v1():
    px = canvas(48, 48)
    rect(px, 8, 8, 40, 40, RED)
    return png(px)

def logo_v2():  # wider than v1: a size change shows at the shared scale
    px = canvas(64, 48)
    disc(px, 32, 24, 20, GREEN)
    rect(px, 29, 10, 35, 38, WHITE)
    rect(px, 18, 21, 46, 27, WHITE)
    return png(px)

def star():
    px = canvas(16, 16)
    for y in range(16):
        span = 7 - abs(7 - y) if y < 15 else 0
        rect(px, 8 - span, y, 8 + span, y + 1, AMBER)
    return png(px)

def banner():
    px = canvas(32, 16)
    for x in range(0, 32, 8):
        rect(px, x, 0, x + 4, 16, BLUE)
    return png(px)

def new_icon(color):
    px = canvas(16, 16)
    disc(px, 8, 8, 7, color)
    return png(px)

def favicon():
    px = canvas(32, 32)
    disc(px, 16, 16, 14, VIOLET)
    rect(px, 13, 7, 19, 25, WHITE)
    return ico(px)

out = {
    "logo-v1": logo_v1, "logo-v2": logo_v2, "star": star, "banner": banner,
    "new-v1": lambda: new_icon(TEAL), "new-v2": lambda: new_icon((255, 79, 200, 255)),
    "favicon": favicon, "swatch": lambda: png(gradient(32, 32)),
    "photo-bmp": lambda: bmp(gradient(40, 30)),
    "screenshot-v1": lambda: png(gradient(1400, 900)),
    "screenshot-v2": lambda: png(gradient(1400, 900, marked=True)),
}[kind]()
with open(path, "wb") as f:
    f.write(out)
PY
img() { python3 -c "$DRAW" "$1" "$2"; }
svg() { # svg <fill> <path>
  printf '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="96" height="96">\n  <circle cx="12" cy="12" r="10" fill="%s"/>\n  <path d="M7 12l3 3 7-7" stroke="white" stroke-width="2" fill="none"/>\n</svg>\n' "$1" > "$2"
}

mkdir -p assets/icons docs
cat > README.md <<'MD'
# Image sample for review-me

`feature/new-art` (checked out) changes the pictures of `master` in three commits, and
the working tree has one uncommitted change. Open this folder as a repository.

What to check:

- **Working tree** (the diff it opens on): `assets/icons/new.png` changed color, so
  `RET` on it shows HEAD's picture beside the one on disk.
- **`M-x log`**, then `RET` on each commit, then `RET` on a file in the diff:
  - *Redraw the logo*: `assets/logo.png` grew from 48×48 to 64×48. Before and after
    share one scale, so the new one looks wider. `assets/badge.svg` changed color. It
    draws as a picture, and `C-c C-c` switches between it and its source.
  - *Rename and add icons*: `icons/old-star.png` → `icons/star.png`, so the before pane
    names the old path. Also added: `icons/new.png` and `favicon.ico` (one pane each),
    `photo.bmp`, and, with ImageMagick installed, `photo.jpg`, `photo.gif` and `photo.webp`.
  - *Retire the banner*: `assets/banner.png` is deleted, so it is read from the parent
    as it was. `assets/screenshot.png` (1400×900) is shrunk to fit, under 100%.
    `assets/broken.png` isn't a PNG at all, so it says it can't be shown. `assets/data.bin`
    is a binary that isn't an image: `]f` steps over it.
- **`M-x compare`** against `master`: the whole branch as one diff, every image against
  the merge base.
- In a picture, `r` reviews it, `!` flags it, `u` unmarks it, `q` goes back. `n`,
  `] c` and `M-.` say an image has no lines.
- `C-x v c` to see all files: `assets/swatch.png` didn't change, so it shows alone.
MD
img logo-v1 assets/logo.png
img star assets/icons/old-star.png
img banner assets/banner.png
img swatch assets/swatch.png
img screenshot-v1 assets/screenshot.png
svg '#ff4f58' assets/badge.svg
printf 'DATA\0\1\2\3 version 1\n' > assets/data.bin
commit "Initial art"

git checkout --quiet -b feature/new-art
img logo-v2 assets/logo.png
svg '#73c936' assets/badge.svg
commit "Redraw the logo"

git mv assets/icons/old-star.png assets/icons/star.png
img new-v1 assets/icons/new.png
img favicon assets/favicon.ico
img photo-bmp assets/photo.bmp
if command -v magick >/dev/null 2>&1; then
  for ext in jpg gif webp; do magick assets/photo.bmp "assets/photo.$ext"; done
else
  echo "ImageMagick not found: skipping the JPEG, GIF and WebP copies."
fi
commit "Rename and add icons"

git rm --quiet assets/banner.png
img screenshot-v2 assets/screenshot.png
printf 'this is not a PNG, whatever its name says\n' > assets/broken.png
printf 'DATA\0\1\2\3 version 2\n' > assets/data.bin
commit "Retire the banner"

# Uncommitted: the worktree diff compares this with HEAD.
img new-v2 assets/icons/new.png
echo "Created $(pwd): open it in review-me (its README lists what to check)."
