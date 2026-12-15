# Markdown

> A Markdown file reads as a rendered document, in place: the markup is hidden and its
> meaning is drawn, while every line stays the file's own line, so change marks, flags,
> notes, search and Vim keep working on it. Links can be followed to files and headings.

## What happens

- **Rendered in place.** Headings stand out by weight, colour and a rule (never size:
  nothing is bigger than the code); emphasis, inline code, strikethrough; links show their
  text, the address in a tooltip; lists and task boxes get bullets that wrapped lines hang
  under; quotes and GitHub's `> [!NOTE]` alerts; tables in aligned columns that shrink to
  the pane and wrap inside their cells; rules; frontmatter and link definitions dimmed.
- **Prose flows.** Soft line breaks inside a paragraph join with a space, as a browser
  shows them, and the prose wraps at a readable measure. Explicit hard breaks, block
  boundaries and alert labels keep their newlines.
- **The raw markup comes back where it matters:**
  - on **the cursor's line or the selection** while the viewer has the keyboard, so what
    the file says is where you are;
  - on **the lines of a change whose removed lines are shown**, so a markup-only change is
    never out of sight;
  - on paragraphs with a change sign, a flag or Swiper's current match, which keep their
    source rows so a sign or tint is never misplaced.
- **`M-x markdown-markup`** shows the buffer's raw markup, and again renders it.
- **Following links:** `C-c C-o`, `M-.` or Ctrl+click on a link:
  - a relative path (`/…` from the repository root) opens at the same revision, at the
    heading its `#…` names (GitHub's slugs, `-1` for repeats);
  - a folder shows in the tree;
  - `#…` alone jumps within the file;
  - an address outside the repository is copied to the clipboard (there is no browser to
    hand it to).
  
  Each follow is a jump `M-,` goes back from. Brackets with nothing defined behind them
  (`[WIP]`) aren't links.
- Prose uses `--prose` (Inter, else the desktop's sans); code, tables and removed-line
  widgets stay monospace.

## How it works

1. **The document is unchanged.** `markdownView` only adds decorations: line 42 is still
   line 42, so everything line-anchored (marks, flags, notes, Swiper, Vim, saved
   positions) works untouched.
2. **A state field joins prose.** `proseFlow` (`flowProse`) joins soft newlines within
   paragraphs and tasks with a space, consuming continuation indentation and quote
   prefixes. Lines in `revealedLines`, `markedChangeLines`, `flaggedLines` and Swiper's
   line keep their source rows; such rows carry `cm-md-source` and use the full pane width.
3. **A view plugin draws the inline formatting** over the visible ranges (`build`),
   skipping prefixes the field already consumed.
4. **Focus** is read from `activeElement` (not `hasFocus`, which also asks the window), and
   synchronized through the `setMarkdownFocus` effect from a microtask, so app focus changes
   don't flip the layout mid-update.
5. **Tables** are measured as shown, through the same inline walker with a counting `Sink`
   (`Measure`), then laid out as flex rows of `.cm-md-table-cell` marks around the actual
   source text; `TableCellWidget` supplies empty or missing cells. An unannotated
   delimiter row renders as a 1px rule with its line number hidden.
6. **Links.** `linkAt` finds the link at a position, `linkTarget` resolves it (external,
   heading, or a repository path), `headingLine` finds a heading by `headingSlug`, and
   `followLink` visits it with `visitFile`, recording a jump. `gotoDefinitionAt` tries a
   link first in Markdown.
7. **The grammar** is GitHub-flavoured (`editor/languages.ts` overrides `language-data`'s
   plain CommonMark), with fenced code highlighted in its own language.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The rendered view | [`src/editor/markdown-view.ts:851`](../../src/editor/markdown-view.ts#L851) | `markdownView`, `build` |
| Prose flow | [`src/editor/markdown-view.ts:650`](../../src/editor/markdown-view.ts#L650) | `flowProse`, `proseFlow`, `revealedLines` |
| Tables | [`src/editor/markdown-view.ts:536`](../../src/editor/markdown-view.ts#L536) | `table`, `TableCellWidget`, `Measure` |
| Lists and quotes | [`src/editor/markdown-view.ts:468`](../../src/editor/markdown-view.ts#L468) | `listItem`, `blockquote`, `ListMarker` |
| Links | [`src/lib/markdown.ts:224`](../../src/lib/markdown.ts#L224) | `followLink`, `linkAt`, `linkTarget`, `headingSlug`, `headingLine` |
| Which files | [`src/lib/markdown.ts:17`](../../src/lib/markdown.ts#L17) | `isMarkdownPath` |
| Raw markup per buffer | [`src/state/files.ts:48`](../../src/state/files.ts#L48) | `rawMarkup`, `toggleRawMarkup` |
| The grammar | [`src/editor/languages.ts:12`](../../src/editor/languages.ts#L12) | `extra` |

## Code

A soft break is joined only when nothing on the paragraph needs its source rows
([`src/editor/markdown-view.ts:650`](../../src/editor/markdown-view.ts#L650)):

```ts
function flowProse(state: EditorState, focused: boolean): ProseFlow {
  const { doc } = state;
  const separate = revealedLines(state, focused);
  for (const line of markedChangeLines(state)) separate.add(line);
  for (const line of flaggedLines(state)) separate.add(line);
  const searched = swiperLine(state);
  if (searched != null) separate.add(searched);
  // …
}
```

A link resolves to the outside world, a heading, or a path in the repository
([`src/lib/markdown.ts:152`](../../src/lib/markdown.ts#L152)):

```ts
if (/^[a-z][a-z0-9+.-]*:|^\/\/|^www\./i.test(url)) return { kind: "external", url };
// …
if (!written) return slug ? { kind: "heading", slug } : null;
const parts = written.startsWith("/") ? [] : from.split("/").slice(0, -1);
for (const seg of written.split("/")) {
  if (seg === "" || seg === ".") continue;
  if (seg !== "..") parts.push(seg);
  else if (parts.pop() === undefined) return null;
}
return { kind: "path", path: parts.join("/"), slug };
```

## Decisions

- **Decorate, never rewrite.** A rendered copy would have its own line numbers; every
  review feature is anchored to the file's lines.
- **Raw where you are, and where it changed.** Rendering hides markup, and a review must
  never hide a change, so the lines of a shown change and the cursor's line stay raw.
- **Weight, not size, for headings.** Nothing in the app is bigger than the code.
- **Copy external links.** There is no browser in the app, and opening one from a review
  tool would be a surprise.
- **Joining is a state field, inline formatting a view plugin.** Line joins change the
  layout and must be known before measuring; inline marks only need the visible part.

## Tests

`npm run test:markdown` runs `tests/markdown-view.ts` in headless Chromium: soft breaks
flow as spaces with source positions intact; hard breaks keep their newlines; lists,
tasks and nested quotes join cleanly; tables wrap inside aligned columns and follow pane
resizing and font scaling; change marks, flags, removal anchors and deleted files keep
their source rows; focus, cursor movement, blur and selections switch layout safely;
Swiper and Vim motions use source line numbers; raw-markup toggling rebuilds the flow.

## To change

- **What a construct looks like:** its function in `markdown-view.ts` (`heading`,
  `listItem`, `blockquote`, `table`…) and the `.cm-md-*` rules in `styles.css`.
- **The measure:** `--md-measure` in `styles.css`.
- **Which files render:** `isMarkdownPath` in `lib/markdown.ts`.

## See also

- [The file viewer](file-viewer.md): the editor this decorates.
- [Cross-references](../3-navigation/cross-references.md): `M-.` and Ctrl+click.
- [Jump history](../3-navigation/jump-history.md): `M-,` back from a followed link.
