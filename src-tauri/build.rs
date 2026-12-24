/// Every app command. An app ACL manifest makes Tauri deny whatever a capability doesn't name.
const COMMANDS: &[&str] = &[
    "root", "cards", "search", "open_doc", "save_content", "save_image", "save_card", "create", "trash", "import_files",
    "neighbors", "graph", "history", "restore", "open_external", "agent_command", "export_zip", "import_zip",
    "memory_mode", "memory_context", "recall", "set_fullscreen", "folder_info", "open_folder", "reveal", "folders",
    "create_folder", "set_title", "rename", "rename_folder", "trash_folder", "import_paths", "version_content", "agent_changes", "keep_change", "undo_change",
    "save_export",
    "rows", "set_property", "references", "create_text", "set_block_external",
    "bring_preview", "bring_import",
    "presenter", "export_html",
    "set_capture_shortcut", "capture_append", "capture_close",
    "find", "replace", "undo_rewrite", "tags", "retag", "tasks", "set_task",
    "terminal_setup", "terminal_open", "terminal_write", "terminal_drawn", "terminal_resize", "terminal_close", "terminal_busy",
    "terminal_run", "programs", "trusted", "trust_folder",
    // run code (run.rs, capabilities/run.json)
    "run_commands", "set_run_command", "run_snippet",
    // agents (agents.rs, capabilities/agents.json)
    "agent_words",

    // git (git.rs, capabilities/git.json)
    "git_here", "git_state", "git_compare", "git_commit", "git_switch", "git_init", "git_stop",

    // code help (lsp.rs, capabilities/lsp.json)
    "lsp_start", "lsp_send", "lsp_stop",

    // agent panel (acp.rs, capabilities/acp.json)
    "acp_need", "acp_start", "acp_prompt", "acp_answer", "acp_stop", "acp_always",

    // updates (update.rs, capabilities/update.json)
    "update_offered", "update_check", "update_download", "update_others", "update_install",

    // project scripts (project.rs, capabilities/project.json)
    "project_scripts",
    "preview_open",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri build failed");
}
