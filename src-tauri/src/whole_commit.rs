//! Marking commits reviewed as a whole: every review unit of each commit's diff (against
//! its first parent) that no reviewed tag covers yet, in that commit's scope — `r` on
//! every file row at once, for one commit or a selection of the log's.

use std::path::Path;

use git2::Repository;
use serde::Serialize;

use crate::commits;
use crate::coverage;
use crate::diff::{self, DiffSpec};
use crate::error::{AppError, AppResult};
use crate::tags::{self, MarkTarget, ReviewScope};

/// How much of a commit reviewing it as a whole would mark.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WholeCommit {
    pub oid: String,
    /// The commit's review units: text hunks, and binary or hunkless files.
    pub total: u32,
    /// The units no reviewed tag covers yet — flagged and ignored ones included.
    pub unreviewed: u32,
    /// The marks that would review them.
    #[serde(skip)]
    pub marks: Vec<MarkTarget>,
}

/// What reviewing each of `oids` as a whole would mark. Every oid must be a full one
/// naming a commit — an abbreviation would split the commit's review into a second
/// scope — and one that isn't fails the whole batch.
pub fn plan(repo: &Repository, root: &Path, oids: &[String]) -> AppResult<Vec<WholeCommit>> {
    oids.iter()
        .map(|oid| {
            let resolved = commits::resolve(repo, oid)?;
            if resolved.oid.to_string() != *oid {
                return Err(AppError::Repo(format!("{oid} is not a full commit id")));
            }
            let spec = DiffSpec::Commit {
                oid: oid.clone(),
                branch_ref: None,
            };
            let files = diff::compute(repo, &spec)?.files;
            let store = tags::load(root, &ReviewScope::Commit { oid: oid.clone() })?;
            let marks = coverage::unreviewed(&files, &store);
            Ok(WholeCommit {
                oid: oid.clone(),
                total: coverage::summarize(&files, &store).total,
                unreviewed: marks.len() as u32,
                marks,
            })
        })
        .collect()
}

/// Mark each of `oids` reviewed as a whole, in one write: every commit, or (when any
/// can't be planned) none. Returns the plan it carried out.
pub fn mark_reviewed(repo: &Repository, root: &Path, oids: &[String]) -> AppResult<Vec<WholeCommit>> {
    let plan = plan(repo, root, oids)?;
    let batch: Vec<_> = plan
        .iter()
        .map(|c| (ReviewScope::Commit { oid: c.oid.clone() }, c.marks.clone()))
        .collect();
    tags::add_reviewed_batch(root, &batch)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coverage::{summarize, Coverage};
    use crate::tags::{AnchorKind, AnchorSide};
    use crate::test_support::TestRepo;

    /// A base, then a commit with four units: two hunks in `a.txt` (lines 2 and 18,
    /// far enough apart not to merge), a pure deletion in `b.txt` and a binary file.
    fn fixture() -> (TestRepo, String) {
        let fixture = TestRepo::new();
        let lines: Vec<String> = (1..=20).map(|n| format!("a{n}")).collect();
        fixture.write("a.txt", format!("{}\n", lines.join("\n")));
        fixture.write("b.txt", "b1\nb2\nb3\nb4\nb5\n");
        fixture.commit("base");
        let mut edited = lines.clone();
        edited[1] = "A2".into();
        edited[17] = "A18".into();
        fixture.write("a.txt", format!("{}\n", edited.join("\n")));
        fixture.write("b.txt", "b1\nb2\nb5\n");
        fixture.write("logo.bin", b"bin\0ary");
        let oid = fixture.commit("work");
        (fixture, oid)
    }

    fn scope(oid: &str) -> ReviewScope {
        ReviewScope::Commit { oid: oid.into() }
    }

    fn coverage_of(fixture: &TestRepo, oid: &str) -> Coverage {
        let spec = DiffSpec::Commit {
            oid: oid.into(),
            branch_ref: None,
        };
        let files = diff::compute(&fixture.repo, &spec).unwrap().files;
        summarize(&files, &tags::load(fixture.path(), &scope(oid)).unwrap())
    }

    #[test]
    fn marks_every_unit_on_its_own_side_and_says_how_many() {
        let (fixture, oid) = fixture();
        let planned = plan(&fixture.repo, fixture.path(), &[oid.clone()]).unwrap();
        assert_eq!((planned[0].total, planned[0].unreviewed), (4, 4));
        // Nothing is written by planning.
        assert!(tags::load(fixture.path(), &scope(&oid)).unwrap().reviewed.is_empty());

        let done = mark_reviewed(&fixture.repo, fixture.path(), &[oid.clone()]).unwrap();
        assert_eq!(done[0].unreviewed, 4);
        let store = tags::load(fixture.path(), &scope(&oid)).unwrap();
        let mut sides: Vec<_> = store
            .reviewed
            .iter()
            .map(|t| (t.anchor.file.as_str(), t.anchor.side, t.anchor.kind, t.anchor.stale))
            .collect();
        sides.sort_by_key(|(file, ..)| *file);
        assert_eq!(
            sides,
            [
                ("a.txt", AnchorSide::New, AnchorKind::Hunk, false),
                ("a.txt", AnchorSide::New, AnchorKind::Hunk, false),
                ("b.txt", AnchorSide::Old, AnchorKind::Hunk, false),
                ("logo.bin", AnchorSide::File, AnchorKind::File, false),
            ]
        );
        assert_eq!(
            coverage_of(&fixture, &oid),
            Coverage { total: 4, reviewed: 4, flagged: 0, ignored: 0 }
        );
    }

    #[test]
    fn skips_reviewed_units_marks_flagged_ones_and_keeps_flags_and_ignores() {
        let (fixture, oid) = fixture();
        let root = fixture.path();
        let s = scope(&oid);
        tags::add_reviewed(root, &s, "logo.bin", 0, 0, AnchorKind::File, AnchorSide::File).unwrap();
        let flagged = tags::add_flag(
            root, &s, "a.txt", 2, 2, AnchorKind::Range, AnchorSide::New, Some("fix".into()), None,
        )
        .unwrap()
        .flags[0]
            .id
            .clone();
        tags::add_ignored(root, &s, "b.txt", 3, 4, AnchorKind::Hunk, AnchorSide::Old).unwrap();

        let planned = plan(&fixture.repo, root, &[oid.clone()]).unwrap();
        assert_eq!((planned[0].total, planned[0].unreviewed), (4, 3));
        mark_reviewed(&fixture.repo, root, &[oid.clone()]).unwrap();

        let store = tags::load(root, &s).unwrap();
        assert_eq!(store.reviewed.len(), 4, "every unit has exactly one reviewed tag");
        assert_eq!(store.flags.len(), 1);
        assert_eq!(store.flags[0].note.as_deref(), Some("fix"));
        assert_eq!(store.ignored.len(), 1);
        assert_eq!(
            coverage_of(&fixture, &oid),
            Coverage { total: 4, reviewed: 2, flagged: 1, ignored: 1 }
        );

        // Resolving the flag later leaves its unit reviewed, not back in To review.
        tags::resolve_flags(root, &[tags::FlagRef { scope: s.clone(), id: flagged }]).unwrap();
        assert_eq!(
            coverage_of(&fixture, &oid),
            Coverage { total: 4, reviewed: 3, flagged: 0, ignored: 1 }
        );

        // A second time there is nothing left, and nothing is added.
        assert_eq!(plan(&fixture.repo, root, &[oid.clone()]).unwrap()[0].unreviewed, 0);
        mark_reviewed(&fixture.repo, root, &[oid.clone()]).unwrap();
        assert_eq!(tags::load(root, &s).unwrap().reviewed.len(), 4);
    }

    #[test]
    fn marks_only_the_named_commit_scopes() {
        let (fixture, first) = fixture();
        let root = fixture.path();
        fixture.write("c.txt", "new\n");
        let second = fixture.commit("second");
        // The same path and lines in the worktree and in the other commit stay apart.
        tags::add_flag(
            root, &ReviewScope::Worktree, "a.txt", 2, 2, AnchorKind::Range, AnchorSide::New, None, None,
        )
        .unwrap();

        mark_reviewed(&fixture.repo, root, &[first.clone()]).unwrap();
        assert!(tags::load(root, &scope(&second)).unwrap().reviewed.is_empty());
        let worktree = tags::load(root, &ReviewScope::Worktree).unwrap();
        assert!(worktree.reviewed.is_empty());
        assert_eq!(worktree.flags.len(), 1);

        let both = mark_reviewed(&fixture.repo, root, &[first.clone(), second.clone()]).unwrap();
        assert_eq!(
            both.iter().map(|c| (c.total, c.unreviewed)).collect::<Vec<_>>(),
            [(4, 0), (1, 1)]
        );
        assert_eq!(coverage_of(&fixture, &second).reviewed, 1);
        assert_eq!(coverage_of(&fixture, &first).reviewed, 4);
    }

    #[test]
    fn a_root_commit_reviews_as_all_added() {
        let fixture = TestRepo::new();
        fixture.write("one.txt", "1\n2\n");
        fixture.write("two.txt", "x\n");
        let oid = fixture.commit("root");
        let done = mark_reviewed(&fixture.repo, fixture.path(), &[oid.clone()]).unwrap();
        assert_eq!((done[0].total, done[0].unreviewed), (2, 2));
        assert_eq!(
            coverage_of(&fixture, &oid),
            Coverage { total: 2, reviewed: 2, flagged: 0, ignored: 0 }
        );
    }

    #[test]
    fn a_bad_oid_fails_the_whole_batch_without_writing() {
        let (fixture, oid) = fixture();
        let root = fixture.path();
        let short = oid[..7].to_string();
        for bad in [short.clone(), "0".repeat(40), "HEAD".to_string()] {
            assert!(
                mark_reviewed(&fixture.repo, root, &[oid.clone(), bad.clone()]).is_err(),
                "{bad} was accepted"
            );
            assert!(tags::load(root, &scope(&oid)).unwrap().reviewed.is_empty());
            assert!(tags::load(root, &scope(&short)).unwrap().reviewed.is_empty());
        }
        assert!(!root.join(".review-me/tags.json").exists());
    }

    #[test]
    fn a_commit_with_no_changes_has_nothing_to_mark() {
        let (fixture, _) = fixture();
        let head = fixture.repo.head().unwrap().peel_to_commit().unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let empty = fixture
            .repo
            .commit(Some("HEAD"), &signature, &signature, "empty", &head.tree().unwrap(), &[&head])
            .unwrap()
            .to_string();
        let done = mark_reviewed(&fixture.repo, fixture.path(), &[empty]).unwrap();
        assert_eq!((done[0].total, done[0].unreviewed), (0, 0));
        assert!(!fixture.path().join(".review-me/tags.json").exists());
    }
}
