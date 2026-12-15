//! The backend over loopback HTTP, for `scripts/record-demo.mjs`: the README's demo is
//! the real frontend in a headless browser, driven by a script, against these commands
//! and a real repository. Test-only — it never ships in the app.
//!
//! `REVIEW_ME_DEMO_PORT=1431 cargo test --lib demo_bridge -- --ignored --nocapture`
//! serves `POST /` with `{"cmd": "...", "args": {...}}` (the arguments `invoke` sends,
//! camelCase) and answers `{"ok": value}` or `{"err": message}`, until a
//! `{"cmd": "__shutdown"}`. It serves the commands a review needs, not the ones that
//! need the app's own state (recent repos, project discovery, repo search).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::async_runtime::block_on;

use crate::commands;
use crate::error::AppResult;

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, String> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("argument {key}: {e}"))
}

fn reply<T: Serialize>(result: AppResult<T>) -> Result<Value, String> {
    result
        .map_err(|e| e.to_string())
        .and_then(|value| serde_json::to_value(value).map_err(|e| e.to_string()))
}

/// Call `$f` with the arguments named, in order, read from `$args`.
macro_rules! call {
    ($args:ident, $f:expr $(, $key:literal)*) => {
        reply($f($(arg($args, $key)?),*))
    };
}

fn dispatch(cmd: &str, a: &Value) -> Result<Value, String> {
    match cmd {
        // Without the app's handle: `open_repo` minus remembering it as a recent repo.
        "open_repo" => {
            let path: String = arg(a, "path")?;
            reply(crate::repo::open(&PathBuf::from(path)).and_then(|r| crate::repo::info(&r)))
        }
        "compute_diff" => call!(a, commands::compute_diff, "repo", "spec"),
        "list_branches" => call!(a, commands::list_branches, "repo"),
        "review_base" => call!(a, commands::review_base, "repo", "branchRef"),
        "list_commits" => {
            call!(a, commands::list_commits, "repo", "refName", "baseRef", "skip", "limit")
        }
        "commit_reviews" => call!(a, commands::commit_reviews, "repo", "oids"),
        "log_coverage" => reply(block_on(commands::log_coverage(
            arg(a, "repo")?,
            arg(a, "refName")?,
            arg(a, "baseRef")?,
        ))),
        "resolve_commit" => call!(a, commands::resolve_commit, "repo", "rev"),
        "read_file" => call!(a, commands::read_file, "repo", "source", "path"),
        "read_preview" => reply(block_on(commands::read_preview(
            arg(a, "repo")?,
            arg(a, "source")?,
            arg(a, "path")?,
        ))),
        // The app sends raw bytes; over JSON they are an array of numbers, which the
        // frontend reads the same way.
        "read_image" => call!(a, commands::read_image_bytes, "repo", "source", "path"),
        "load_tags" => call!(a, commands::load_tags, "repo", "scope"),
        "flags_for_commits" => call!(a, commands::flags_for_commits, "repo", "oids"),
        "resolve_flags" => call!(a, commands::resolve_flags, "repo", "scope", "flags"),
        "unmark_commits" => call!(a, commands::unmark_commits, "repo", "scope", "oids"),
        "add_reviewed_tag" => call!(
            a, commands::add_reviewed_tag,
            "repo", "scope", "file", "startLine", "endLine", "kind", "side"
        ),
        "add_flag_tag" => call!(
            a, commands::add_flag_tag,
            "repo", "scope", "file", "startLine", "endLine", "kind", "side", "note", "severity"
        ),
        "add_ignored_tag" => call!(
            a, commands::add_ignored_tag,
            "repo", "scope", "file", "startLine", "endLine", "kind", "side"
        ),
        "set_flag_note" => call!(a, commands::set_flag_note, "repo", "scope", "id", "note"),
        "remove_tag" => call!(a, commands::remove_tag, "repo", "scope", "id"),
        "clear_tags" => call!(a, commands::clear_tags, "repo", "scope"),
        "unmark_range" => call!(
            a, commands::unmark_range,
            "repo", "scope", "file", "startLine", "endLine", "side"
        ),
        "export_notes" => call!(a, commands::export_notes, "repo", "refName", "baseRef"),
        "fuzzy_files" => {
            call!(a, commands::fuzzy_files, "repo", "source", "query", "limit", "only")
        }
        "find_counterpart" => call!(a, commands::find_counterpart, "repo", "source", "path"),
        "list_repo_dir" => call!(a, commands::list_repo_dir, "repo", "source", "path"),
        "build_symbol_index" => call!(a, commands::build_symbol_index, "repo", "source"),
        "xref_extensions" => Ok(json!(commands::xref_extensions())),
        "symbol_at" => call!(a, commands::symbol_at, "repo", "source", "path", "line", "col"),
        "find_definition" => call!(a, commands::find_definition, "repo", "source", "symbol"),
        "find_references" => call!(a, commands::find_references, "repo", "source", "symbol"),
        "symbol_occurrences" => {
            call!(a, commands::symbol_occurrences, "repo", "source", "path", "line", "col")
        }
        "list_recent_repos" => Ok(json!([])),
        _ => Err(format!("the demo bridge doesn't serve {cmd}")),
    }
}

/// Answer one request; false once asked to shut down.
fn handle(stream: TcpStream) -> std::io::Result<bool> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let cmd = request["cmd"].as_str().unwrap_or_default();
    let running = cmd != "__shutdown";
    let response = if running {
        match dispatch(cmd, &request["args"]) {
            Ok(value) => json!({ "ok": value }),
            Err(message) => {
                eprintln!("demo bridge: {cmd} failed: {message}");
                json!({ "err": message })
            }
        }
    } else {
        json!({ "ok": null })
    }
    .to_string();
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response.len(),
        response
    )?;
    stream.flush()?;
    Ok(running)
}

#[test]
#[ignore]
fn demo_bridge() {
    let Ok(port) = std::env::var("REVIEW_ME_DEMO_PORT") else {
        eprintln!("set REVIEW_ME_DEMO_PORT to serve the backend for scripts/record-demo.mjs");
        return;
    };
    // The symbol index is process-global; nothing else may use it while we serve.
    let _guard = crate::xref::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let listener = TcpListener::bind(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
    eprintln!("demo bridge listening on 127.0.0.1:{port}");
    for stream in listener.incoming() {
        match stream.and_then(handle) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => eprintln!("demo bridge: {error}"),
        }
    }
}
