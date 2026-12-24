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
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri build failed");
}
