# JSDoc

> Documentation comments in JavaScript and TypeScript are highlighted by what they say,
> tags, types, parameter names and `{@link}` targets, instead of one comment colour, and
> the types and links in them navigate like code: `M-.`, Ctrl+click, occurrences.

## What happens

- In a `/** … */` comment, `@param`, `@returns`, `@typedef` and the other tags, the
  `{types}`, the parameter names and `{@link Target}` each get their own colour, over the
  parser's plain comment colour. Prose stays prose; a tag in quotes stays text. Several
  tags on one line work: `/** @param {User} user @param {Options} options */`.
- It works wherever JavaScript is: `.js`/`.ts` and their variants, the scripts of HTML,
  Vue and Svelte, Astro's frontmatter and expressions, and JS/TS fences in Markdown.
  Ordinary comments, strings, template literals and regexps are left alone; Java and CSS
  doc comments keep their own styles.
- **Types navigate.** In indexed scripts, `M-.` or Ctrl+click on a type, parameter name
  or link target in a JSDoc comment goes to its definition, at the buffer's revision;
  `M-?` finds references; the occurrences of the symbol under the cursor light up, as in
  code. Typedefs, callbacks, record properties, `@import` bindings and inline
  `import("./types.js").User` types take part. `@param`, `@type` and `@returns` also type
  receivers and return values for JavaScript member navigation; an explicit TypeScript
  annotation takes precedence. Code fences in Markdown are highlighted only.
- Unfinished comments, multiline types, nested records, unions, generics and optional
  defaults (`[name="x"]`) are read without losing the rest of the comment.

**Try it:** `./scripts/make-jsdoc-sample.sh` creates `sample-jsdoc/` (in
`$REVIEW_ME_SAMPLES` when set, else the project root). Its README lists navigation and
reference checks, and the generator prints the `npm --prefix … start` that runs it without
installing dependencies. Running it again keeps existing samples and edits.

## How it works

1. **Which comments.** Language loaders mark the JavaScript data facet with
   `jsdoc: true` (`editor/languages.ts`'s `withJSDoc`), so the highlighter can tell a
   JavaScript block comment from another language's, including inside mixed-language
   overlays (Vue, Astro, Markdown fences).
2. **Tokens.** `jsdocTokens` reads a comment's text, with its line prefixes masked so
   offsets stay in the original, and returns tag, type, name and link tokens with exact
   ranges.
3. **Highlighting.** `jsdocHighlight`, a view plugin, follows the mounted syntax trees and
   overlays, masks excluded ranges (such as Markdown quote prefixes), decorates only the
   visible ranges, and caches each comment's tokens until the document or parse changes.
   Its styles come before Swiper's match styles, so a search match still wins.
4. **Navigation.** The backend parses JSDoc into the JavaScript index (`xref/js/jsdoc.rs`'s
   `collect`): type references, `@typedef`/`@callback` declarations and
   `import('x')` types, each with source positions. They resolve through the same
   [cross-reference](../3-navigation/cross-references-javascript.md) machinery as code,
   including typing a receiver from a `@type` or `@param` annotation.
5. **Occurrences.** `isJSDocSymbolAt` tells the [occurrence](file-viewer.md) highlighter
   that a word inside a comment is a symbol, so it asks the index rather than skipping
   comments.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Tokenizing a comment | [`src/editor/jsdoc.ts:40`](../../src/editor/jsdoc.ts#L40) | `jsdocTokens`, `typeTags`, `nameTags`, `linkTags` |
| Highlighting | [`src/editor/jsdoc.ts:184`](../../src/editor/jsdoc.ts#L184) | `jsdocHighlight` |
| Symbols in comments | [`src/editor/jsdoc.ts:116`](../../src/editor/jsdoc.ts#L116) | `isJSDocSymbolAt` |
| Which languages | [`src/editor/languages.ts:36`](../../src/editor/languages.ts#L36) | `withJSDoc`, `languages` |
| Docs in the index | [`src-tauri/src/xref/js/jsdoc.rs:644`](../../src-tauri/src/xref/js/jsdoc.rs#L644) | `collect`, `Docs`, `Declaration`, `Reference` |

## Code

Only `/**` comments in JavaScript, visible ones, and each only once until it changes
([`src/editor/jsdoc.ts:201`](../../src/editor/jsdoc.ts#L201)):

```ts
for (const { from, to } of visibleRanges) {
  commentsIn(syntaxTree(state), 0, from, to, (start, end, regions) => {
    if (comments.has(start) || !state.languageDataAt<boolean>("jsdoc", start + 2).includes(true)) return;
    if (state.sliceDoc(start, start + 3) !== "/**" || state.sliceDoc(start, start + 4) === "/***") return;
    const cached = this.comments.get(start);
    if (cached?.to === end) {
      comments.set(start, cached);
    } else {
      // … tokenize the comment's text within its regions
    }
  });
}
```

## Decisions

- **A separate highlighter, not a grammar change.** The JavaScript parser stays untouched;
  JSDoc is read from the comment's text, so every host language gets it for free.
- **Visible ranges only.** A long file's comments cost nothing until they are on screen.
- **Types are code.** In JavaScript projects, JSDoc is where the types live; a reviewer
  needs to reach them as they would a TypeScript annotation.

## Tests

- `tests/jsdoc.ts` (`npm run test:jsdoc`): precise token ranges; repeated tags; nested
  records, quoted braces, unions, generics and defaults; multiline and unfinished
  comments; every JS/TS extension; strings, regexps and ordinary comments untouched; Java
  and CSS keep their styles; HTML, Vue, Svelte, Astro and Markdown overlays keep source
  offsets; only visible ranges are decorated; coexistence with flags, word diffs, Swiper
  and Vim.
- `tests/jsdoc-navigation.ts`: `M-.` from JSDoc at the selected revision and jump-back;
  Ctrl+click uses the type's column; other-window definitions; occurrence lookups reject
  stale replies.
- `src-tauri/src/xref/js/tests.rs`: `jsdoc_types_and_typed_receivers_navigate`,
  `jsdoc_typedef_properties_and_import_types`,
  `jsdoc_annotations_do_not_leak_to_locals_nested_functions_or_other_values`,
  `jsdoc_links_use_individual_symbol_spans_and_utf16_columns`,
  `jsdoc_revision_selection_and_embedded_scripts_preserve_positions`.

## To change

- **A tag that carries a type or a name:** `typeTags` / `nameTags` in `editor/jsdoc.ts`,
  and the matching tag handling in `xref/js/jsdoc.rs`.
- **The colours:** the `.cm-jsdoc-*` rules in `editor/gruber-darker.ts`, kept before Swiper's match styles.

## See also

- [The file viewer](file-viewer.md): occurrences and the editor.
- [Cross-references in JavaScript and TypeScript](../3-navigation/cross-references-javascript.md).
