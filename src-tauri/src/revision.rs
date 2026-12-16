use std::io::Read;
use std::path::Path;

use git2::{ObjectType, Oid, Repository, Tree, TreeWalkMode, TreeWalkResult};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Which snapshot of the repository itself (worktree or a commit) is being read.
/// Used both directly and as the `origin` of an `External` dependency source.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RepoRevision {
    Worktree,
    #[serde(rename_all = "camelCase")]
    Commit { oid: String },
}

impl RepoRevision {
    pub fn into_project_source(self) -> ProjectSource {
        match self {
            RepoRevision::Worktree => ProjectSource::Worktree,
            RepoRevision::Commit { oid } => ProjectSource::Commit { oid },
        }
    }
}

/// Where an external dependency file is read from, always validated against
/// discovered dependency roots for the repository.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExternalRoot {
    /// A directory inside a validated dependency root (`node_modules`, Cargo cache,
    /// `GOMODCACHE`, Python `.venv`/site-packages, stdlib).
    #[serde(rename_all = "camelCase")]
    Dir { path: String },
    /// A `.jar` / `-sources.jar` / `src.zip` archive; `rel` is the zip entry path.
    #[serde(rename_all = "camelCase")]
    Archive { archive: String },
    /// A bytecode `.jar` / `.jmod` rendered via `javap -p`; `rel` is `<pkg>/<Class>.java`.
    #[serde(rename_all = "camelCase")]
    Javap { archive: String },
}

/// Which snapshot of the repo project mode is reading. `Worktree` is the checkout on
/// disk; `Commit` is a resolved commit's tree — what branch comparison needs, so
/// opening a file from a `master...feature` diff shows *that branch's* content and
/// not whatever happens to be checked out; `External` is a read-only dependency file
/// opened via go-to-definition from `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProjectSource {
    Worktree,
    #[serde(rename_all = "camelCase")]
    Commit { oid: String },
    #[serde(rename_all = "camelCase")]
    External {
        root: ExternalRoot,
        origin: RepoRevision,
    },
}

impl ProjectSource {
    pub fn is_external(&self) -> bool {
        matches!(self, ProjectSource::External { .. })
    }

    pub fn repo_revision(&self) -> RepoRevision {
        match self {
            ProjectSource::Worktree => RepoRevision::Worktree,
            ProjectSource::Commit { oid } => RepoRevision::Commit { oid: oid.clone() },
            ProjectSource::External { origin, .. } => origin.clone(),
        }
    }

    /// The repository revision this source belongs to (`Worktree` or `Commit`).
    pub fn origin_source(&self) -> ProjectSource {
        self.repo_revision().into_project_source()
    }
}

impl Default for ProjectSource {
    fn default() -> Self {
        ProjectSource::Worktree
    }
}

/// The tree `source` names, or `None` for the working tree (read from disk instead).
pub fn tree<'r>(repo: &'r Repository, source: &ProjectSource) -> AppResult<Option<Tree<'r>>> {
    match source {
        ProjectSource::Worktree => Ok(None),
        ProjectSource::Commit { oid } => {
            let oid = Oid::from_str(oid)
                .map_err(|_| AppError::Repo(format!("not a valid object id: {oid}")))?;
            let commit = repo
                .find_commit(oid)
                .map_err(|e| AppError::Repo(format!("unknown commit {oid}: {e}")))?;
            Ok(Some(commit.tree()?))
        }
        ProjectSource::External { .. } => Err(AppError::Repo(
            "external dependency has no repository tree".into(),
        )),
    }
}

/// A repo-relative (or dependency-relative, for `External`) file's text content from `source`.
pub fn read_file(repo: &Repository, source: &ProjectSource, root: &Path, rel: &str) -> AppResult<String> {
    if let ProjectSource::External { root: ext_root, .. } = source {
        return crate::deps::read_external_text(root, ext_root, rel, None);
    }
    String::from_utf8(read_bytes(repo, source, root, rel, None)?)
        .map_err(|_| AppError::Repo(format!("{rel} is not valid UTF-8")))
}

/// The most `read_image` returns: an image past it is a reason to say so, not to ship it
/// across the IPC boundary and decode it.
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// A repo-relative file's raw bytes from `source`, for the viewer to show as an image —
/// whatever they are: the viewer decodes them, and says so when it can't.
pub fn read_image(repo: &Repository, source: &ProjectSource, root: &Path, rel: &str) -> AppResult<Vec<u8>> {
    if let ProjectSource::External { root: ext_root, .. } = source {
        return crate::deps::read_external_bytes(root, ext_root, rel, Some(MAX_IMAGE_BYTES));
    }
    read_bytes(repo, source, root, rel, Some(MAX_IMAGE_BYTES))
}

/// A repo-relative file's bytes from `source`, refused past `limit` bytes. The working
/// tree is read only inside the repository (a symlink may point within it); a revision
/// only from its own tree, never falling back to the disk.
fn read_bytes(
    repo: &Repository,
    source: &ProjectSource,
    root: &Path,
    rel: &str,
    limit: Option<u64>,
) -> AppResult<Vec<u8>> {
    let too_big = |limit: u64| {
        AppError::Repo(format!("{rel} is over the {} MiB limit", limit / (1024 * 1024)))
    };
    match tree(repo, source)? {
        None => {
            let full = root.join(rel);
            // Keep reads inside the repo root.
            let canonical = full.canonicalize()?;
            if !canonical.starts_with(root) {
                return Err(AppError::Repo("path escapes the repository".into()));
            }
            let Some(limit) = limit else {
                return Ok(std::fs::read(canonical)?);
            };
            let mut bytes = Vec::new();
            std::fs::File::open(canonical)?
                .take(limit + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                return Err(too_big(limit));
            }
            Ok(bytes)
        }
        Some(tree) => {
            let entry = tree
                .get_path(Path::new(rel))
                .map_err(|_| AppError::Repo(format!("{rel} is not in this revision")))?;
            let blob = entry.to_object(repo)?.peel_to_blob()?;
            if let Some(limit) = limit {
                if blob.size() as u64 > limit {
                    return Err(too_big(limit));
                }
            }
            Ok(blob.content().to_vec())
        }
    }
}

/// `(name, is_dir)` for the immediate children of `rel` in a committed tree.
pub fn list_tree_dir(
    repo: &Repository,
    tree: &Tree,
    rel: &str,
) -> AppResult<Vec<(String, bool)>> {
    let subtree = if rel.is_empty() {
        tree.clone()
    } else {
        match tree.get_path(Path::new(rel)) {
            Ok(entry) => entry.to_object(repo)?.peel_to_tree()?,
            // A directory that doesn't exist in this revision simply has no children.
            Err(_) => return Ok(Vec::new()),
        }
    };
    Ok(subtree
        .iter()
        .filter_map(|entry| {
            let name = entry.name()?.to_string();
            Some((name, entry.kind() == Some(ObjectType::Tree)))
        })
        .collect())
}

/// Every blob path in a committed tree, repo-relative and sorted — the revision's
/// answer to "all the files worth navigating".
pub fn tree_files(tree: &Tree) -> AppResult<Vec<String>> {
    let mut files = Vec::new();
    tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
        if entry.kind() == Some(ObjectType::Blob) {
            if let Some(name) = entry.name() {
                files.push(format!("{dir}{name}"));
            }
        }
        TreeWalkResult::Ok
    })?;
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .expect("git");
        assert!(out.status.success(), "git {args:?} failed");
    }

    /// `master` has `src/app.txt` + `keep.txt`; `feature` rewrites `src/app.txt`,
    /// adds `src/extra.txt`, and deletes `keep.txt`.
    fn repo_with_branch(root: &Path) {
        git(root, &["init", "-q", "-b", "master"]);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/app.txt"), "base content\n").unwrap();
        std::fs::write(root.join("keep.txt"), "on master\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "init"]);

        git(root, &["checkout", "-qb", "feature"]);
        std::fs::write(root.join("src/app.txt"), "branch content\n").unwrap();
        std::fs::write(root.join("src/extra.txt"), "only on feature\n").unwrap();
        std::fs::remove_file(root.join("keep.txt")).unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "feature work"]);
        git(root, &["checkout", "-q", "master"]);
    }

    fn source_for(repo: &Repository, refname: &str) -> ProjectSource {
        let oid = repo
            .find_reference(refname)
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .id();
        ProjectSource::Commit {
            oid: oid.to_string(),
        }
    }

    #[test]
    fn reads_file_content_from_the_named_revision() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        repo_with_branch(root);
        let repo = Repository::open(root).unwrap();
        let feature = source_for(&repo, "refs/heads/feature");

        // The checkout says "base content"; the revision must not.
        assert_eq!(
            read_file(&repo, &ProjectSource::Worktree, root, "src/app.txt").unwrap(),
            "base content\n"
        );
        assert_eq!(
            read_file(&repo, &feature, root, "src/app.txt").unwrap(),
            "branch content\n"
        );

        // A file deleted on the branch is readable from the base revision, and
        // missing from the branch's.
        let master = source_for(&repo, "refs/heads/master");
        assert_eq!(
            read_file(&repo, &master, root, "keep.txt").unwrap(),
            "on master\n"
        );
        assert!(read_file(&repo, &feature, root, "keep.txt").is_err());
    }

    #[test]
    fn lists_tree_directories_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        repo_with_branch(root);
        let repo = Repository::open(root).unwrap();
        let feature = source_for(&repo, "refs/heads/feature");
        let tree = tree(&repo, &feature).unwrap().unwrap();

        let top = list_tree_dir(&repo, &tree, "").unwrap();
        assert_eq!(top, vec![("src".to_string(), true)]);

        let mut src = list_tree_dir(&repo, &tree, "src").unwrap();
        src.sort();
        assert_eq!(
            src,
            vec![("app.txt".to_string(), false), ("extra.txt".to_string(), false)]
        );

        // A directory absent from the revision lists nothing rather than erroring.
        assert!(list_tree_dir(&repo, &tree, "nope").unwrap().is_empty());

        assert_eq!(
            tree_files(&tree).unwrap(),
            vec!["src/app.txt".to_string(), "src/extra.txt".to_string()]
        );
    }

    #[test]
    fn tree_reads_ignore_a_dirty_working_tree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        repo_with_branch(root);
        // Scribble over the checkout and add an untracked file.
        std::fs::write(root.join("src/app.txt"), "SCRIBBLE\n").unwrap();
        std::fs::write(root.join("src/untracked.txt"), "not committed\n").unwrap();

        let repo = Repository::open(root).unwrap();
        let feature = source_for(&repo, "refs/heads/feature");
        assert_eq!(
            read_file(&repo, &feature, root, "src/app.txt").unwrap(),
            "branch content\n"
        );
        let tree = tree(&repo, &feature).unwrap().unwrap();
        assert!(!tree_files(&tree)
            .unwrap()
            .contains(&"src/untracked.txt".to_string()));
    }

    #[test]
    fn worktree_reads_reject_paths_outside_the_repository() {
        let fixture = crate::test_support::TestRepo::new();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "outside").unwrap();
        let path = outside.path().join("secret.txt");
        // root.join must not allow an absolute path to bypass the boundary check.
        let error = read_file(&fixture.repo, &ProjectSource::Worktree, fixture.path(), path.to_str().unwrap()).unwrap_err();
        assert!(error.to_string().contains("path escapes the repository"));
        let parent = fixture.path().parent().unwrap();
        let sibling = tempfile::Builder::new().prefix("read-boundary-").tempfile_in(parent).unwrap();
        let rel = format!("../{}", sibling.path().file_name().unwrap().to_str().unwrap());
        assert!(read_file(&fixture.repo, &ProjectSource::Worktree, fixture.path(), &rel).unwrap_err().to_string().contains("path escapes the repository"));
    }

    #[cfg(unix)]
    #[test]
    fn worktree_reads_allow_internal_symlinks_and_reject_external_ones() {
        use std::os::unix::fs::symlink;
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("inside.txt", "inside");
        let outside = tempfile::NamedTempFile::new().unwrap();
        symlink("inside.txt", fixture.path().join("internal")).unwrap();
        symlink(outside.path(), fixture.path().join("external")).unwrap();
        assert_eq!(read_file(&fixture.repo, &ProjectSource::Worktree, fixture.path(), "internal").unwrap(), "inside");
        assert!(read_file(&fixture.repo, &ProjectSource::Worktree, fixture.path(), "external").unwrap_err().to_string().contains("path escapes the repository"));
    }

    #[test]
    fn invalid_utf8_is_an_error_for_both_worktree_and_committed_reads() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("binary.dat", [0xff, 0xfe, 0x80]);
        let oid = fixture.commit("invalid UTF-8");
        assert!(read_file(&fixture.repo, &ProjectSource::Worktree, fixture.path(), "binary.dat").is_err());
        let error = read_file(&fixture.repo, &ProjectSource::Commit { oid }, fixture.path(), "binary.dat").unwrap_err();
        assert!(error.to_string().contains("not valid UTF-8"));
    }

    #[test]
    fn invalid_or_unknown_commits_do_not_fall_back_to_the_worktree() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("file.txt", "must not be returned");
        for oid in ["bad", "1111111111111111111111111111111111111111"] {
            assert!(read_file(&fixture.repo, &ProjectSource::Commit { oid: oid.into() }, fixture.path(), "file.txt").is_err());
        }
    }

    /// A PNG's signature and a byte that is no UTF-8 anywhere: what a text read refuses.
    const PNG_BYTES: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0xff];

    #[test]
    fn images_read_as_raw_bytes_from_the_worktree_and_from_a_revision() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("img/logo.png", PNG_BYTES);
        let oid = fixture.commit("logo");
        // The checkout moves on; the revision keeps the bytes it committed.
        fixture.write("img/logo.png", [0x89, b'P', b'N', b'G']);
        let committed = ProjectSource::Commit { oid };

        assert_eq!(
            read_image(&fixture.repo, &committed, fixture.path(), "img/logo.png").unwrap(),
            PNG_BYTES
        );
        assert_eq!(
            read_image(&fixture.repo, &ProjectSource::Worktree, fixture.path(), "img/logo.png").unwrap(),
            [0x89, b'P', b'N', b'G']
        );
        // The same bytes are no text.
        assert!(read_file(&fixture.repo, &committed, fixture.path(), "img/logo.png").is_err());
    }

    #[test]
    fn byte_reads_are_refused_past_their_limit_on_both_sides() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("big.png", [7u8; 64]);
        let committed = ProjectSource::Commit { oid: fixture.commit("big") };
        for source in [&committed, &ProjectSource::Worktree] {
            let at_limit = read_bytes(&fixture.repo, source, fixture.path(), "big.png", Some(64));
            assert_eq!(at_limit.unwrap().len(), 64);
            let error = read_bytes(&fixture.repo, source, fixture.path(), "big.png", Some(63))
                .unwrap_err()
                .to_string();
            assert!(error.contains("big.png is over the"), "{error}");
        }
    }

    #[test]
    fn image_reads_keep_the_repository_boundary_and_the_revision() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("dir/inside.png", PNG_BYTES);
        let committed = ProjectSource::Commit { oid: fixture.commit("inside") };
        fixture.write("untracked.png", PNG_BYTES);
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.png"), PNG_BYTES).unwrap();
        let absolute = outside.path().join("secret.png");

        let read = |source: &ProjectSource, path: &str| {
            read_image(&fixture.repo, source, fixture.path(), path).map_err(|e| e.to_string())
        };
        assert!(read(&ProjectSource::Worktree, absolute.to_str().unwrap())
            .unwrap_err()
            .contains("path escapes the repository"));
        // Neither a missing path nor a folder is an image, and a revision never falls
        // back to what is on disk.
        for source in [&committed, &ProjectSource::Worktree] {
            assert!(read(source, "missing.png").is_err());
            assert!(read(source, "dir").is_err());
        }
        assert!(read(&committed, "untracked.png").unwrap_err().contains("is not in this revision"));
        let unknown = ProjectSource::Commit { oid: "1111111111111111111111111111111111111111".into() };
        assert!(read(&unknown, "dir/inside.png").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn image_reads_follow_internal_symlinks_and_refuse_external_ones() {
        use std::os::unix::fs::symlink;
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("inside.png", PNG_BYTES);
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(outside.path(), PNG_BYTES).unwrap();
        symlink("inside.png", fixture.path().join("internal.png")).unwrap();
        symlink(outside.path(), fixture.path().join("external.png")).unwrap();
        let read = |path: &str| read_image(&fixture.repo, &ProjectSource::Worktree, fixture.path(), path);
        assert_eq!(read("internal.png").unwrap(), PNG_BYTES);
        assert!(read("external.png").unwrap_err().to_string().contains("path escapes the repository"));
    }

    #[test]
    fn missing_files_and_directories_cannot_be_read_as_text() {
        let fixture = crate::test_support::TestRepo::new();
        fixture.write("dir/file.txt", "text");
        let source = ProjectSource::Commit { oid: fixture.commit("directory") };
        for source in [&source, &ProjectSource::Worktree] {
            for path in ["missing", "dir"] {
                assert!(read_file(&fixture.repo, source, fixture.path(), path).is_err());
            }
        }
    }
}
