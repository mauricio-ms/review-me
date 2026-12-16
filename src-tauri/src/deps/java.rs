//! Java external dependency go-to-definition (`*-sources.jar`, JDK `src.zip`,
//! Maven `~/.m2`, Gradle caches, and `javap -p` bytecode signature fallback).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use git2::Repository;
use regex::Regex;
use tree_sitter::{Node, Parser};

use crate::deps::{self, DepEnv};
use crate::error::AppResult;
use crate::revision::{self, ExternalRoot, ProjectSource, RepoRevision};
use crate::xref::{line_text, row_start, utf16_to_byte, SymbolKind, SymbolRef, XrefKind, XrefResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaDep {
    pub group: String,
    pub artifact: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExternalJavaQuery {
    /// Candidate fully-qualified class names (`org.junit.Assert`, `java.util.List`).
    pub fqn_candidates: Vec<String>,
    /// Optional member (method, field, or nested type) inside the resolved class.
    pub member: Option<String>,
}

#[derive(Debug, Clone)]
struct JavaHit {
    root: ExternalRoot,
    rel: String,
    label: String,
    is_javap: bool,
}

fn is_jdk_fqn(fqn: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "java.",
        "javax.",
        "jdk.",
        "sun.",
        "com.sun.",
        "org.w3c.",
        "org.xml.",
        "org.ietf.",
    ];
    PREFIXES.iter().any(|p| fqn.starts_with(p))
}

/// Outer class FQN (`com.example.Outer$Inner` -> `com.example.Outer`) for `.java` lookup.
fn outer_fqn(fqn: &str) -> &str {
    fqn.split('$').next().unwrap_or(fqn)
}

fn fqn_to_java_rel(fqn: &str) -> String {
    format!("{}.java", outer_fqn(fqn).replace('.', "/"))
}

fn fqn_to_class_rel(fqn: &str) -> String {
    format!("{}.class", fqn.replace('.', "/"))
}

/// Extract declared Maven / Gradle dependencies from `origin`.
pub fn declared_java_deps(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
) -> Vec<JavaDep> {
    let src = origin.clone().into_project_source();
    let mut deps = Vec::new();
    if let Ok(pom) = revision::read_file(repo, &src, repo_root, "pom.xml") {
        parse_pom_xml(&pom, &mut deps);
    }
    for name in ["build.gradle", "build.gradle.kts", "gradle.lockfile"] {
        if let Ok(text) = revision::read_file(repo, &src, repo_root, name) {
            parse_gradle(&text, &mut deps);
        }
    }
    deps
}

fn parse_pom_xml(pom: &str, out: &mut Vec<JavaDep>) {
    let mut props: HashMap<String, String> = HashMap::new();
    if let Some(start) = pom.find("<properties>") {
        if let Some(end) = pom[start..].find("</properties>") {
            let block = &pom[start + "<properties>".len()..start + end];
            if let Ok(re) = Regex::new(r"<([A-Za-z0-9_.-]+)>([^<]+)</[A-Za-z0-9_.-]+>") {
                for cap in re.captures_iter(block) {
                    props.insert(cap[1].trim().to_string(), cap[2].trim().to_string());
                }
            }
        }
    }
    let dep_re = Regex::new(r"(?s)<dependency>(.*?)</dependency>").unwrap();
    let tag_val = |block: &str, tag: &str| -> Option<String> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let s = block.find(&open)? + open.len();
        let e = block[s..].find(&close)?;
        let raw = block[s..s + e].trim();
        if let Some(prop) = raw.strip_prefix("${").and_then(|r| r.strip_suffix('}')) {
            props.get(prop).cloned().or_else(|| Some(raw.to_string()))
        } else {
            Some(raw.to_string())
        }
    };
    for cap in dep_re.captures_iter(pom) {
        let block = &cap[1];
        let Some(group) = tag_val(block, "groupId") else {
            continue;
        };
        let Some(artifact) = tag_val(block, "artifactId") else {
            continue;
        };
        let version = tag_val(block, "version").filter(|v| !v.starts_with("${"));
        out.push(JavaDep {
            group,
            artifact,
            version,
        });
    }
}

fn parse_gradle(text: &str, out: &mut Vec<JavaDep>) {
    // Matches `"group:artifact:version"`, `'group:artifact:version'`, or lockfile `group:artifact:version=configs`
    let re = Regex::new(
        r#"['"]([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+)['"]|^([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+):([A-Za-z0-9_.-]+)="#,
    )
    .unwrap();
    for line in text.lines() {
        for cap in re.captures_iter(line.trim()) {
            let (g, a, v) = if cap.get(1).is_some() {
                (&cap[1], &cap[2], &cap[3])
            } else {
                (&cap[4], &cap[5], &cap[6])
            };
            if !v.contains('$') {
                out.push(JavaDep {
                    group: g.to_string(),
                    artifact: a.to_string(),
                    version: Some(v.to_string()),
                });
            }
        }
    }
}

fn zip_contains(archive: &Path, entry: &str) -> bool {
    let Ok(f) = std::fs::File::open(archive) else {
        return false;
    };
    let Ok(mut z) = zip::ZipArchive::new(f) else {
        return false;
    };
    let found = z.by_name(entry).is_ok();
    found
}

/// Common JDK modules checked via O(1) zip lookup before falling back to a full scan.
const COMMON_JDK_MODULES: &[&str] = &[
    "java.base",
    "java.sql",
    "java.logging",
    "java.xml",
    "java.net.http",
    "java.desktop",
    "java.management",
    "java.naming",
    "java.compiler",
    "java.instrument",
    "java.scripting",
];

/// Find `<entry_java>` or `<module>/<entry_java>` inside a JDK `src.zip`.
fn find_in_jdk_src_zip(zip_path: &Path, entry_java: &str) -> Option<(String, Option<String>)> {
    let f = std::fs::File::open(zip_path).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    if z.by_name(entry_java).is_ok() {
        return Some((entry_java.to_string(), None));
    }
    for module in COMMON_JDK_MODULES {
        let candidate = format!("{module}/{entry_java}");
        if z.by_name(&candidate).is_ok() {
            return Some((candidate, Some((*module).to_string())));
        }
    }
    let suffix = format!("/{entry_java}");
    for i in 0..z.len() {
        if let Ok(entry) = z.by_index(i) {
            let name = entry.name();
            if let Some(module) = name.strip_suffix(&suffix) {
                if !module.contains('/') {
                    return Some((name.to_string(), Some(module.to_string())));
                }
            }
        }
    }
    None
}

/// Parse the JDK's major version from `<java_home>/release` (`JAVA_VERSION="21.0.11"`)
/// or from its directory name (`temurin-21.0.11`, `openjdk-25.0.2`, `java-17-openjdk`).
fn jdk_major_version(jh: &Path) -> Option<u32> {
    if let Ok(release) = std::fs::read_to_string(jh.join("release")) {
        for line in release.lines() {
            if let Some(rest) = line.strip_prefix("JAVA_VERSION=") {
                let raw = rest.trim().trim_matches('"');
                if let Some(v) = parse_java_major(raw) {
                    return Some(v);
                }
            }
        }
    }
    let name = jh.file_name()?.to_str()?;
    // Split only on real version delimiters (not letters), so random temp names like `.tmpa8xK`
    // are never misread as Java 8.
    for token in name.split(['-', '_', '+', ' ']) {
        if let Some(v) = parse_java_major(token) {
            return Some(v);
        }
    }
    None
}

fn parse_java_major(raw: &str) -> Option<u32> {
    let clean = raw.trim().trim_matches('"').trim_matches('\'');
    let first = clean.split('.').next()?;
    let n: u32 = first.parse().ok()?;
    if n == 1 {
        // Java 1.8 -> 8
        clean.split('.').nth(1)?.parse().ok()
    } else if (8..=99).contains(&n) {
        Some(n)
    } else {
        None
    }
}

/// Detect the project's target Java major version from `origin`'s version/build files.
fn project_java_major(
    repo: &Repository,
    origin: &RepoRevision,
    repo_root: &Path,
) -> Option<u32> {
    let src = origin.clone().into_project_source();
    if let Ok(text) = revision::read_file(repo, &src, repo_root, ".java-version") {
        if let Some(v) = text.lines().next().and_then(parse_java_major) {
            return Some(v);
        }
    }
    if let Ok(text) = revision::read_file(repo, &src, repo_root, ".tool-versions") {
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("java ") {
                for tok in rest.split(|c: char| !c.is_ascii_digit() && c != '.') {
                    if let Some(v) = parse_java_major(tok) {
                        return Some(v);
                    }
                }
            }
        }
    }
    if let Ok(text) = revision::read_file(repo, &src, repo_root, "mise.toml") {
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("java") {
                if let Some((_, val)) = rest.split_once('=') {
                    for tok in val.split(|c: char| !c.is_ascii_digit() && c != '.') {
                        if let Some(v) = parse_java_major(tok) {
                            return Some(v);
                        }
                    }
                }
            }
        }
    }
    if let Ok(pom) = revision::read_file(repo, &src, repo_root, "pom.xml") {
        let re = Regex::new(r"<(?:java\.version|maven\.compiler\.release|maven\.compiler\.source)>([^<]+)<").ok()?;
        if let Some(cap) = re.captures(&pom) {
            if let Some(v) = parse_java_major(&cap[1]) {
                return Some(v);
            }
        }
    }
    for name in ["build.gradle", "build.gradle.kts"] {
        if let Ok(text) = revision::read_file(repo, &src, repo_root, name) {
            let re = Regex::new(
                r"(?:JavaLanguageVersion\.of\(\s*(\d+)\s*\)|sourceCompatibility\s*=\s*['\x22]?(?:JavaVersion\.VERSION_)?([0-9_.]+))",
            )
            .ok()?;
            if let Some(cap) = re.captures(&text) {
                let raw = cap.get(1).or_else(|| cap.get(2))?.as_str().replace('_', ".");
                if let Some(v) = parse_java_major(&raw) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn find_jdk_hit(fqn: &str, target_major: Option<u32>, env: &DepEnv) -> Option<JavaHit> {
    let entry_java = fqn_to_java_rel(fqn);
    // Prefer a JDK whose major version matches the project's declared Java version,
    // while still checking every discovered JDK for `src.zip` before falling back to `javap`.
    let mut ordered: Vec<&PathBuf> = env.java_homes.iter().collect();
    if let Some(want) = target_major {
        ordered.sort_by_key(|jh| if jdk_major_version(jh) == Some(want) { 0 } else { 1 });
    }

    for jh in &ordered {
        for rel_zip in ["lib/src.zip", "src.zip"] {
            let zp = jh.join(rel_zip);
            if zp.is_file() {
                if let Some((entry, module)) = find_in_jdk_src_zip(&zp, &entry_java) {
                    let prefix = match jdk_major_version(jh) {
                        Some(v) => format!("jdk {v}"),
                        None => "jdk".to_string(),
                    };
                    let label = match module {
                        Some(m) => format!("{prefix}: {m}"),
                        None => format!("{prefix}: standard"),
                    };
                    return Some(JavaHit {
                        root: ExternalRoot::Archive {
                            archive: zp.canonicalize().unwrap_or(zp).to_string_lossy().into_owned(),
                        },
                        rel: entry,
                        label,
                        is_javap: false,
                    });
                }
            }
        }
    }
    // Fallback to `javap -p` via `$JAVA_HOME/jmods/java.base.jmod` if no JDK has `src.zip`.
    for jh in &ordered {
        let jmod = jh.join("jmods/java.base.jmod");
        if jmod.is_file() {
            let root = ExternalRoot::Javap {
                archive: jmod.canonicalize().unwrap_or(jmod).to_string_lossy().into_owned(),
            };
            if deps::read_external_text_with_env(&root, &entry_java, None, env).is_ok() {
                return Some(JavaHit {
                    root,
                    rel: entry_java,
                    label: "javap: jdk (signatures)".to_string(),
                    is_javap: true,
                });
            }
        }
    }
    None
}

fn maven_version_jars(m2: &Path, group: &str, artifact: &str, version: &str) -> (PathBuf, PathBuf) {
    let dir = m2.join(group.replace('.', "/")).join(artifact).join(version);
    (
        dir.join(format!("{artifact}-{version}-sources.jar")),
        dir.join(format!("{artifact}-{version}.jar")),
    )
}

fn gradle_version_jars(gradle: &Path, group: &str, artifact: &str, version: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let dir = gradle.join(group).join(artifact).join(version);
    let mut sources = None;
    let mut classes = None;
    let src_name = format!("{artifact}-{version}-sources.jar");
    let cls_name = format!("{artifact}-{version}.jar");
    if let Ok(hashes) = std::fs::read_dir(&dir) {
        for h in hashes.flatten() {
            let p = h.path();
            if p.join(&src_name).is_file() {
                sources = Some(p.join(&src_name));
            }
            if p.join(&cls_name).is_file() {
                classes = Some(p.join(&cls_name));
            }
        }
    }
    (sources, classes)
}

fn check_artifact_version(
    dep: &JavaDep,
    version: &str,
    entry_java: &str,
    entry_class: &str,
    is_commit_fallback: bool,
    env: &DepEnv,
) -> Option<JavaHit> {
    let mut src_candidates = Vec::new();
    let mut cls_candidates = Vec::new();
    if let Some(m2) = &env.maven_repo {
        let (s, c) = maven_version_jars(m2, &dep.group, &dep.artifact, version);
        if s.is_file() {
            src_candidates.push(s);
        }
        if c.is_file() {
            cls_candidates.push(c);
        }
    }
    if let Some(gr) = &env.gradle_cache {
        let (s, c) = gradle_version_jars(gr, &dep.group, &dep.artifact, version);
        if let Some(s) = s {
            src_candidates.push(s);
        }
        if let Some(c) = c {
            cls_candidates.push(c);
        }
    }
    for jar in src_candidates {
        if zip_contains(&jar, entry_java) {
            let label = deps::format_dep_label(
                "dep",
                &dep.artifact,
                Some(version),
                dep.version.as_deref(),
                is_commit_fallback,
                None,
            );
            return Some(JavaHit {
                root: ExternalRoot::Archive {
                    archive: jar.canonicalize().unwrap_or(jar).to_string_lossy().into_owned(),
                },
                rel: entry_java.to_string(),
                label,
                is_javap: false,
            });
        }
    }
    for jar in cls_candidates {
        if zip_contains(&jar, entry_class) {
            let label = deps::format_dep_label(
                "javap",
                &dep.artifact,
                Some(version),
                dep.version.as_deref(),
                is_commit_fallback,
                Some("signatures"),
            );
            return Some(JavaHit {
                root: ExternalRoot::Javap {
                    archive: jar.canonicalize().unwrap_or(jar).to_string_lossy().into_owned(),
                },
                rel: entry_java.to_string(),
                label,
                is_javap: true,
            });
        }
    }
    None
}

fn list_cached_versions(dep: &JavaDep, env: &DepEnv) -> Vec<String> {
    let mut versions = Vec::new();
    if let Some(m2) = &env.maven_repo {
        let dir = m2.join(dep.group.replace('.', "/")).join(&dep.artifact);
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if e.path().is_dir() {
                    let v = e.file_name().to_string_lossy().into_owned();
                    if !versions.contains(&v) {
                        versions.push(v);
                    }
                }
            }
        }
    }
    if let Some(gr) = &env.gradle_cache {
        let dir = gr.join(&dep.group).join(&dep.artifact);
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if e.path().is_dir() {
                    let v = e.file_name().to_string_lossy().into_owned();
                    if !versions.contains(&v) {
                        versions.push(v);
                    }
                }
            }
        }
    }
    // Reverse lexical order puts newer versions first as a reasonable fallback heuristic.
    versions.sort();
    versions.reverse();
    versions
}

fn find_in_repo_libs(fqn: &str, env: &DepEnv) -> Option<JavaHit> {
    let entry_java = fqn_to_java_rel(fqn);
    let entry_class = fqn_to_class_rel(fqn);
    let libs = env.repo_root.join("libs");
    let entries = std::fs::read_dir(libs).ok()?;
    let mut jars: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jar"))
        .collect();
    // Prefer `-sources.jar` first.
    jars.sort_by_key(|p| !p.to_string_lossy().ends_with("-sources.jar"));
    for jar in jars {
        let name = jar.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if zip_contains(&jar, &entry_java) {
            return Some(JavaHit {
                root: ExternalRoot::Archive {
                    archive: jar.canonicalize().unwrap_or(jar).to_string_lossy().into_owned(),
                },
                rel: entry_java,
                label: format!("dep: {name}"),
                is_javap: false,
            });
        }
        if zip_contains(&jar, &entry_class) {
            return Some(JavaHit {
                root: ExternalRoot::Javap {
                    archive: jar.canonicalize().unwrap_or(jar).to_string_lossy().into_owned(),
                },
                rel: entry_java,
                label: format!("javap: {name} (signatures)"),
                is_javap: true,
            });
        }
    }
    None
}

/// Resolve an external Java class FQN against JDK `src.zip`, declared Maven/Gradle
/// artifacts (exact version first, then clearly labeled local fallback), and repo `libs/`.
fn locate_java_artifact(
    fqn: &str,
    declared: &[JavaDep],
    target_major: Option<u32>,
    is_commit: bool,
    env: &DepEnv,
) -> Option<JavaHit> {
    if is_jdk_fqn(fqn) {
        if let Some(hit) = find_jdk_hit(fqn, target_major, env) {
            return Some(hit);
        }
    }

    let entry_java = fqn_to_java_rel(fqn);
    let entry_class = fqn_to_class_rel(fqn);

    // 1. Exact version matches from declared dependencies.
    for dep in declared {
        if let Some(ver) = &dep.version {
            if let Some(hit) =
                check_artifact_version(dep, ver, &entry_java, &entry_class, false, env)
            {
                return Some(hit);
            }
        }
    }

    // 2. Fallback to another locally cached version of a declared dependency.
    for dep in declared {
        for ver in list_cached_versions(dep, env) {
            if dep.version.as_deref() == Some(ver.as_str()) {
                continue;
            }
            if let Some(hit) = check_artifact_version(
                dep,
                &ver,
                &entry_java,
                &entry_class,
                is_commit || dep.version.is_some(),
                env,
            ) {
                return Some(hit);
            }
        }
    }

    // 3. Repo-local `libs/*.jar`.
    if let Some(hit) = find_in_repo_libs(fqn, env) {
        return Some(hit);
    }

    // 4. Last chance: JDK lookup even for non-standard prefixes (e.g. `org.ietf.*`).
    if !is_jdk_fqn(fqn) {
        if let Some(hit) = find_jdk_hit(fqn, target_major, env) {
            return Some(hit);
        }
    }

    None
}

/// Find the 1-based line, 0-based col, and `SymbolKind` of `simple_class` or `member`
/// inside Java source code using tree-sitter.
fn find_position_in_java_source(
    src: &str,
    simple_class: &str,
    member: Option<&str>,
) -> (u32, u32, SymbolKind) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .is_err()
    {
        return (1, 0, SymbolKind::Class);
    }
    let Some(tree) = parser.parse(src, None) else {
        return (1, 0, SymbolKind::Class);
    };

    let want = member.unwrap_or(simple_class);
    let mut best_class: Option<(u32, u32, SymbolKind)> = None;
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let kind = match n.kind() {
            "class_declaration" | "record_declaration" => Some(SymbolKind::Class),
            "interface_declaration" | "annotation_type_declaration" => Some(SymbolKind::Interface),
            "enum_declaration" => Some(SymbolKind::Enum),
            "method_declaration" | "constructor_declaration" => Some(SymbolKind::Method),
            "field_declaration" | "constant_declaration" | "enum_constant" => Some(SymbolKind::Field),
            _ => None,
        };
        if let Some(sk) = kind {
            let name_node = match n.kind() {
                "field_declaration" | "constant_declaration" => {
                    let mut c = n.walk();
                    let found = n
                        .children(&mut c)
                        .find(|ch| ch.kind() == "variable_declarator")
                        .and_then(|v| v.child_by_field_name("name"));
                    found
                }
                _ => n.child_by_field_name("name"),
            };
            if let Some(id) = name_node {
                let text = &src[id.byte_range()];
                let pos = id.start_position();
                let line = pos.row as u32 + 1;
                let col = src[row_start(src, pos.row).unwrap_or(0)..id.start_byte()]
                    .encode_utf16()
                    .count() as u32;
                if text == want {
                    if member.is_some()
                        || matches!(sk, SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum)
                    {
                        return (line, col, sk);
                    }
                }
                if text == simple_class
                    && matches!(sk, SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum)
                {
                    best_class = Some((line, col, sk));
                }
            }
        }
        let mut cursor = n.walk();
        let children: Vec<_> = n.children(&mut cursor).collect();
        for ch in children.into_iter().rev() {
            stack.push(ch);
        }
    }

    best_class.unwrap_or((1, 0, SymbolKind::Class))
}

/// Find the 1-based line and 0-based col of a class or member inside `javap -p` output.
pub(crate) fn find_position_in_javap(
    src: &str,
    simple_class: &str,
    member: Option<&str>,
) -> (u32, u32, SymbolKind) {
    if let Some(m) = member {
        let call_needle = format!(" {m}(");
        let field_needle = format!(" {m};");
        for (idx, line) in src.lines().enumerate() {
            if let Some(pos) = line.find(&call_needle) {
                return (idx as u32 + 1, (pos + 1) as u32, SymbolKind::Method);
            }
            if let Some(pos) = line.find(&field_needle) {
                return (idx as u32 + 1, (pos + 1) as u32, SymbolKind::Field);
            }
        }
    }
    for (idx, line) in src.lines().enumerate() {
        if (line.contains("class ") || line.contains("interface ") || line.contains("enum "))
            && line.contains(simple_class)
        {
            let col = line.find(simple_class).unwrap_or(0) as u32;
            let sk = if line.contains("interface ") {
                SymbolKind::Interface
            } else if line.contains("enum ") {
                SymbolKind::Enum
            } else {
                SymbolKind::Class
            };
            return (idx as u32 + 1, col, sk);
        }
    }
    (1, 0, SymbolKind::Class)
}

/// Resolve an external Java query using `DepEnv::from_process`.
pub fn resolve_project_external(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    query: &ExternalJavaQuery,
) -> Option<XrefResult> {
    let env = DepEnv::from_process(repo_root);
    resolve_project_external_with_env(repo, repo_root, origin, query, &env)
}

pub fn resolve_project_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    origin: &RepoRevision,
    query: &ExternalJavaQuery,
    env: &DepEnv,
) -> Option<XrefResult> {
    let declared = declared_java_deps(repo, origin, repo_root);
    let target_major = project_java_major(repo, origin, repo_root);
    let is_commit = matches!(origin, RepoRevision::Commit { .. });

    for fqn in &query.fqn_candidates {
        let Some(hit) = locate_java_artifact(fqn, &declared, target_major, is_commit, env) else {
            continue;
        };
        let Ok(content) = deps::read_external_text_with_env(&hit.root, &hit.rel, None, env) else {
            continue;
        };
        let simple = outer_fqn(fqn).rsplit('.').next().unwrap_or(fqn);
        let (line, col, symbol_kind) = if hit.is_javap {
            find_position_in_javap(&content, simple, query.member.as_deref())
        } else {
            find_position_in_java_source(&content, simple, query.member.as_deref())
        };
        let snippet = line_text(&content, line.saturating_sub(1) as usize);
        return Some(XrefResult {
            file: hit.rel,
            line,
            col,
            snippet,
            kind: XrefKind::Definition,
            symbol_kind,
            confirmed: true,
            source: Some(ProjectSource::External {
                root: hit.root,
                origin: origin.clone(),
            }),
            source_label: Some(hit.label),
        });
    }
    None
}

/// Resolve `M-.` when already viewing an external Java source jar or `javap` buffer.
pub fn find_definition_in_external(
    repo: &Repository,
    repo_root: &Path,
    ext_root: &ExternalRoot,
    origin: &RepoRevision,
    symbol: &SymbolRef,
) -> AppResult<Vec<XrefResult>> {
    let env = DepEnv::from_process(repo_root);
    find_definition_in_external_with_env(repo, repo_root, ext_root, origin, symbol, &env)
}

pub fn find_definition_in_external_with_env(
    repo: &Repository,
    repo_root: &Path,
    ext_root: &ExternalRoot,
    origin: &RepoRevision,
    symbol: &SymbolRef,
    env: &DepEnv,
) -> AppResult<Vec<XrefResult>> {
    let src = deps::read_external_text_with_env(ext_root, &symbol.file, None, env)?;
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .is_err()
    {
        return Ok(Vec::new());
    }
    let Some(tree) = parser.parse(&src, None) else {
        return Ok(Vec::new());
    };
    let Some(start) = row_start(&src, symbol.line.saturating_sub(1) as usize) else {
        return Ok(Vec::new());
    };
    let byte = start + utf16_to_byte(&src[start..], symbol.col);
    let Some(node) = tree.root_node().descendant_for_byte_range(byte, byte) else {
        return Ok(Vec::new());
    };
    let name = &src[node.byte_range()];

    // Collect package & imports from this external Java file.
    let (pkg, imports) = parse_java_header(&src, tree.root_node());
    let mut candidates = Vec::new();
    for (imp_path, wildcard, is_static) in &imports {
        if *is_static {
            if !*wildcard && imp_path.ends_with(&format!(".{name}")) {
                if let Some((owner, _)) = imp_path.rsplit_once('.') {
                    candidates.push(owner.to_string());
                }
            }
        } else if *wildcard {
            candidates.push(format!("{imp_path}.{name}"));
        } else if imp_path.ends_with(&format!(".{name}")) {
            candidates.push(imp_path.clone());
        }
    }
    if let Some(p) = &pkg {
        candidates.push(format!("{p}.{name}"));
    }
    candidates.push(format!("java.lang.{name}"));

    // 1. Check same archive for a same-package or imported class first (fast!).
    if let ExternalRoot::Archive { archive } = ext_root {
        let archive_path = Path::new(archive);
        for fqn in &candidates {
            let entry_java = fqn_to_java_rel(fqn);
            let entry_to_open = if zip_contains(archive_path, &entry_java) {
                Some(entry_java)
            } else {
                find_in_jdk_src_zip(archive_path, &entry_java).map(|(e, _)| e)
            };
            if let Some(rel) = entry_to_open {
                if let Ok(target_src) =
                    deps::read_external_text_with_env(ext_root, &rel, None, env)
                {
                    let simple = outer_fqn(fqn).rsplit('.').next().unwrap_or(fqn);
                    let (line, col, symbol_kind) =
                        find_position_in_java_source(&target_src, simple, None);
                    return Ok(vec![XrefResult {
                        file: rel,
                        line,
                        col,
                        snippet: line_text(&target_src, line.saturating_sub(1) as usize),
                        kind: XrefKind::Definition,
                        symbol_kind,
                        confirmed: true,
                        source: Some(ProjectSource::External {
                            root: ext_root.clone(),
                            origin: origin.clone(),
                        }),
                        source_label: None,
                    }]);
                }
            }
        }
    }

    // 2. Otherwise search JDK & declared Maven/Gradle artifacts.
    let q = ExternalJavaQuery {
        fqn_candidates: candidates,
        member: None,
    };
    if let Some(hit) = resolve_project_external_with_env(repo, repo_root, origin, &q, env) {
        return Ok(vec![hit]);
    }

    Ok(Vec::new())
}

fn parse_java_header(src: &str, root: Node) -> (Option<String>, Vec<(String, bool, bool)>) {
    let mut pkg = None;
    let mut imports = Vec::new();
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        match child.kind() {
            "package_declaration" => {
                let text = src[child.byte_range()]
                    .trim()
                    .trim_start_matches("package")
                    .trim_end_matches(';')
                    .trim();
                if !text.is_empty() {
                    pkg = Some(text.to_string());
                }
            }
            "import_declaration" => {
                let raw = src[child.byte_range()]
                    .trim()
                    .trim_start_matches("import")
                    .trim_end_matches(';')
                    .trim();
                let (is_static, rest) = match raw.strip_prefix("static") {
                    Some(r) => (true, r.trim()),
                    None => (false, raw),
                };
                let (wildcard, path) = match rest.strip_suffix(".*") {
                    Some(p) => (true, p.trim()),
                    None => (false, rest),
                };
                if !path.is_empty() {
                    imports.push((path.to_string(), wildcard, is_static));
                }
            }
            _ => {}
        }
    }
    (pkg, imports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestRepo;
    use std::io::Write;

    fn make_jar(path: &Path, entries: &[(&str, &[u8])]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, bytes) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn resolves_exact_and_fallback_maven_sources_and_jdk_src_zip() {
        let f = TestRepo::new();
        f.write(
            "pom.xml",
            r#"<project>
              <properties><acme.ver>2.0.0</acme.ver></properties>
              <dependencies>
                <dependency>
                  <groupId>com.acme</groupId>
                  <artifactId>acme-core</artifactId>
                  <version>${acme.ver}</version>
                </dependency>
              </dependencies>
            </project>"#,
        );
        let oid = f.commit("pom 2.0.0");

        let m2 = tempfile::tempdir().unwrap();
        let jdk = tempfile::tempdir().unwrap();

        // Exact version 2.0.0 sources jar
        make_jar(
            &m2.path().join("com/acme/acme-core/2.0.0/acme-core-2.0.0-sources.jar"),
            &[(
                "com/acme/Greeter.java",
                b"package com.acme;\npublic class Greeter {\n  public String greet() { return \"hi\"; }\n}\n",
            )],
        );
        // Mock JDK src.zip (Java 9+ modular layout)
        make_jar(
            &jdk.path().join("lib/src.zip"),
            &[(
                "java.base/java/util/List.java",
                b"package java.util;\npublic interface List<E> {\n  boolean add(E e);\n}\n",
            )],
        );

        let mut env = DepEnv::empty_for_test(f.path());
        env.maven_repo = Some(m2.path().to_path_buf());
        env.java_homes = vec![jdk.path().to_path_buf()];

        // 1. Exact version match for `com.acme.Greeter#greet`
        let hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid: oid.clone() },
            &ExternalJavaQuery {
                fqn_candidates: vec!["com.acme.Greeter".into()],
                member: Some("greet".into()),
            },
            &env,
        )
        .unwrap();
        assert_eq!(hit.file, "com/acme/Greeter.java");
        assert_eq!(hit.line, 3);
        assert_eq!(hit.source_label.as_deref(), Some("dep: acme-core@2.0.0"));

        // 2. JDK `java.util.List#add` from modular `src.zip`
        let jdk_hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            &ExternalJavaQuery {
                fqn_candidates: vec!["java.util.List".into()],
                member: Some("add".into()),
            },
            &env,
        )
        .unwrap();
        assert_eq!(jdk_hit.file, "java.base/java/util/List.java");
        assert_eq!(jdk_hit.line, 3);
        assert_eq!(jdk_hit.source_label.as_deref(), Some("jdk: java.base"));

        // 3. Fallback when commit wants 3.0.0 but only 2.0.0 is in ~/.m2
        f.write(
            "pom.xml",
            r#"<project><dependencies><dependency>
              <groupId>com.acme</groupId><artifactId>acme-core</artifactId><version>3.0.0</version>
            </dependency></dependencies></project>"#,
        );
        let oid3 = f.commit("bump to 3.0.0");
        let fb = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Commit { oid: oid3 },
            &ExternalJavaQuery {
                fqn_candidates: vec!["com.acme.Greeter".into()],
                member: None,
            },
            &env,
        )
        .unwrap();
        assert_eq!(
            fb.source_label.as_deref(),
            Some("dep: acme-core@2.0.0 (local; commit wants 3.0.0)")
        );
    }

    #[test]
    fn finds_member_and_class_positions_in_javap_signature_output() {
        let stub = "// Signatures generated via javap -p\nCompiled from \"List.java\"\npublic interface java.util.List<E> extends java.util.Collection<E> {\n  public abstract int size();\n  public abstract boolean add(E);\n}\n";
        let (line, _, kind) = find_position_in_javap(stub, "List", Some("add"));
        assert_eq!(line, 5);
        assert_eq!(kind, SymbolKind::Method);

        let (cline, _, ckind) = find_position_in_javap(stub, "List", None);
        assert_eq!(cline, 3);
        assert_eq!(ckind, SymbolKind::Interface);
    }

    #[test]
    fn end_to_end_java_xref_jumps_into_jar_member_and_across_jar_classes() {
        let _lock = crate::xref::TEST_LOCK.lock().unwrap();
        let f = TestRepo::new();
        make_jar(
            &f.path().join("libs/acme-sources.jar"),
            &[
                (
                    "com/acme/Helper.java",
                    b"package com.acme;\npublic class Helper {}\n",
                ),
                (
                    "com/acme/Greeter.java",
                    b"package com.acme;\npublic class Greeter {\n  private Helper helper;\n  public String greet() { return \"hi\"; }\n}\n",
                ),
            ],
        );
        f.write(
            "src/App.java",
            "import com.acme.Greeter;\nclass App {\n  void run(Greeter g) {\n    g.greet();\n  }\n}\n",
        );

        let files = crate::fuzzy::repo_files(&f.repo, &ProjectSource::Worktree).unwrap();
        crate::xref::build_index(&f.repo, f.path(), &ProjectSource::Worktree, &files).unwrap();

        // Jump on `g.greet()` -> `com/acme/Greeter.java:4`
        let sym = crate::xref::symbol_at(&f.repo, f.path(), &ProjectSource::Worktree, "src/App.java", 4, 6)
            .unwrap()
            .unwrap();
        assert_eq!(sym.name, "greet");
        let defs = crate::xref::find_definition(&f.repo, f.path(), &ProjectSource::Worktree, &files, &sym).unwrap();
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].file, "com/acme/Greeter.java");
        assert_eq!(defs[0].line, 4);
        assert!(matches!(defs[0].source, Some(ProjectSource::External { .. })));

        // Intra-jar jump from `Helper` inside `Greeter.java` -> `com/acme/Helper.java:2`
        let jar_src = defs[0].source.clone().unwrap();
        let h_sym = crate::xref::symbol_at(&f.repo, f.path(), &jar_src, "com/acme/Greeter.java", 3, 10)
            .unwrap()
            .unwrap();
        assert_eq!(h_sym.name, "Helper");
        let h_defs = crate::xref::find_definition(&f.repo, f.path(), &jar_src, &files, &h_sym).unwrap();
        assert_eq!(h_defs.len(), 1);
        assert_eq!(h_defs[0].file, "com/acme/Helper.java");
        assert_eq!(h_defs[0].line, 2);
    }

    #[test]
    fn prefers_project_java_version_and_src_zip_over_sourceless_jdk() {
        let f = TestRepo::new();
        f.write("mise.toml", "[tools]\njava = \"temurin-21.0.11\"\n");

        let jdks = tempfile::tempdir().unwrap();
        let jdk_no_src = jdks.path().join("java-27-openjdk");
        let jdk_25 = jdks.path().join("openjdk-25.0.2");
        let jdk_21 = jdks.path().join("temurin-21.0.11");
        std::fs::create_dir_all(jdk_no_src.join("jmods")).unwrap();
        std::fs::write(jdk_no_src.join("jmods/java.base.jmod"), b"fake").unwrap();

        make_jar(
            &jdk_25.join("lib/src.zip"),
            &[(
                "java.base/java/lang/String.java",
                b"package java.lang;\npublic final class String { /* 25 */ }\n",
            )],
        );
        make_jar(
            &jdk_21.join("lib/src.zip"),
            &[(
                "java.base/java/lang/String.java",
                b"package java.lang;\npublic final class String { /* 21 */ }\n",
            )],
        );

        let mut env = DepEnv::empty_for_test(f.path());
        // Sourceless JDK first, then 25, then 21.
        env.java_homes = vec![jdk_no_src, jdk_25, jdk_21];

        let hit = resolve_project_external_with_env(
            &f.repo,
            f.path(),
            &RepoRevision::Worktree,
            &ExternalJavaQuery {
                fqn_candidates: vec!["java.lang.String".into()],
                member: None,
            },
            &env,
        )
        .unwrap();
        assert_eq!(hit.file, "java.base/java/lang/String.java");
        assert_eq!(hit.source_label.as_deref(), Some("jdk 21: java.base"));
        assert!(hit.snippet.contains("/* 21 */"));
        assert!(matches!(
            hit.source,
            Some(ProjectSource::External {
                root: ExternalRoot::Archive { .. },
                ..
            })
        ));
    }
}
