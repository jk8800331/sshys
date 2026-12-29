mod commands;
mod crypto;
mod error;
mod model;
mod sftp;
mod ssh;
mod ssh_config;
mod sync;
mod tabby;
mod vault;

use std::sync::{Arc, Mutex};

use commands::AppState;
use ssh::SessionManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState {
        sessions: Arc::new(SessionManager::default()),
        pending_import: Mutex::new(None),
        host_key_prompts: Arc::new(ssh::HostKeyPrompts::default()),
        vault_lock: tokio::sync::Mutex::new(()),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::list_hosts,
            commands::upsert_host,
            commands::set_host_theme,
            commands::delete_host,
            commands::rename_group,
            commands::move_host_to_group,
            commands::list_snippets,
            commands::upsert_snippet,
            commands::get_default_ssh_config_path,
            commands::preview_ssh_config_import,
            commands::preview_tabby_config_import,
            commands::preview_tabby_gitee_import,
            commands::commit_import,
            commands::cancel_import,
            commands::export_ssh_config,
            commands::get_default_tabby_config_path,
            commands::get_data_dir,
            commands::ssh_connect,
            commands::respond_host_key,
            commands::ssh_write,
            commands::ssh_resize,
            commands::ssh_disconnect,
            commands::remove_known_host,
            commands::batch_exec,
            commands::fetch_statuses,
            commands::sftp_list,
            commands::sftp_upload,
            commands::sftp_download,
            commands::sftp_remove,
            commands::sftp_mkdir,
            commands::get_sync_settings,
            commands::save_sync_settings,
            commands::sync_now,
            commands::run_sync_action,
        ])
        .run(tauri::generate_context!())
        .expect("error while running sshys");
}
