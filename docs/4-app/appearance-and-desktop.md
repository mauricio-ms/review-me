# Appearance and the desktop

> One dark theme (Gruber Darker), one monospace face, and three text sizes derived from
> a single base that `C-x C-=` scales. Paths are drawn so the file name is never cut
> off. The window fits the desktop: a title bar on floating desktops, none on tiling
> compositors.

## What happens

- **Text size.** `C-x C-=` (`M-x text-scale-increase`) makes all text one pixel bigger,
  `C-x C--` smaller, `C-x C-0` back to the default 16 px. Afterwards `=` (or `+`), `-`
  and `0` alone keep adjusting until another key, as in Emacs. The echo area says
  "Text size 17px". The size stays between 10 and 32 px and is remembered on this
  machine.
- **Three sizes.** What you read (the diff, the log, the viewer, the minibuffer) is at
  the base size. The chrome around it (the tree, the mode line, headers, gutters,
  annotations) is 0.875 of the base. Section labels and key hints are 0.75. Nothing is
  bigger than the code: a rendered Markdown heading stands out by weight, colour and a
  rule, not by size.
- **Faces.** JetBrains Mono everywhere, with Nerd Font symbols for file icons. Rendered
  Markdown prose uses Inter, else the desktop's sans.
- **Paths keep their file name.** A path is drawn with its folders dimmed and its name
  bright, and is never cut on the right. In diff rows, the viewer header and the note
  editor it wraps between folders. In the mode line the folders are shortened from the
  left (`…/catalog/CatalogItem.java`). A rename is written the way git writes it:
  `src/{model/Item.java → catalog/CatalogItem.java}`.
- **The mode line** describes the selected window: the Vim mode, the buffer, the
  repository, the [branch under review](../1-reviewing/branch-under-review.md) (amber
  when it differs from the checkout), the comparison (`⎇` working tree, `⇄` branches,
  `⊙` commit, with the exact revisions on hover), progress and flags
  ([marks](../1-reviewing/marks.md)), the change under the cursor
  ([viewer](../2-project/file-viewer.md)), and the file and line under the cursor. Its
  branch labels shrink before the file name does.
- **The selected window** wears an amber top edge when there are several.
- **The title bar.** On floating desktops (GNOME, KDE) the window has one. On tiling
  compositors (Hyprland, sway, niri, river, i3), where GTK would otherwise draw its own
  header bar inside the tile, it has none. `REVIEW_ME_DECORATIONS=1` or `=0` forces
  either.
- **`M-x version`** says which build is running, for example
  `review-me 0.1.102 · built 2026-10-29 18:52 (4m ago)`. The start screen and the help
  buffer show it too. Include it when you report a bug.
- **The icon** in the launcher, the window and the taskbar is the start screen's own
  pixel-art magnifying glass.

## How it works

1. **Tokens.** `styles.css`'s `:root` defines `--fs` and derives `--fs-ui`
   (`calc(var(--fs) * 0.875)`) and `--fs-sm` (0.75) from it, along with the colours
   (`--bg-*`, `--fg-*`, `--accent-*`) and the faces (`--mono`, `--prose`). No rule
   writes a pixel font size.
2. **Dim text** is `--fg-faint`, at least 4.5:1 contrast on `--bg-0` and `--bg-deep`,
   or `--fg-dim`, which also reads on `--bg-1` (the tree, headers, pickers). `--fg-3`
   is 2:1 and is only for rules.
3. **Scaling.** `adjustTextScale` sets `--fs` on the document element, stores it in
   `localStorage` (`review-me.text-size`, removed at the default), and arms the repeat
   keys through `key-dispatch.ts`'s `armRepeat`. `initTextScale` restores it before the
   first render.
4. **The editor theme.** `editor/gruber-darker.ts` gives CodeMirror the same palette
   and a highlight style. The cursor's line stays transparent so the selection drawn
   under the lines shows through.
5. **Paths.** `PathLabel` splits a path (`splitPath`) and draws it in `wrap` mode
   (a `<wbr>` after every `/`) or `elide` mode (`direction: rtl` with `<bdi>`, so the
   ellipsis falls on the left). `renameParts` factors out the shared folders of a
   rename.
6. **Decorations.** `tauri.conf.json` declares the main window with `"create": false`.
   `window::create_main` builds it in `setup`, with decorations decided by `decorated`:
   the override variable first, then `XDG_CURRENT_DESKTOP` (a colon-separated list)
   against `TILING_DESKTOPS`.
7. **The version.** `vite.config.ts` stamps `scripts/version.sh`'s output and the build
   time into the bundle (`__APP_VERSION__`, `__APP_BUILT__`). `lib/version.ts` reads them
   (see [releasing](../5-development/releasing.md)).
8. **The icon.** `src-tauri/icons/.gen/logo-mark.html` reproduces the start screen's
   badge at a large size, and `.gen/generate-icons.sh` screenshots it with headless
   Chromium and scales it down to Tauri's bundle icons and the launcher's
   `icon-512.png`.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Sizes, colours, faces | [`src/styles.css`](../../src/styles.css) | `:root` |
| Text scale | [`src/lib/text-scale.ts:47`](../../src/lib/text-scale.ts#L47) | `adjustTextScale`, `initTextScale`, `DEFAULT_PX`, `MIN_PX`, `MAX_PX` |
| The editor theme | [`src/editor/gruber-darker.ts:225`](../../src/editor/gruber-darker.ts#L225) | `gruberDarkerTheme` |
| Paths | [`src/components/PathLabel.tsx:69`](../../src/components/PathLabel.tsx#L69) | `PathLabel`, `renameParts`, `splitPath` |
| The mode line | [`src/components/BufferStatusBar.tsx:48`](../../src/components/BufferStatusBar.tsx#L48) | `BufferStatusBar`, `comparisonGlyph` |
| Decorations | [`src-tauri/src/window.rs:16`](../../src-tauri/src/window.rs#L16) | `create_main`, `decorated`, `TILING_DESKTOPS`, `OVERRIDE_VAR` |
| The version | [`src/lib/version.ts`](../../src/lib/version.ts) | `APP_VERSION`, `BUILT_AT`, `versionLine` |
| The icon | [`src-tauri/icons/.gen/generate-icons.sh`](../../src-tauri/icons/.gen/generate-icons.sh) | `logo-mark.html` |

## Code

Three sizes from one base ([`src/styles.css`](../../src/styles.css)):

```css
:root {
  /* … */
  --fs: 16px;
  --fs-ui: calc(var(--fs) * 0.875);
  --fs-sm: calc(var(--fs) * 0.75);
  /* … */
}
```

A title bar unless the desktop tiles
([`src-tauri/src/window.rs:37`](../../src-tauri/src/window.rs#L37)):

```rust
fn decorated(forced: Option<&str>, desktop: Option<&str>) -> bool {
    match forced.map(str::trim) {
        Some("1") => return true,
        Some("0") => return false,
        _ => {}
    }
    let tiling = desktop.unwrap_or("").split(':').any(|name| {
        TILING_DESKTOPS
            .iter()
            .any(|t| name.trim().eq_ignore_ascii_case(t))
    });
    !tiling
}
```

## Decisions

- **Nothing bigger than the code.** This is a reading tool. Headings that outgrow the
  code they head pull the eye away from it.
- **One base, three steps.** Scaling one number keeps every proportion. Separate sizes
  would drift apart as each was adjusted.
- **The name is the part that matters.** A right-hand ellipsis hid exactly the file name,
  so paths elide their folders instead.
- **Decide decorations from the desktop.** GTK 3 doesn't support xdg-decoration, so a
  decorated window on a tiling compositor draws a redundant header bar. A floating
  window without one can't be moved with the mouse.
- **The icon is the logo on screen.** The launcher shows the same mark as the start
  screen, generated from its markup rather than drawn separately.

## Tests

`src-tauri/src/window.rs`: `floating_desktops_get_a_title_bar`,
`tiling_compositors_do_not`, `the_override_wins_either_way`. `tests/keyboard.ts` covers
`armRepeat`, which the text-scale keys use.

## To change

- **A size or a colour:** the tokens in `styles.css`'s `:root`; never a pixel font size
  or `--fg-3` for text.
- **The text-scale range:** `MIN_PX` / `MAX_PX` in `text-scale.ts`.
- **A tiling compositor:** `TILING_DESKTOPS` in `window.rs`.
- **The icon:** change the start screen's logo (`StartupDashboard.tsx` and its
  `.startup-logo-*` CSS), then run `src-tauri/icons/.gen/generate-icons.sh`. The PNGs
  must be RGBA or `tauri::generate_context!` fails the build with
  `icon … is not RGBA`. The script enforces it, and `cd src-tauri && cargo check` checks
  it in seconds. `install.sh` runs the generator when Chromium is present.

## See also

- [The start screen](start-screen.md): the logo and the version.
- [Development](../5-development/development.md): `install.sh` and the launcher entry.
