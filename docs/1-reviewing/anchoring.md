# Anchoring

> A mark is tied to the code itself, not to a line number. Each one records the lines'
> content, which side of the diff it is on and which comparison it belongs to. When the
> file changes, the mark finds its lines again, follows them if they moved, and goes stale
> if they are gone, so a rewrite never inherits a review it didn't get.

## What happens

- Marks live in `<repo>/.review-me/tags.json`. review-me adds `/.review-me/` to the
  repository's `.git/info/exclude`, git's *local* ignore file, so the folder never shows
  in `git status`, in the diff, or in an agent's `git add -A`, and the project's own
  `.gitignore` is never touched.
- **Small edits above a marked region don't lose the mark.** If ten lines are inserted
  above a reviewed hunk, the mark moves down ten lines with it.
- **A region that was rewritten goes stale.** Its mark no longer counts for coverage, so
  new code is never shown as reviewed.
- **Each comparison has its own marks.** Reviewing a hunk in `master...feature` marks
  nothing in the working-tree diff, in another branch pair, or in the single commit that
  introduced the lines, even when the paths and line numbers are identical. `M-x clear`
  only wipes the comparison on screen.
- **Branch and commit marks read the compared trees**, so a dirty checkout doesn't affect
  them. A branch pair is identified by its ref names: when the branch gets new commits,
  its marks re-anchor against the new tip. A commit is identified by its full oid: its
  marks can't move at all, and survive even the deletion of the branch you picked it
  from.
- Marks written before scopes existed load as working-tree marks and keep meaning exactly
  what they did.
- Rebasing or amending a commit gives it a new oid, so its review stays on the old one.

## How it works

1. **The anchor.** Every mark has an `Anchor`: `file`, a 1-based inclusive
   `startLine`..`endLine`, a `contentHash` (sha256 of those lines), up to 3 lines of
   context on each side, a `kind` (`file`, `hunk`, `range`, `commit`), a `side` and a
   `scope`.
2. **The side** says what the line numbers count:

   | Side | Anchors to | Used for |
   | --- | --- | --- |
   | `new` (default) | the new side's lines | added and modified hunks |
   | `old` | the old side's lines | pure-deletion hunks, deleted text files |
   | `file` | the file's `old:new` blob oids (no lines) | binary changes, notes on a whole file |
   | `commit` | nothing: the scope is the commit | a note on the whole commit |

3. **The scope** (`ReviewScope`) is `worktree`, `{branches, baseRef, targetRef}` or
   `{commit, oid}`. `tags::load(root, scope)` returns only that scope's marks. Dedup,
   `unmark_range` and `clear_scope` all filter by it too.
4. **The snapshot** decides what content a scope hashes. `Snapshot::Worktree` reads the
   working tree (new side) and `HEAD` (old side). `Snapshot::Trees` reads the merge base
   and target trees for a branch pair, or the first parent's and the commit's trees for a
   commit. Creating an anchor (`build_anchor`) and re-anchoring (`reanchor`) share it, so
   a mark is always checked against the same bytes it was made from.
5. **The frontend sends only the range.** It sends `(scope, file, startLine, endLine,
   kind, side)`; the backend computes the hash and context.
6. **Re-anchoring on every load**, by side:
   - lines: the hash at the stored position, else the closest position within ±200 lines
     with the same hash, else `stale: true`;
   - `file`: live while the path still has the blob pair it was made against, so a binary
     change reverted or committed goes stale, and a note on an unchanged file holds;
   - `commit`: always live.
7. **Missing evidence is not staleness.** When a snapshot can't be read at all (no
   repository, a branch or commit that no longer resolves), anchors are left exactly as
   stored. A root commit's missing old side is different: it is definitively empty.
   An anchor with an empty hash captured nothing to verify and stays live.
8. **Safe writes.** Every write goes through `review_dir::ensure`, which creates the folder
   and adds the exclusion (in the *common* git dir, so linked worktrees share it), then
   `storage::write` replaces the file atomically through a temporary file in the same
   folder. A corrupt or truncated `tags.json` is reported and never overwritten.

## Where it is

| Part | File | Symbol |
| --- | --- | --- |
| Anchor, sides, scopes | [`src-tauri/src/tags.rs:23`](../../src-tauri/src/tags.rs#L23) | `AnchorKind`, `AnchorSide`, `ReviewScope`, `Anchor` |
| What a scope reads | [`src-tauri/src/tags.rs:76`](../../src-tauri/src/tags.rs#L76) | `Snapshot`, `snapshot` |
| The stored marks | [`src-tauri/src/tags.rs:213`](../../src-tauri/src/tags.rs#L213) | `ReviewedTag`, `FlagTag`, `ResolvedFlag`, `IgnoredTag`, `TagStore` |
| Loading a scope | [`src-tauri/src/tags.rs:292`](../../src-tauri/src/tags.rs#L292) | `load`, `marked_scopes` |
| Making an anchor | [`src-tauri/src/tags.rs:615`](../../src-tauri/src/tags.rs#L615) | `build_anchor`, `anchor_in`, `capture` |
| Re-anchoring | [`src-tauri/src/tags.rs:688`](../../src-tauri/src/tags.rs#L688) | `reanchor`, `reanchor_lines`, `reanchor_file`, `SEARCH_WINDOW` |
| Reading and writing | [`src-tauri/src/tags.rs:591`](../../src-tauri/src/tags.rs#L591) | `read`, `write`, `TAGS_FILE` |
| The folder and its exclusion | [`src-tauri/src/review_dir.rs:29`](../../src-tauri/src/review_dir.rs#L29) | `ensure`, `exclude_locally`, `common_dir` |
| Atomic replacement | [`src-tauri/src/storage.rs:8`](../../src-tauri/src/storage.rs#L8) | `write` |
| Frontend types | [`src/types/tags.ts:13`](../../src/types/tags.ts#L13) | `ReviewScope`, `Anchor`, `scopeForSpec` |

## Code

Re-anchoring a line range: in place, else the nearest match in the window, else stale
([`src-tauri/src/tags.rs:703`](../../src-tauri/src/tags.rs#L703)):

```rust
// Still at the recorded position?
if let Some(hash) = window_hash(&lines, anchor.start_line as usize, span) {
    if hash == anchor.content_hash {
        anchor.stale = false;
        return;
    }
}

// Search a window around the original start for a block with the same hash,
// preferring the closest match.
let orig = anchor.start_line as i64;
let max_start = lines.len() as i64 - span as i64 + 1;
let lo = (orig - SEARCH_WINDOW).max(1);
let hi = (orig + SEARCH_WINDOW).min(max_start);
// …
match best {
    Some(start) => {
        anchor.start_line = start as u32;
        anchor.end_line = (start + span - 1) as u32;
        anchor.stale = false;
    }
    None => anchor.stale = true,
}
```

A snapshot that can't read a side leaves the anchor alone
([`src-tauri/src/tags.rs:688`](../../src-tauri/src/tags.rs#L688)):

```rust
fn reanchor(snapshot: Option<&Snapshot>, anchor: &mut Anchor) {
    let Some(snapshot) = snapshot else { return };
    if !snapshot.readable(anchor.side) {
        return;
    }
    match anchor.side {
        AnchorSide::File => reanchor_file(snapshot, anchor),
        // The scope names the commit, and nothing in it can move.
        AnchorSide::Commit => anchor.stale = false,
        side => reanchor_lines(snapshot.lines(side, &anchor.file), anchor),
    }
}
```

Loading returns only the scope's marks ([`src-tauri/src/tags.rs:292`](../../src-tauri/src/tags.rs#L292)):

```rust
pub fn load(root: &Path, scope: &ReviewScope) -> AppResult<TagStore> {
    let mut store = read(root)?;
    store.reviewed.retain(|t| t.anchor.scope == *scope);
    store.flags.retain(|t| t.anchor.scope == *scope);
    store.resolved_flags.retain(|t| t.flag.anchor.scope == *scope);
    store.ignored.retain(|t| t.anchor.scope == *scope);
    // …
```

## Decisions

- **Hash, not line numbers.** A line number alone would silently move a review onto
  whatever code ends up there. A hash proves the content is the same.
- **Stale rather than wrong.** When content can't be found, the mark is kept (so nothing
  is lost) but stops counting. Marking rewritten code as reviewed would be the worst
  failure for a review tool.
- **Scope the marks.** The same lines in two comparisons are two different reviews; a
  branch pair and that branch's tip commit render identically and still stay apart.
- **Ref names for branches, oids for commits.** A branch that moves is still the same
  review; a commit is immutable, and identifying it without its branch means deleting the
  branch can't orphan its marks.
- **`.git/info/exclude`, never `.gitignore`.** Writing `.gitignore` would itself be a
  change to the project under review.
- **Defaults keep old files meaningful.** `side` and `scope` are `#[serde(default)]`, so a
  `tags.json` from before they existed loads as new-side worktree marks.

## Tests

- `src-tauri/src/tags.rs`: `exact_match_keeps_anchor`, `reanchors_after_lines_inserted_above`,
  `marks_stale_when_content_gone`, `old_side_anchor_tracks_head_deletion`,
  `file_anchor_tracks_binary_change`, `legacy_tags_load_as_worktree_scope`,
  `branch_pairs_keep_identical_marks_isolated`,
  `branch_anchor_hashes_the_target_tree_not_the_worktree`,
  `branch_anchor_survives_a_moved_branch_but_goes_stale_when_the_content_does`,
  `unresolvable_branch_scope_leaves_anchors_alone`, `clearing_one_comparison_spares_the_others`,
  `commit_marks_outlive_the_branch_they_were_picked_from`,
  `root_commit_has_no_old_side_to_anchor_to`, `whole_file_notes_hold_on_changed_and_unchanged_files`.
- `src-tauri/src/tags_persistence_tests.rs`: blank storage loads empty; corrupt or
  truncated storage is reported and never overwritten; read-only storage rejects a save
  without losing the previous review; a foreign id can't modify another comparison.
- `src-tauri/src/review_dir.rs`: `ensure_creates_the_dir_and_excludes_it_once`,
  `keeps_existing_exclusions_and_respects_a_hand_written_one`,
  `a_linked_worktree_excludes_through_the_main_checkout`.
- `src-tauri/src/storage.rs`: `replaces_complete_json_without_leaving_temporary_files`,
  `a_blocked_destination_is_reported_without_creating_partial_state`.

## To change

- **How far a moved region is searched for:** `SEARCH_WINDOW` (200 lines).
- **Context kept with an anchor:** `CONTEXT_LINES` (3).
- **A new comparison mode:** a `ReviewScope` variant and a `snapshot` arm, so anchors in
  it know what to read.

## See also

- [Marks](marks.md): what is anchored.
- [Comparisons](comparisons.md): the scopes.
- [Data and files](../5-development/data-and-files.md): everything in `.review-me/`.
