# Search

> `C-s` is Swiper. Matching lines are listed in the minibuffer as you type, and the buffer
> follows the selected one. You can use it in a file, the diff, the log and help. An
> accepted search stays: `n` / `N` repeat it in any buffer, Vim's `/` feeds the same
> search, and `:noh` hides the highlights as Evil does.

## What happens

- **`C-s`** (`M-x swiper`) opens the search in the minibuffer: up to ten numbered lines
  that match, with the selected one in the middle. In a file, the cursor goes to the
  first match and the view recentres only when the match is off screen. Every match in
  view is lit.
- **The query is ivy's.** Words separated by a space must all match, in that order.
  Words after a `!` must not match. Case is ignored until you type a capital. Each word
  is a regexp written as in Emacs, so `(` and `|` match themselves and `\(` makes a
  group. A word that isn't a valid regexp is matched literally. Two spaces stand for one
  literal space.
- **`C-s` / `C-r`** (or `C-n` / `C-p`) move through the matches. **`RET`** stays there,
  and [`M-,`](jump-history.md) goes back to where the search started. **`C-g`** puts the
  cursor, selection and scroll back. `C-s` on an empty query brings back the last
  search, and **`M-n`** inserts the symbol at the cursor.
- **Narrowing keeps your place.** The selection is held as a line, so typing more keeps
  it on that line, or moves on to the next match.
- **The diff** searches every row (file paths, hunk headers, lines and notes) with
  everything unfolded, so files, hunks and sections you folded are found too. Each match
  is labelled with where it is: `Foo.java:70 +`, `modified`. The match being shown is
  unfolded, and folds again when you move on. `RET` leaves the last one open, and `C-g`
  puts every fold back. **Help** and the **file tree** can be searched as well.
- **Deleted lines count in files** while the tree shows changed files (`C-x v c`): each
  one is searched above where it was, labelled with its old number and `−`. Searching
  never shows deleted lines that are hidden.
- **The search stays.** After `RET` in Swiper, or Vim's `/`, `?`, `*` or `#` in a file,
  the search is shared: its matches stay highlighted in open files, the diff, the tree
  and help, across buffer switches.
- **`n` / `N`** (`M-x search-next` / `search-prev`) repeat it from the cursor, wrapping
  around. In a file they visit each occurrence, even several on one line. In a list they
  visit matching rows, and in the diff they unfold the row they land on. Files and the
  diff take a count (`3n`). `N` goes against the search's own direction, so it goes
  forwards after a `?` search.
- **`:noh`** or `:nohlsearch`, then `RET`, hides the highlights in every buffer, but the
  search is kept: `n` brings them back. `ESC` and `C-g` cancel a prompt or a selection
  without clearing anything. A cancelled or invalid Vim search leaves the previous one in
  place. `:` doesn't take other commands.
- **The log has its own search.** `C-s` there opens **Search commits** over the loaded
  commit subjects. It always starts empty and doesn't share its query or highlights with
  the other buffers. Its `n` / `N` repeat only that search, and it's forgotten when the
  log lists another range.
- In Vim insert mode, `:`, `n` and `N` type themselves. Note and commit editors keep
  Vim's own search.

## How it works

1. **The matcher.** `compileSwiper` splits the query into positive and negative words,
   turns each Emacs-style word into a JavaScript regexp (`fromEmacs`, falling back to
   `escapeRegExp`), and joins the positive words with `.*?` into a single regexp with a
   named group per word. This gives both the highlight spans and the full occurrences.
2. **The prompt.** `SwiperPrompt` reads a `swiper` minibuffer request: the lines, their
   labels (line numbers, short oids) and a starting row. It calls `onMove` as the
   selection changes, `onAccept` on `RET` and `onCancel` on `C-g`. Unless the request has
   `shareSearch: false`, accepting saves the query in `useSearchStore`.
3. **Files.** `editor/swiper.ts`'s `swiper(view)` builds the searched lines: the
   document plus, when `showRemoved` is on, the removed lines of each shown block
   (`searchedLines`). The cursor goes to a removed line's block and, a frame later,
   `scrollToRemoved` brings the widget's line on screen. A view plugin decorates matches
   in `visibleRanges`, and lights removed lines through CSS highlights.
4. **Lists.** The diff, help and the tree register a starter with `setListSwiper`.
   `swipeList` drives a list through `show` and `restore`. The diff searches the rows of
   `buildRows` with everything unfolded and shows a hit by `setFolds(reveal(original,
   row))`, always starting from its original folds.
5. **Dispatch.** `swiperHere` sends `C-s` and `n` / `N` to the buffer that has the
   keyboard: the tree, the diff, the log, help, or the selected window's file.
6. **The shared search.** `useSearchStore` holds the query, the `matcher`, whether its
   marks are `visible`, and its `direction`. `repeatSearch` reveals the marks and steps
   from the live cursor. Files keep an occurrence index per document, blocks and matcher,
   so `n` can binary-search it instead of rescanning.
7. **Vim's search.** The `swiperMarks` plugin watches `/` and `?` prompts and the `*` /
   `#` keys. Once a search is accepted, `adoptNative` takes Vim's query regexp into the
   store (`acceptNative`, through `compileSearchRegexp`), keeping its syntax, case, word
   boundaries and direction, and clears Vim's own overlay so a single set of highlights
   remains.
8. **`:noh`.** `openSearchCommand` reads the `:` prompt. A prefix of `nohlsearch` of at
   least three letters calls `clear` and `clearNativeSearchHighlights`.
9. **List highlights.** `markMatches` paints matches as CSS custom highlights, grouped by
   owner so that a window never erases another window's marks. It deletes each highlight
   name before setting it again.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| The matcher | [`src/lib/swiper.ts:76`](../../src/lib/swiper.ts#L76) | `compileSwiper`, `compileSearchRegexp`, `nextSwiperHit`, `nearestHit` |
| The prompt | [`src/components/SwiperPrompt.tsx:49`](../../src/components/SwiperPrompt.tsx#L49) | `SwiperPrompt`, `HEIGHT` |
| Files | [`src/editor/swiper.ts:305`](../../src/editor/swiper.ts#L305) | `swiper`, `searchedLines`, `swiperHighlight` |
| Dispatch | [`src/editor/swiper.ts:410`](../../src/editor/swiper.ts#L410) | `swiperHere` |
| Lists | [`src/lib/swiper-list.ts:47`](../../src/lib/swiper-list.ts#L47) | `swipeList`, `setListSwiper`, `markMatches` |
| The shared search | [`src/state/search.ts:6`](../../src/state/search.ts#L6) | `useSearchStore` |
| Repeat and `:noh` | [`src/lib/search.ts:47`](../../src/lib/search.ts#L47) | `repeatSearch`, `openSearchCommand`, `clearNativeSearchHighlights` |
| The log's own search | [`src/components/LogBuffer.tsx:234`](../../src/components/LogBuffer.tsx#L234) | `startSwiper`, `shareSearch: false` |

## Code

ivy's words, as one regexp with a group per word
([`src/lib/swiper.ts:83`](../../src/lib/swiper.ts#L83)):

```ts
const flags = input === input.toLowerCase() ? "i" : "";
// Each word a named group, so its own `\(…\)` groups can't shift where it is.
const names = positive.map((_, i) => `w${i}`);
const all = positive.length
  ? new RegExp(
      positive.map((w, i) => `(?<${names[i]}>${wordSource(w)})`).join(".*?"),
      // `d` reports where each group matched.
      `${flags}dg`,
    )
  : null;
```

The search that `n` and `N` repeat
([`src/state/search.ts:6`](../../src/state/search.ts#L6)):

```ts
export const useSearchStore = create<{
  query: string;
  matcher: SwiperMatcher | null;
  visible: boolean;
  direction: 1 | -1;
  // …
}>((set) => ({
  // …
  accept: (query) => set({ query, matcher: compileSwiper(query), visible: true, direction: 1 }),
  acceptNative: (pattern, reversed) => set({
    query: pattern.source, matcher: compileSearchRegexp(pattern), visible: true, direction: reversed ? -1 : 1,
  }),
  reveal: () => set((s) => s.visible ? s : { visible: true }),
  clear: () => set((s) => s.visible ? { visible: false } : s),
}));
```

## Decisions

- **Swiper, not a find panel.** CodeMirror's search keymap is off in every editor, so
  `C-f` is Vim's page down again. A list of the matching lines shows the whole result at
  once, the way Emacs users expect.
- **One search for every buffer.** Looking for a name, you move between the diff, the
  file and the tree; the search goes with you, as Evil's does.
- **Folded rows are searched.** A match hidden by a fold is still a match, so the diff
  unfolds only the row it shows and folds it again when you move on.
- **Deleted lines are only searched while visible.** Searching what you can't see would
  move the cursor to nothing.
- **The log keeps its own search.** A subject search would light up unrelated words in
  the diff and the files, and a code search would mean nothing over commit subjects.
- **CSS highlights for lists.** Rows are already split into word-diff spans and path
  pieces. Highlights mark text ranges without changing that markup. WebKitGTK repaints
  only when a highlight name is added, which is why each name is deleted before it is
  set.

## Tests

`tests/search.tsx` (`npm run test:search`): multi-word and zero-width queries and counts;
highlights, `n` / `N`, wrapping and counts in files; `:noh` and `:nohlsearch`;
insert-mode literals; cancelled and invalid colon commands; Vim word, regex, smart-case
and backward searches shared with Swiper across files and diffs; cancelled native
searches; `:noh` from help, the tree, an empty project buffer and the start screen; the
match index reused and invalidated; split windows; the tree's highlights; Vim find
motions with `/` and `:`; modal editors keeping native search; deleted lines followed
only while visible; diff repeats revealing folded matches; the log's own search, which
starts empty each time and resets when the log's range changes.

## To change

- **The minibuffer's height:** `HEIGHT` in `SwiperPrompt.tsx`.
- **The query syntax:** `compileSwiper` and `words` in `lib/swiper.ts`.
- **A new searchable list:** register its starter with `setListSwiper`, build a
  `ListSearch`, and light matches with `markMatches`. Unregister both when it unmounts.

## See also

- [Repository search](repository-search.md): across every file.
- [The diff buffer](../1-reviewing/diff-buffer.md) and [the commits buffer](../1-reviewing/commits-buffer.md): what their search walks.
- [The file viewer](../2-project/file-viewer.md): deleted lines and Vim.
