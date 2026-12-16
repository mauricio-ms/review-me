//! External dependency roots, safe read-only file/archive access, and `javap`
//! signature rendering.
//!
//! Every external read is bounded to discovered dependency roots for the repository
//! (never arbitrary filesystem paths), keeping `Worktree` and `Commit` reads strictly
//! inside the repository while allowing read-only navigation into libraries.

pub mod go;
pub mod java;
pub mod js;
pub mod python;
pub mod rust;

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use crate::error::{AppError, AppResult};
use crate::revision::ExternalRoot;

/// Maximum uncompressed bytes read from an external file when no smaller caller limit
/// applies (protects against zip bombs or gigantic generated bundles).
pub const MAX_EXTERNAL_TEXT_BYTES: u64 = 16 * 1024 * 1024;

/// Discovered dependency cache and runtime roots for a repository.
///
/// Production code constructs this via `DepEnv::from_process(repo_root)`; tests can
/// build one with explicit temporary directories without mutating process-wide
/// environment variables.
#[derive(Debug, Clone)]
pub struct DepEnv {
    pub repo_root: PathBuf,
    pub maven_repo: Option<PathBuf>,
    pub gradle_cache: Option<PathBuf>,
    pub java_homes: Vec<PathBuf>,
    pub cargo_home: Option<PathBuf>,
    pub rust_sysroot: Option<PathBuf>,
    pub go_mod_cache: Option<PathBuf>,
    pub go_root: Option<PathBuf>,
    pub python_roots: Vec<PathBuf>,
    pub js_global_stores: Vec<PathBuf>,
    pub extra_roots: Vec<PathBuf>,
    pub javap_bin: PathBuf,
}

#[derive(Debug, Clone)]
struct ProbedToolchain {
    rust_sysroot: Option<PathBuf>,
    go_mod_cache: Option<PathBuf>,
    go_root: Option<PathBuf>,
    python_roots: Vec<PathBuf>,
    java_homes: Vec<PathBuf>,
}

static PROBED: OnceLock<ProbedToolchain> = OnceLock::new();
static JAVAP_CACHE: OnceLock<Mutex<HashMap<(PathBuf, String), String>>> = OnceLock::new();

fn javap_cache() -> &'static Mutex<HashMap<(PathBuf, String), String>> {
    JAVAP_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn run_stdout(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn probed() -> &'static ProbedToolchain {
    PROBED.get_or_init(|| {
        let rust_sysroot = std::env::var_os("RUST_SYSROOT")
            .map(PathBuf::from)
            .or_else(|| run_stdout("rustc", &["--print", "sysroot"]).map(PathBuf::from));

        let go_mod_cache = std::env::var_os("GOMODCACHE")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("GOPATH").map(|p| PathBuf::from(p).join("pkg/mod")))
            .or_else(|| run_stdout("go", &["env", "GOMODCACHE"]).map(PathBuf::from))
            .or_else(|| home_dir().map(|h| h.join("go/pkg/mod")));

        let go_root = std::env::var_os("GOROOT")
            .map(PathBuf::from)
            .or_else(|| run_stdout("go", &["env", "GOROOT"]).map(PathBuf::from))
            .or_else(|| {
                ["/usr/lib/go", "/usr/local/go"]
                    .iter()
                    .map(PathBuf::from)
                    .find(|p| p.join("src").is_dir())
            });

        let mut python_roots = Vec::new();
        if let Some(venv) = std::env::var_os("VIRTUAL_ENV").map(PathBuf::from) {
            collect_python_site_dirs(&venv, &mut python_roots);
        }
        if let Some(out) = run_stdout(
            "python3",
            &[
                "-c",
                "import sys, sysconfig; paths = [sysconfig.get_path('stdlib'), sysconfig.get_path('purelib'), sysconfig.get_path('platlib')] + sys.path; print('\\n'.join(p for p in paths if p))",
            ],
        ) {
            for line in out.lines() {
                let p = PathBuf::from(line.trim());
                if p.is_dir() && !python_roots.contains(&p) {
                    python_roots.push(p);
                }
            }
        }

        let mut java_homes = Vec::new();
        let mut push_jdk = |p: PathBuf| {
            if !p.is_dir() {
                return;
            }
            let canon = p.canonicalize().unwrap_or(p);
            if !java_homes.contains(&canon) {
                java_homes.push(canon);
            }
        };
        if let Some(jh) = std::env::var_os("JAVA_HOME").map(PathBuf::from) {
            push_jdk(jh);
        }
        // Check tool-manager and IDE JDK directories (mise, sdkman, IntelliJ, asdf, jenv).
        let mut jdk_parent_dirs: Vec<PathBuf> = Vec::new();
        if let Some(mise_data) = std::env::var_os("MISE_DATA_DIR").map(PathBuf::from) {
            jdk_parent_dirs.push(mise_data.join("installs/java"));
        }
        if let Some(h) = home_dir() {
            // sdkman's `current` symlink gets priority when present.
            push_jdk(h.join(".sdkman/candidates/java/current"));
            jdk_parent_dirs.push(h.join(".local/share/mise/installs/java"));
            jdk_parent_dirs.push(h.join(".sdkman/candidates/java"));
            jdk_parent_dirs.push(h.join(".jdks"));
            jdk_parent_dirs.push(h.join(".asdf/installs/java"));
            jdk_parent_dirs.push(h.join(".jenv/versions"));
        }
        jdk_parent_dirs.push(PathBuf::from("/usr/lib/jvm"));

        for parent in jdk_parent_dirs {
            if let Ok(entries) = std::fs::read_dir(&parent) {
                let mut found: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                // Reverse sort so higher versions (e.g. 25 > 21 > 17) come first.
                found.sort();
                found.reverse();
                for p in found {
                    push_jdk(p);
                }
            }
        }

        ProbedToolchain {
            rust_sysroot,
            go_mod_cache,
            go_root,
            python_roots,
            java_homes,
        }
    })
}

pub(crate) fn collect_python_site_dirs(venv: &Path, out: &mut Vec<PathBuf>) {
    let lib = venv.join("lib");
    if let Ok(entries) = std::fs::read_dir(&lib) {
        for entry in entries.flatten() {
            let site = entry.path().join("site-packages");
            if site.is_dir() && !out.contains(&site) {
                out.push(site);
            }
        }
    }
    let site_direct = venv.join("site-packages");
    if site_direct.is_dir() && !out.contains(&site_direct) {
        out.push(site_direct);
    }
}

impl DepEnv {
    /// Discover dependency roots for `repo_root` from standard environment variables,
    /// caches, and toolchain probes.
    pub fn from_process(repo_root: &Path) -> Self {
        let home = home_dir();
        let probe = probed();

        let maven_repo = std::env::var_os("MAVEN_REPO")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".m2/repository")));

        let gradle_cache = std::env::var_os("GRADLE_USER_HOME")
            .map(|g| PathBuf::from(g).join("caches/modules-2/files-2.1"))
            .or_else(|| {
                home.as_ref()
                    .map(|h| h.join(".gradle/caches/modules-2/files-2.1"))
            });

        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".cargo")));

        let mut python_roots = Vec::new();
        for candidate in [".venv", "venv", ".env"] {
            let venv = repo_root.join(candidate);
            if venv.is_dir() {
                collect_python_site_dirs(&venv, &mut python_roots);
            }
        }
        for p in &probe.python_roots {
            if !python_roots.contains(p) {
                python_roots.push(p.clone());
            }
        }

        let mut js_global_stores = Vec::new();
        if let Some(pnpm) = std::env::var_os("PNPM_HOME").map(PathBuf::from) {
            js_global_stores.push(pnpm);
        }
        if let Some(h) = &home {
            for rel in [
                ".local/share/pnpm/store",
                ".pnpm-store",
                ".yarn",
                ".cache/yarn",
                ".cache/pnpm",
            ] {
                let p = h.join(rel);
                if p.is_dir() {
                    js_global_stores.push(p);
                }
            }
        }

        let javap_bin = probe
            .java_homes
            .iter()
            .map(|jh| jh.join("bin/javap"))
            .find(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("javap"));

        DepEnv {
            repo_root: repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf()),
            maven_repo,
            gradle_cache,
            java_homes: probe.java_homes.clone(),
            cargo_home,
            rust_sysroot: probe.rust_sysroot.clone(),
            go_mod_cache: probe.go_mod_cache.clone(),
            go_root: probe.go_root.clone(),
            python_roots,
            js_global_stores,
            extra_roots: Vec::new(),
            javap_bin,
        }
    }

    #[cfg(test)]
    pub fn empty_for_test(repo_root: &Path) -> Self {
        DepEnv {
            repo_root: repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf()),
            maven_repo: None,
            gradle_cache: None,
            java_homes: Vec::new(),
            cargo_home: None,
            rust_sysroot: None,
            go_mod_cache: None,
            go_root: None,
            python_roots: Vec::new(),
            js_global_stores: Vec::new(),
            extra_roots: Vec::new(),
            javap_bin: PathBuf::from("javap"),
        }
    }

    /// Canonical directories from which external dependency reads are permitted.
    fn allowed_external_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        let mut push = |p: PathBuf| {
            if let Ok(c) = p.canonicalize() {
                if !roots.contains(&c) {
                    roots.push(c);
                }
            }
        };

        if let Some(p) = &self.maven_repo {
            push(p.clone());
        }
        if let Some(p) = &self.gradle_cache {
            push(p.clone());
        }
        for p in &self.java_homes {
            push(p.clone());
        }
        if let Some(ch) = &self.cargo_home {
            push(ch.join("registry/src"));
            push(ch.join("git/checkouts"));
        }
        if let Some(sys) = &self.rust_sysroot {
            push(sys.join("lib/rustlib/src/rust/library"));
        }
        if let Some(p) = &self.go_mod_cache {
            push(p.clone());
        }
        if let Some(p) = &self.go_root {
            push(p.join("src"));
        }
        for p in &self.python_roots {
            push(p.clone());
        }
        for p in &self.js_global_stores {
            push(p.clone());
        }
        for p in &self.extra_roots {
            push(p.clone());
        }
        roots
    }

    /// True when `canonical` lives inside `<repo>/**/node_modules` or `<repo>/{.venv,venv,.env}`
    /// or one of the discovered external cache/runtime roots.
    pub fn is_allowed_dir(&self, canonical: &Path) -> bool {
        if canonical.starts_with(&self.repo_root) {
            if let Ok(rel) = canonical.strip_prefix(&self.repo_root) {
                if rel.components().any(|c| {
                    matches!(
                        c,
                        Component::Normal(name)
                            if name == "node_modules"
                                || name == ".venv"
                                || name == "venv"
                                || name == ".env"
                                || name == ".yarn"
                    )
                }) {
                    return true;
                }
            }
        }
        self.allowed_external_roots()
            .iter()
            .any(|root| canonical.starts_with(root))
    }

    /// True when `canonical` is a jar/zip/jmod inside an allowed Java root or inside the repo.
    pub fn is_allowed_archive(&self, canonical: &Path, allowed_exts: &[&str]) -> bool {
        let Some(ext) = canonical.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        if !allowed_exts.iter().any(|a| a.eq_ignore_ascii_case(ext)) {
            return false;
        }
        if canonical.starts_with(&self.repo_root) {
            return true;
        }
        self.allowed_external_roots()
            .iter()
            .any(|root| canonical.starts_with(root))
    }
}

/// Validate a clean relative path with no traversal (`..`), root, or empty segments.
pub fn validate_clean_rel(rel: &str) -> AppResult<&Path> {
    let path = Path::new(rel);
    if rel.is_empty()
        || !path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(AppError::Repo(format!(
            "invalid external dependency path: {rel}"
        )));
    }
    Ok(path)
}

/// Validate a Java fully-qualified class name for `javap`.
fn fqn_from_java_rel(rel: &str) -> AppResult<String> {
    let path = validate_clean_rel(rel)?;
    let s = path
        .to_str()
        .ok_or_else(|| AppError::Repo("invalid UTF-8 path".into()))?;
    let without_ext = s
        .strip_suffix(".java")
        .or_else(|| s.strip_suffix(".class"))
        .unwrap_or(s);
    let fqn = without_ext.replace('/', ".");
    if fqn.is_empty()
        || fqn.starts_with('.')
        || fqn.ends_with('.')
        || fqn.contains("..")
        || !fqn
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | b'.'))
    {
        return Err(AppError::Repo(format!(
            "invalid Java class name for javap: {rel}"
        )));
    }
    Ok(fqn)
}

/// Read raw bytes from an external dependency source (directories and archives only).
pub fn read_external_bytes(
    repo_root: &Path,
    ext_root: &ExternalRoot,
    rel: &str,
    limit: Option<u64>,
) -> AppResult<Vec<u8>> {
    let env = DepEnv::from_process(repo_root);
    read_external_bytes_with_env(ext_root, rel, limit, &env)
}

/// Read UTF-8 text from an external dependency source (directory, zip/jar archive, or `javap -p`).
pub fn read_external_text(
    repo_root: &Path,
    ext_root: &ExternalRoot,
    rel: &str,
    limit: Option<u64>,
) -> AppResult<String> {
    let env = DepEnv::from_process(repo_root);
    read_external_text_with_env(ext_root, rel, limit, &env)
}

pub fn read_external_bytes_with_env(
    ext_root: &ExternalRoot,
    rel: &str,
    limit: Option<u64>,
    env: &DepEnv,
) -> AppResult<Vec<u8>> {
    let rel_path = validate_clean_rel(rel)?;
    let max_bytes = limit.unwrap_or(MAX_EXTERNAL_TEXT_BYTES);
    let too_big = || {
        AppError::Repo(format!(
            "{rel} is over the {} MiB limit",
            max_bytes / (1024 * 1024)
        ))
    };

    match ext_root {
        ExternalRoot::Dir { path } => {
            let root_canon = Path::new(path)
                .canonicalize()
                .map_err(|_| AppError::Repo(format!("dependency root not found: {path}")))?;
            if !env.is_allowed_dir(&root_canon) {
                return Err(AppError::Repo(
                    "dependency root is outside allowed library paths".into(),
                ));
            }
            let target = root_canon.join(rel_path);
            let target_canon = target
                .canonicalize()
                .map_err(|_| AppError::Repo(format!("dependency file not found: {rel}")))?;
            if !target_canon.starts_with(&root_canon) && !env.is_allowed_dir(&target_canon) {
                return Err(AppError::Repo(
                    "dependency path escapes its library root".into(),
                ));
            }
            if !target_canon.is_file() {
                return Err(AppError::Repo(format!(
                    "dependency path is not a regular file: {rel}"
                )));
            }
            let mut bytes = Vec::new();
            std::fs::File::open(target_canon)?
                .take(max_bytes + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > max_bytes {
                return Err(too_big());
            }
            Ok(bytes)
        }
        ExternalRoot::Archive { archive } => {
            let archive_canon = Path::new(archive)
                .canonicalize()
                .map_err(|_| AppError::Repo(format!("archive not found: {archive}")))?;
            if !env.is_allowed_archive(&archive_canon, &["jar", "zip"]) {
                return Err(AppError::Repo(
                    "archive is outside allowed library paths".into(),
                ));
            }
            let file = std::fs::File::open(&archive_canon)?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| AppError::Repo(format!("cannot open archive {archive}: {e}")))?;
            let entry = zip
                .by_name(rel)
                .map_err(|_| AppError::Repo(format!("{rel} is not in archive {archive}")))?;
            if entry.is_dir() {
                return Err(AppError::Repo(format!("{rel} is a directory in archive")));
            }
            if entry.size() > max_bytes {
                return Err(too_big());
            }
            let mut bytes = Vec::new();
            entry.take(max_bytes + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > max_bytes {
                return Err(too_big());
            }
            Ok(bytes)
        }
        ExternalRoot::Javap { .. } => Err(AppError::Repo(
            "javap signature stubs are text only".into(),
        )),
    }
}

pub fn read_external_text_with_env(
    ext_root: &ExternalRoot,
    rel: &str,
    limit: Option<u64>,
    env: &DepEnv,
) -> AppResult<String> {
    match ext_root {
        ExternalRoot::Javap { archive } => {
            let text = render_javap(archive, rel, env)?;
            if let Some(max) = limit {
                if text.len() as u64 > max {
                    return Err(AppError::Repo(format!(
                        "{rel} is over the {} MiB limit",
                        max / (1024 * 1024)
                    )));
                }
            }
            Ok(text)
        }
        _ => {
            let bytes = read_external_bytes_with_env(ext_root, rel, limit, env)?;
            if bytes.contains(&0) {
                return Err(AppError::Repo(format!(
                    "{rel} appears to be a binary file"
                )));
            }
            String::from_utf8(bytes)
                .map_err(|_| AppError::Repo(format!("{rel} is not valid UTF-8")))
        }
    }
}

fn render_javap(archive: &str, rel: &str, env: &DepEnv) -> AppResult<String> {
    let archive_canon = Path::new(archive)
        .canonicalize()
        .map_err(|_| AppError::Repo(format!("archive not found: {archive}")))?;
    if !env.is_allowed_archive(&archive_canon, &["jar", "jmod"]) {
        return Err(AppError::Repo(
            "archive is outside allowed library paths".into(),
        ));
    }
    let fqn = fqn_from_java_rel(rel)?;
    let key = (archive_canon.clone(), fqn.clone());
    if let Ok(cache) = javap_cache().lock() {
        if let Some(hit) = cache.get(&key) {
            return Ok(hit.clone());
        }
    }

    let is_jmod = archive_canon
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jmod"));
    let mut cmd = Command::new(&env.javap_bin);
    cmd.arg("-p");
    if !is_jmod {
        cmd.arg("-cp").arg(&archive_canon);
    }
    cmd.arg(&fqn);

    let out = cmd.output().map_err(|e| {
        AppError::Repo(format!(
            "failed to run javap for {fqn} (is a JDK installed?): {e}"
        ))
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(AppError::Repo(format!(
            "javap failed for {fqn}: {}",
            stderr.trim()
        )));
    }
    let body = String::from_utf8(out.stdout)
        .map_err(|_| AppError::Repo("javap output was not valid UTF-8".into()))?;
    let rendered = format!(
        "// Signatures generated via javap -p (no source jar found locally)\n{body}"
    );
    if let Ok(mut cache) = javap_cache().lock() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(key, rendered.clone());
    }
    Ok(rendered)
}

/// Consistent human-readable badge label for an external dependency buffer.
///
/// Examples:
/// - `dep: zustand@5.0.0`
/// - `dep: zustand@4.5.0 (local; commit wants 5.0.0)`
/// - `dep: zustand@4.5.0 (local)`
/// - `javap: spring-core@6.1.0 (signatures)`
pub fn format_dep_label(
    prefix: &str,
    package: &str,
    actual_version: Option<&str>,
    expected_version: Option<&str>,
    is_commit_fallback: bool,
    extra_note: Option<&str>,
) -> String {
    let base = match actual_version {
        Some(v) if !v.is_empty() => format!("{prefix}: {package}@{v}"),
        _ => format!("{prefix}: {package}"),
    };
    let mut notes = Vec::new();
    if is_commit_fallback {
        match (actual_version, expected_version) {
            (Some(actual), Some(expected)) if !versions_match(actual, expected) => {
                notes.push(format!("local; commit wants {expected}"));
            }
            (_, Some(expected)) if actual_version.is_none() => {
                notes.push(format!("local; commit wants {expected}"));
            }
            (Some(_), None) | (None, None) => {
                notes.push("local".to_string());
            }
            _ => {}
        }
    }
    if let Some(note) = extra_note {
        notes.push(note.to_string());
    }
    if notes.is_empty() {
        base
    } else {
        format!("{base} ({})", notes.join("; "))
    }
}

/// Loose equality check between an installed exact version (`"5.0.0"`) and a manifest/lockfile
/// version or simple range (`"5.0.0"`, `"^5.0.0"`, `"~5.0.0"`, `"==5.0.0"`, `"v5.0.0"`).
pub fn versions_match(actual: &str, expected: &str) -> bool {
    let a = actual.trim().trim_start_matches('v');
    let e = expected
        .trim()
        .trim_start_matches("==")
        .trim_start_matches(['^', '~', '='])
        .trim_start_matches('v');
    a == e
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn validates_and_reads_files_inside_node_modules_and_rejects_escapes() {
        let repo = tempfile::tempdir().unwrap();
        let pkg = repo.path().join("node_modules/demo");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("index.d.ts"), "export declare const x: number;\n").unwrap();

        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "nope").unwrap();

        let env = DepEnv::empty_for_test(repo.path());
        let dir_root = ExternalRoot::Dir {
            path: pkg.to_string_lossy().into_owned(),
        };
        let content = read_external_text_with_env(&dir_root, "index.d.ts", None, &env).unwrap();
        assert_eq!(content, "export declare const x: number;\n");

        // Traversal inside an allowed root is rejected.
        assert!(read_external_text_with_env(&dir_root, "../secret.txt", None, &env).is_err());
        assert!(read_external_text_with_env(&dir_root, "/etc/passwd", None, &env).is_err());

        // An unapproved directory root is rejected.
        let bad_root = ExternalRoot::Dir {
            path: outside.path().to_string_lossy().into_owned(),
        };
        assert!(read_external_text_with_env(&bad_root, "secret.txt", None, &env)
            .unwrap_err()
            .to_string()
            .contains("outside allowed"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_dependency_root() {
        use std::os::unix::fs::symlink;
        let repo = tempfile::tempdir().unwrap();
        let pkg = repo.path().join("node_modules/demo");
        std::fs::create_dir_all(&pkg).unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(outside.path(), "secret").unwrap();
        symlink(outside.path(), pkg.join("escape.ts")).unwrap();

        let env = DepEnv::empty_for_test(repo.path());
        let dir_root = ExternalRoot::Dir {
            path: pkg.to_string_lossy().into_owned(),
        };
        assert!(read_external_text_with_env(&dir_root, "escape.ts", None, &env)
            .unwrap_err()
            .to_string()
            .contains("escapes"));
    }

    #[test]
    fn reads_entries_from_source_jar_and_enforces_limits() {
        let repo = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let jar_path = cache.path().join("demo-1.0-sources.jar");
        {
            let f = std::fs::File::create(&jar_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("com/example/Demo.java", opts).unwrap();
            zip.write_all(b"package com.example;\npublic class Demo {}\n")
                .unwrap();
            zip.finish().unwrap();
        }

        let mut env = DepEnv::empty_for_test(repo.path());
        // Denied before cache is registered as an allowed root.
        let root = ExternalRoot::Archive {
            archive: jar_path.to_string_lossy().into_owned(),
        };
        assert!(read_external_text_with_env(&root, "com/example/Demo.java", None, &env).is_err());

        // Allowed once cache is registered (e.g. Maven repo).
        env.maven_repo = Some(cache.path().to_path_buf());
        let text = read_external_text_with_env(&root, "com/example/Demo.java", None, &env).unwrap();
        assert!(text.contains("public class Demo {}"));

        // Enforces byte limit and rejects traversal.
        assert!(read_external_text_with_env(&root, "com/example/Demo.java", Some(10), &env).is_err());
        assert!(read_external_text_with_env(&root, "../Demo.java", None, &env).is_err());
    }

    #[test]
    fn validates_javap_fqn_and_blocks_shell_injection_characters() {
        assert_eq!(
            fqn_from_java_rel("org/junit/Assert.java").unwrap(),
            "org.junit.Assert"
        );
        assert_eq!(
            fqn_from_java_rel("com/example/Outer$Inner.java").unwrap(),
            "com.example.Outer$Inner"
        );
        for bad in [
            "",
            "../Evil.java",
            "org/foo;rm -rf.java",
            "org/foo bar.java",
            "-help.java",
        ] {
            assert!(fqn_from_java_rel(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn formats_dependency_labels_for_exact_and_fallback_versions() {
        assert_eq!(
            format_dep_label("dep", "serde", Some("1.0.210"), Some("1.0.210"), false, None),
            "dep: serde@1.0.210"
        );
        assert_eq!(
            format_dep_label("dep", "serde", Some("1.0.204"), Some("1.0.210"), true, None),
            "dep: serde@1.0.204 (local; commit wants 1.0.210)"
        );
        assert_eq!(
            format_dep_label("dep", "zustand", Some("5.0.0"), Some("^5.0.0"), true, None),
            "dep: zustand@5.0.0"
        );
        assert_eq!(
            format_dep_label("dep", "zustand", Some("4.5.0"), None, true, None),
            "dep: zustand@4.5.0 (local)"
        );
        assert_eq!(
            format_dep_label(
                "javap",
                "spring-core",
                Some("6.1.0"),
                Some("6.1.0"),
                false,
                Some("signatures")
            ),
            "javap: spring-core@6.1.0 (signatures)"
        );
    }
}
