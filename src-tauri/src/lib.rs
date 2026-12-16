mod branches;
mod commands;
mod commits;
mod counterpart;
mod coverage;
mod deps;
mod diff;
mod error;
mod fs_browse;
mod fuzzy;
mod generated;
mod grep;
mod notes;
mod preview;
mod project_discovery;
mod queries;
mod repo;
mod repo_library;
mod review_commit;
mod review_dir;
mod revision;
mod storage;
mod tags;
mod tree;
mod whole_commit;
mod window;
mod xref;
#[cfg(test)]
mod demo_bridge;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod xref_validate;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(grep::SearchRegistry::default())
        .setup(|app| window::create_main(app))
        .invoke_handler(tauri::generate_handler![
            commands::open_repo,
            commands::compute_diff,
            commands::list_branches,
            commands::review_base,
            commands::list_commits,
            commands::commit_reviews,
            commands::log_coverage,
            commands::whole_commit_plan,
            commands::mark_commits_reviewed,
            commands::resolve_commit,
            commands::list_recent_repos,
            commands::forget_repo,
            commands::list_project_library,
            commands::search_projects,
            commands::discover_projects,
            commands::add_project_search_path,
            commands::remove_project_search_path,
            commands::set_project_search_path_depth,
            commands::ignore_discovered_project,
            commands::cleanup_projects,
            commands::list_file_system_entries,
            commands::create_directory,
            commands::read_file,
            commands::read_preview,
            commands::read_image,
            commands::load_tags,
            commands::flags_for_commits,
            commands::resolve_flags,
            commands::unmark_commits,
            commands::add_reviewed_tag,
            commands::add_flag_tag,
            commands::add_ignored_tag,
            commands::set_flag_note,
            commands::remove_tag,
            commands::clear_tags,
            commands::unmark_range,
            commands::export_notes,
            commands::reviewed_commit_preflight,
            commands::prepare_reviewed_commit,
            commands::abort_reviewed_commit,
            commands::commit_reviewed_changes,
            commands::fuzzy_files,
            commands::search_repo,
            commands::cancel_repo_search,
            commands::find_counterpart,
            commands::list_repo_dir,
            commands::build_symbol_index,
            commands::xref_extensions,
            commands::xref_audit,
            commands::symbol_at,
            commands::find_definition,
            commands::find_references,
            commands::symbol_occurrences,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
