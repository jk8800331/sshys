mod commands;
mod crypto;
mod error;
mod forward;
mod model;
mod sftp;
mod ssh;
mod ssh_config;
mod sync;
mod tabby;
mod vault;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use commands::{AppState, TrayMenuLabels};
use forward::PortForwardManager;
use ssh::SessionManager;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState {
        sessions: Arc::new(SessionManager::default()),
        forwards: Arc::new(PortForwardManager::default()),
        pending_import: Mutex::new(None),
        host_key_prompts: Arc::new(ssh::HostKeyPrompts::default()),
        vault_lock: tokio::sync::Mutex::new(()),
        close_to_tray: AtomicBool::new(true),
        quitting: AtomicBool::new(false),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            let default_labels = TrayMenuLabels {
                show: "显示主窗口".into(),
                recent: "最近使用".into(),
                empty: "暂无最近连接".into(),
                quit: "退出 sshys".into(),
            };
            let menu = commands::build_tray_menu(app.handle(), &default_labels, &[])?;
            let mut builder = TrayIconBuilder::with_id(commands::TRAY_ID)
                .menu(&menu)
                .tooltip("sshys")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    let id = event.id().as_ref();
                    if id == "tray:show" {
                        commands::show_main_window(app);
                    } else if id == "tray:quit" {
                        app.state::<AppState>().quitting.store(true, Ordering::Relaxed);
                        app.exit(0);
                    } else if let Some(host_id) = id.strip_prefix("tray:recent:") {
                        commands::show_main_window(app);
                        let _ = app.emit("tray:connect-host", host_id.to_string());
                    }
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        commands::show_main_window(tray.app_handle());
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
            let _ = builder.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.state::<AppState>();
                    let quitting = state.quitting.load(Ordering::Relaxed);
                    let close_to_tray = state.close_to_tray.load(Ordering::Relaxed);
                    if !quitting && close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_hosts,
            commands::upsert_host,
            commands::set_host_theme,
            commands::delete_host,
            commands::rename_group,
            commands::move_host_to_group,
            commands::list_snippets,
            commands::upsert_snippet,
            commands::delete_snippet,
            commands::save_terminal_log,
            commands::list_port_forwards,
            commands::upsert_port_forward,
            commands::delete_port_forward,
            commands::list_port_forward_statuses,
            commands::start_port_forward,
            commands::stop_port_forward,
            commands::get_default_ssh_config_path,
            commands::preview_ssh_config_import,
            commands::preview_tabby_config_import,
            commands::preview_tabby_gitee_import,
            commands::commit_import,
            commands::cancel_import,
            commands::export_ssh_config,
            commands::get_default_tabby_config_path,
            commands::get_data_dir,
            commands::test_host_connection,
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
            commands::set_close_to_tray,
            commands::update_tray_recent,
        ])
        .run(tauri::generate_context!())
        .expect("error while running sshys");
}
