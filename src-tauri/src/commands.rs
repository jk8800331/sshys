use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use serde::Deserialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{decrypt_json, encrypt_json, validate_new_master_password};
use crate::error::{AppError, AppResult};
use crate::model::{
    AuthMethod, BatchHostResult, HostEntry, HostStatus, HostTestInput, HostUpsertInput, HostView,
    ImportMode, ImportPreview, ImportResult, PortForwardRule, PortForwardStatus, PortForwardType,
    SftpEntry, Snippet, SyncAction, SyncProviderConfig, SyncSettings, SyncSummary,
    TestConnectionResult, VaultData, VaultSecrets,
};
use crate::forward::PortForwardManager;
use crate::sftp;
use crate::ssh::{self, EphemeralAuth, SessionInput, SessionManager};
use crate::ssh_config::{self, AppliedSecretCleanup};
use crate::sync;
use crate::tabby;
use crate::vault;

pub enum StagedImportSource {
    SshConfig(ssh_config::ParsedSshConfig),
    Tabby {
        source: String,
        file_name: String,
        yaml_text: Zeroizing<String>,
        has_auth_file: bool,
    },
}

pub struct StagedImport {
    pub id: String,
    pub source: StagedImportSource,
}

pub const TRAY_ID: &str = "main-tray";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayRecentHost {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayMenuLabels {
    pub show: String,
    pub recent: String,
    pub empty: String,
    pub quit: String,
}

pub struct AppState {
    pub sessions: Arc<SessionManager>,
    pub forwards: Arc<PortForwardManager>,
    pub pending_import: Mutex<Option<StagedImport>>,
    pub host_key_prompts: Arc<ssh::HostKeyPrompts>,
    pub vault_lock: tokio::sync::Mutex<()>,
    pub close_to_tray: AtomicBool,
    pub quitting: AtomicBool,
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn build_tray_menu(
    app: &AppHandle,
    labels: &TrayMenuLabels,
    items: &[TrayRecentHost],
) -> tauri::Result<Menu<tauri::Wry>> {
    let show_item = MenuItem::with_id(app, "tray:show", &labels.show, true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let recent_submenu = if items.is_empty() {
        let empty = MenuItem::with_id(app, "tray:recent-empty", &labels.empty, false, None::<&str>)?;
        Submenu::with_items(app, &labels.recent, true, &[&empty])?
    } else {
        let mut owned = Vec::with_capacity(items.len().min(5));
        for item in items.iter().take(5) {
            let menu_id = format!("tray:recent:{}", item.id);
            owned.push(MenuItem::with_id(app, menu_id, &item.label, true, None::<&str>)?);
        }
        let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = owned
            .iter()
            .map(|m| m as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
            .collect();
        Submenu::with_items(app, &labels.recent, true, &refs)?
    };
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray:quit", &labels.quit, true, None::<&str>)?;
    Menu::with_items(app, &[&show_item, &sep1, &recent_submenu, &sep2, &quit_item])
}

#[tauri::command]
pub fn set_close_to_tray(state: State<'_, AppState>, enabled: bool) {
    state.close_to_tray.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn update_tray_recent(
    app: AppHandle,
    labels: TrayMenuLabels,
    items: Vec<TrayRecentHost>,
) -> AppResult<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let menu = build_tray_menu(&app, &labels, &items)
            .map_err(|e| AppError::Message(format!("更新托盘菜单失败: {e}")))?;
        tray.set_menu(Some(menu))
            .map_err(|e| AppError::Message(format!("设置托盘菜单失败: {e}")))?;
    }
    Ok(())
}

fn to_host_view(entry: HostEntry) -> HostView {
    let has_password = vault::get_host_password(&entry).is_some();
    HostView {
        id: entry.id,
        name: entry.name,
        group: entry.group,
        hostname: entry.hostname,
        port: entry.port,
        username: entry.username,
        auth_method: entry.auth_method,
        key_path: entry.key_path,
        proxy_jump: entry.proxy_jump,
        terminal_theme: entry.terminal_theme,
        tags: entry.tags,
        description: entry.description,
        has_password,
        updated_at: entry.updated_at,
    }
}

fn run_secret_cleanup(cleanup: AppliedSecretCleanup) -> AppResult<()> {
    for id in cleanup.delete_all_secrets {
        vault::delete_host_secrets(&id)?;
    }
    for id in cleanup.delete_passwords {
        vault::delete_host_password(&id)?;
    }
    for id in cleanup.delete_passphrases {
        vault::delete_key_passphrase(&id)?;
    }
    Ok(())
}

// ---------- Host & Snippet Commands ----------

#[tauri::command]
pub fn list_hosts() -> AppResult<Vec<HostView>> {
    let v = vault::load_vault()?;
    Ok(vault::to_host_views(&v))
}

#[tauri::command]
pub async fn upsert_host(
    state: State<'_, AppState>,
    input: HostUpsertInput,
) -> AppResult<HostView> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let entry = vault::upsert_host(&mut v, input)?;
    vault::save_vault(&v)?;
    Ok(to_host_view(entry))
}

#[tauri::command]
pub async fn set_host_theme(
    state: State<'_, AppState>,
    host_id: String,
    terminal_theme: Option<String>,
) -> AppResult<HostView> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let now = Utc::now();
    let entry = v
        .hosts
        .iter_mut()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    entry.terminal_theme = terminal_theme.filter(|s| !s.trim().is_empty() && s != "follow-ui");
    entry.updated_at = now;
    let snapshot = entry.clone();
    v.updated_at = now;
    vault::save_vault(&v)?;
    Ok(to_host_view(snapshot))
}

#[tauri::command]
pub async fn delete_host(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    vault::soft_delete_host(&mut v, &id)?;
    vault::save_vault(&v)?;
    Ok(())
}

#[tauri::command]
pub async fn rename_group(
    state: State<'_, AppState>,
    old_group: String,
    new_group: String,
) -> AppResult<usize> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let updated = vault::rename_group(&mut v, &old_group, &new_group)?;
    if updated > 0 {
        vault::save_vault(&v)?;
    }
    Ok(updated)
}

#[tauri::command]
pub async fn move_host_to_group(
    state: State<'_, AppState>,
    host_id: String,
    new_group: String,
) -> AppResult<HostView> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let entry = vault::move_host_to_group(&mut v, &host_id, &new_group)?;
    vault::save_vault(&v)?;
    Ok(to_host_view(entry))
}

#[tauri::command]
pub fn list_snippets() -> AppResult<Vec<Snippet>> {
    let v = vault::load_vault()?;
    Ok(v.snippets.into_iter().filter(|s| !s.deleted).collect())
}

#[tauri::command]
pub async fn upsert_snippet(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    command: String,
    description: String,
) -> AppResult<Snippet> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let now = Utc::now();
    let snippet = if let Some(sid) = id.filter(|s| !s.is_empty()) {
        if let Some(s) = v.snippets.iter_mut().find(|x| x.id == sid) {
            s.name = name;
            s.command = command;
            s.description = description;
            s.updated_at = now;
            s.deleted = false;
            s.clone()
        } else {
            return Err(AppError::Message("命令片段不存在".into()));
        }
    } else {
        let s = Snippet {
            id: Uuid::new_v4().to_string(),
            name,
            command,
            description,
            updated_at: now,
            deleted: false,
        };
        v.snippets.push(s.clone());
        s
    };
    v.updated_at = now;
    vault::save_vault(&v)?;
    Ok(snippet)
}

#[tauri::command]
pub async fn delete_snippet(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let now = Utc::now();
    if let Some(s) = v.snippets.iter_mut().find(|x| x.id == id && !x.deleted) {
        s.deleted = true;
        s.updated_at = now;
        v.updated_at = now;
        vault::save_vault(&v)?;
        return Ok(());
    }
    Err(AppError::Message("命令片段不存在".into()))
}

#[tauri::command]
pub fn save_terminal_log(path: String, content: String) -> AppResult<usize> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AppError::Message("保存路径不能为空".into()));
    }
    std::fs::write(trimmed, content.as_bytes())
        .map_err(|e| AppError::Message(format!("写入会话日志失败: {e}")))?;
    Ok(content.len())
}

// ---------- Port Forwarding Commands ----------

#[tauri::command]
pub fn list_port_forwards() -> AppResult<Vec<PortForwardRule>> {
    let v = vault::load_vault()?;
    Ok(v.port_forwards)
}

#[tauri::command]
pub async fn upsert_port_forward(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    host_id: String,
    forward_type: PortForwardType,
    local_port: u16,
    remote_host: String,
    remote_port: u16,
) -> AppResult<PortForwardRule> {
    if local_port == 0 {
        return Err(AppError::Message("本地端口必须在 1-65535 之间".into()));
    }
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    if !v.hosts.iter().any(|h| !h.deleted && h.id == host_id) {
        return Err(AppError::HostNotFound(host_id));
    }
    let now = Utc::now();
    let rule = if let Some(rid) = id.filter(|s| !s.trim().is_empty()) {
        if let Some(existing) = v.port_forwards.iter_mut().find(|r| r.id == rid) {
            existing.name = name.trim().to_string();
            existing.host_id = host_id;
            existing.forward_type = forward_type;
            existing.local_port = local_port;
            existing.remote_host = remote_host.trim().to_string();
            existing.remote_port = remote_port;
            existing.updated_at = now;
            existing.clone()
        } else {
            return Err(AppError::Message("转发规则不存在".into()));
        }
    } else {
        let r = PortForwardRule {
            id: Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            host_id,
            forward_type,
            local_port,
            remote_host: remote_host.trim().to_string(),
            remote_port,
            updated_at: now,
        };
        v.port_forwards.push(r.clone());
        r
    };
    v.updated_at = now;
    vault::save_vault(&v)?;
    Ok(rule)
}

#[tauri::command]
pub async fn delete_port_forward(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.forwards.stop(&id).await;
    let _guard = state.vault_lock.lock().await;
    let mut v = vault::load_vault()?;
    let before = v.port_forwards.len();
    v.port_forwards.retain(|r| r.id != id);
    if v.port_forwards.len() != before {
        v.updated_at = Utc::now();
        vault::save_vault(&v)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn list_port_forward_statuses(
    state: State<'_, AppState>,
) -> AppResult<Vec<PortForwardStatus>> {
    Ok(state.forwards.list_statuses().await)
}

#[tauri::command]
pub async fn start_port_forward(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    let v = vault::load_vault()?;
    let rule = v
        .port_forwards
        .iter()
        .find(|r| r.id == id)
        .cloned()
        .ok_or_else(|| AppError::Message("转发规则不存在".into()))?;
    let host = v
        .hosts
        .iter()
        .find(|h| !h.deleted && h.id == rule.host_id)
        .cloned()
        .ok_or_else(|| AppError::HostNotFound(rule.host_id.clone()))?;
    state
        .forwards
        .start(app, state.host_key_prompts.clone(), rule, host, v.hosts)
        .await
}

#[tauri::command]
pub async fn stop_port_forward(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.forwards.stop(&id).await;
    Ok(())
}

#[tauri::command]
pub fn get_default_ssh_config_path() -> AppResult<String> {
    Ok(ssh_config::default_ssh_config_path()?.to_string_lossy().to_string())
}

#[tauri::command]
pub fn preview_ssh_config_import(
    state: State<'_, AppState>,
    path: Option<String>,
) -> AppResult<ImportPreview> {
    let parsed = ssh_config::parse_ssh_config(path)?;
    let v = vault::load_vault()?;
    let preview_id = Uuid::new_v4().to_string();
    let preview = ssh_config::build_ssh_preview(preview_id.clone(), &parsed, &v.hosts);
    let mut guard = state
        .pending_import
        .lock()
        .map_err(|_| AppError::Message("导入状态锁异常".into()))?;
    *guard = Some(StagedImport {
        id: preview_id,
        source: StagedImportSource::SshConfig(parsed),
    });
    Ok(preview)
}

#[tauri::command]
pub fn preview_tabby_config_import(
    state: State<'_, AppState>,
    path: Option<String>,
) -> AppResult<ImportPreview> {
    let loaded = tabby::read_tabby_local(path)?;
    let v = vault::load_vault()?;
    let preview_id = Uuid::new_v4().to_string();
    let preview = tabby::preview_tabby_yaml(
        preview_id.clone(),
        "tabby_local",
        &loaded.yaml_text,
        &v.hosts,
        &loaded.source,
        &loaded.file_name,
        false,
    )?;
    let mut guard = state
        .pending_import
        .lock()
        .map_err(|_| AppError::Message("导入状态锁异常".into()))?;
    *guard = Some(StagedImport {
        id: preview_id,
        source: StagedImportSource::Tabby {
            source: loaded.source,
            file_name: loaded.file_name,
            yaml_text: loaded.yaml_text,
            has_auth_file: false,
        },
    });
    Ok(preview)
}

#[tauri::command]
pub async fn preview_tabby_gitee_import(
    state: State<'_, AppState>,
    gist_url_or_id: String,
    token: Option<String>,
) -> AppResult<ImportPreview> {
    let token = token.map(Zeroizing::new);
    let fetched = tabby::fetch_tabby_from_gitee(
        &gist_url_or_id,
        token.as_deref().map(String::as_str),
    )
    .await?;
    let v = vault::load_vault()?;
    let preview_id = Uuid::new_v4().to_string();
    let preview = tabby::preview_tabby_yaml(
        preview_id.clone(),
        "tabby_gitee",
        &fetched.yaml_text,
        &v.hosts,
        &fetched.source,
        &fetched.file_name,
        fetched.has_auth_file,
    )?;
    let mut guard = state
        .pending_import
        .lock()
        .map_err(|_| AppError::Message("导入状态锁异常".into()))?;
    *guard = Some(StagedImport {
        id: preview_id,
        source: StagedImportSource::Tabby {
            source: fetched.source,
            file_name: fetched.file_name,
            yaml_text: fetched.yaml_text,
            has_auth_file: fetched.has_auth_file,
        },
    });
    Ok(preview)
}

#[tauri::command]
pub async fn commit_import(
    state: State<'_, AppState>,
    preview_id: String,
    mode: ImportMode,
) -> AppResult<ImportResult> {
    let _guard = state.vault_lock.lock().await;
    let staged = {
        let mut guard = state
            .pending_import
            .lock()
            .map_err(|_| AppError::Message("导入状态锁异常".into()))?;
        match guard.as_ref() {
            Some(s) if s.id == preview_id => guard.take().unwrap(),
            _ => {
                return Err(AppError::Message(
                    "导入预览已失效或已处理，请重新读取配置".into(),
                ));
            }
        }
    };

    let restore_staged = |staged: StagedImport| {
        if let Ok(mut guard) = state.pending_import.lock() {
            if guard.is_none() {
                *guard = Some(staged);
            }
        }
    };

    let mut v = match vault::load_vault() {
        Ok(v) => v,
        Err(e) => {
            restore_staged(staged);
            return Err(e);
        }
    };

    match &staged.source {
        StagedImportSource::SshConfig(parsed) => {
            let (result, cleanup) = match ssh_config::apply_ssh_import(parsed, mode, &mut v) {
                Ok(res) => res,
                Err(e) => {
                    restore_staged(staged);
                    return Err(e);
                }
            };
            if result.imported > 0 || result.updated > 0 || result.removed_existing > 0 {
                if let Err(e) = vault::save_vault(&v) {
                    restore_staged(staged);
                    return Err(e);
                }
                run_secret_cleanup(cleanup)?;
            }
            Ok(result)
        }
        StagedImportSource::Tabby {
            source,
            file_name,
            yaml_text,
            has_auth_file,
        } => {
            let (result, rollback, cleanup) =
                match tabby::apply_tabby_import(yaml_text, source, file_name, *has_auth_file, mode, &mut v) {
                    Ok(res) => res,
                    Err(e) => {
                        restore_staged(staged);
                        return Err(e);
                    }
                };
            if result.imported > 0 || result.updated > 0 || result.removed_existing > 0 {
                if let Err(e) = vault::save_vault(&v) {
                    rollback.rollback();
                    restore_staged(staged);
                    return Err(e);
                }
                run_secret_cleanup(cleanup)?;
            }
            Ok(result)
        }
    }
}

#[tauri::command]
pub fn cancel_import(state: State<'_, AppState>, preview_id: Option<String>) -> AppResult<()> {
    let mut guard = state
        .pending_import
        .lock()
        .map_err(|_| AppError::Message("导入状态锁异常".into()))?;
    match preview_id {
        Some(id) => {
            if guard.as_ref().map(|s| s.id == id).unwrap_or(false) {
                *guard = None;
            }
        }
        None => {
            *guard = None;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn export_ssh_config() -> AppResult<String> {
    let v = vault::load_vault()?;
    Ok(ssh_config::export_ssh_config_text(&v))
}

#[tauri::command]
pub fn get_default_tabby_config_path() -> AppResult<String> {
    Ok(tabby::default_tabby_config_path()?.to_string_lossy().to_string())
}

#[tauri::command]
pub fn get_data_dir() -> AppResult<String> {
    Ok(vault::data_dir()?.to_string_lossy().to_string())
}

// ---------- Interactive Terminal Session Commands ----------

#[tauri::command]
pub async fn test_host_connection(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: HostTestInput,
) -> AppResult<TestConnectionResult> {
    let hostname = input.hostname.trim().to_string();
    let username = input.username.trim().to_string();
    if hostname.is_empty() {
        return Err(AppError::Message("主机地址不能为空".into()));
    }
    if username.is_empty() {
        return Err(AppError::Message("用户名不能为空".into()));
    }
    if input.port == 0 {
        return Err(AppError::Message("端口必须在 1-65535 之间".into()));
    }
    let display_name = {
        let n = input.name.trim();
        if n.is_empty() {
            hostname.clone()
        } else {
            n.to_string()
        }
    };
    let mut candidate = HostEntry::new(
        display_name,
        String::new(),
        hostname,
        input.port,
        username,
        input.auth_method.clone(),
    );
    candidate.key_path = input.key_path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    candidate.proxy_jump = input
        .proxy_jump
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let v = vault::load_vault()?;
    let matching_existing = input
        .id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|id| v.hosts.iter().find(|h| !h.deleted && h.id == id))
        .filter(|existing| existing.same_connection_identity(&candidate));

    let typed_password = input.password.filter(|s| !s.is_empty()).map(Zeroizing::new);
    let typed_passphrase = input
        .key_passphrase
        .filter(|s| !s.is_empty())
        .map(Zeroizing::new);

    let auth_override = match candidate.auth_method {
        AuthMethod::Password => EphemeralAuth {
            password: typed_password.or_else(|| matching_existing.and_then(vault::get_host_password)),
            key_passphrase: None,
        },
        AuthMethod::Key => EphemeralAuth {
            password: None,
            key_passphrase: typed_passphrase
                .or_else(|| matching_existing.and_then(vault::get_key_passphrase)),
        },
    };

    let latency_ms = ssh::test_connection(
        app,
        &candidate,
        &v.hosts,
        &auth_override,
        state.host_key_prompts.clone(),
    )
    .await?;
    Ok(TestConnectionResult { latency_ms })
}

#[tauri::command]
pub async fn ssh_connect(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    host_id: String,
    cols: u32,
    rows: u32,
    on_output: Channel<InvokeResponseBody>,
) -> AppResult<String> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .cloned()
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    ssh::open_terminal_session(
        app,
        host,
        v.hosts,
        cols,
        rows,
        on_output,
        state.sessions.clone(),
        state.host_key_prompts.clone(),
    )
    .await
}

#[tauri::command]
pub fn respond_host_key(state: State<'_, AppState>, request_id: String, accept: bool) -> AppResult<()> {
    state.host_key_prompts.respond(&request_id, accept)
}

#[tauri::command]
pub async fn ssh_write(state: State<'_, AppState>, session_id: String, data: Vec<u8>) -> AppResult<()> {
    state.sessions.send(&session_id, SessionInput::Data(data)).await
}

#[tauri::command]
pub async fn ssh_resize(state: State<'_, AppState>, session_id: String, cols: u32, rows: u32) -> AppResult<()> {
    state
        .sessions
        .send(&session_id, SessionInput::Resize { cols, rows })
        .await
}

#[tauri::command]
pub async fn ssh_disconnect(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    let _ = state.sessions.send(&session_id, SessionInput::Close).await;
    Ok(())
}

// ---------- Batch Execution & Status Monitoring ----------

#[tauri::command]
pub async fn batch_exec(host_ids: Vec<String>, command: String) -> AppResult<Vec<BatchHostResult>> {
    if command.trim().is_empty() {
        return Err(AppError::Message("命令不能为空".into()));
    }
    let v = vault::load_vault()?;
    let targets: Vec<_> = v
        .hosts
        .iter()
        .filter(|h| !h.deleted && host_ids.contains(&h.id))
        .cloned()
        .collect();
    if targets.is_empty() {
        return Err(AppError::Message("请至少选择一台主机".into()));
    }
    Ok(ssh::batch_exec(targets, v.hosts, command).await)
}

#[tauri::command]
pub async fn fetch_statuses(host_ids: Vec<String>) -> AppResult<Vec<HostStatus>> {
    let v = vault::load_vault()?;
    let targets: Vec<_> = v
        .hosts
        .iter()
        .filter(|h| !h.deleted && (host_ids.is_empty() || host_ids.contains(&h.id)))
        .cloned()
        .collect();
    Ok(ssh::fetch_host_statuses(targets, v.hosts).await)
}

// ---------- SFTP Commands ----------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpListResult {
    pub path: String,
    pub entries: Vec<SftpEntry>,
}

#[tauri::command]
pub async fn sftp_list(host_id: String, remote_dir: String) -> AppResult<SftpListResult> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    let (path, entries) = sftp::list_dir(host, &v.hosts, &remote_dir).await?;
    Ok(SftpListResult { path, entries })
}

#[tauri::command]
pub async fn sftp_upload(host_id: String, local_path: String, remote_dir: String) -> AppResult<String> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    sftp::upload_file(host, &v.hosts, &local_path, &remote_dir).await
}

#[tauri::command]
pub async fn sftp_download(host_id: String, remote_path: String, local_path: String) -> AppResult<u64> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    sftp::download_file(host, &v.hosts, &remote_path, &local_path).await
}

#[tauri::command]
pub async fn sftp_remove(host_id: String, remote_path: String, is_dir: bool) -> AppResult<()> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    sftp::remove_entry(host, &v.hosts, &remote_path, is_dir).await
}

#[tauri::command]
pub async fn sftp_mkdir(host_id: String, remote_path: String) -> AppResult<()> {
    let v = vault::load_vault()?;
    let host = v
        .hosts
        .iter()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id))?;
    sftp::make_dir(host, &v.hosts, &remote_path).await
}

// ---------- Multi-device E2EE Sync Commands ----------

const SECRET_MASK: &str = "••••••••";

#[tauri::command]
pub fn remove_known_host(hostname: String, port: u16, proxy_jump: Option<String>) -> AppResult<()> {
    ssh::remove_known_host(&hostname, port, proxy_jump.as_deref())
}

#[tauri::command]
pub fn get_sync_settings() -> AppResult<SyncSettings> {
    let mut s = vault::load_sync_settings()?;
    // Always redact provider password/token before sending back to UI
    match &mut s.provider {
        SyncProviderConfig::WebDav { password, .. } => {
            let has_keyring = vault::get_sync_secret(vault::SYNC_KEY_WEBDAV)
                .map(|v| !v.is_empty())
                .unwrap_or(false);
            *password = if !password.is_empty() || has_keyring {
                SECRET_MASK.to_string()
            } else {
                String::new()
            };
        }
        SyncProviderConfig::GitHub { token, .. } => {
            let has_keyring = vault::get_sync_secret(vault::SYNC_KEY_GITHUB)
                .map(|v| !v.is_empty())
                .unwrap_or(false);
            *token = if !token.is_empty() || has_keyring {
                SECRET_MASK.to_string()
            } else {
                String::new()
            };
        }
        SyncProviderConfig::Gitee { token, .. } => {
            let has_keyring = vault::get_sync_secret(vault::SYNC_KEY_GITEE)
                .map(|v| !v.is_empty())
                .unwrap_or(false);
            *token = if !token.is_empty() || has_keyring {
                SECRET_MASK.to_string()
            } else {
                String::new()
            };
        }
        _ => {}
    }
    let has_master = s.save_master_password
        && vault::get_sync_secret(vault::SYNC_KEY_MASTER)
            .map(|v| !v.is_empty())
            .unwrap_or(false);
    s.master_password = if has_master {
        SECRET_MASK.to_string()
    } else {
        String::new()
    };
    Ok(s)
}

#[tauri::command]
pub async fn save_sync_settings(
    state: State<'_, AppState>,
    mut settings: SyncSettings,
) -> AppResult<()> {
    let _guard = state.vault_lock.lock().await;
    sync::validate_provider_config(&settings.provider)?;
    let prev = vault::load_sync_settings()?;

    // Bind saved secrets to their original target and clean up unused provider secrets
    match &mut settings.provider {
        SyncProviderConfig::None => {
            vault::delete_sync_secret(vault::SYNC_KEY_WEBDAV)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITHUB)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITEE)?;
            vault::delete_sync_secret(vault::SYNC_KEY_MASTER)?;
            settings.save_master_password = false;
        }
        SyncProviderConfig::Local { .. } => {
            vault::delete_sync_secret(vault::SYNC_KEY_WEBDAV)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITHUB)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITEE)?;
        }
        SyncProviderConfig::WebDav { url, password, .. } => {
            vault::delete_sync_secret(vault::SYNC_KEY_GITHUB)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITEE)?;
            let normalized_new = sync::normalize_webdav_url(url)?;
            let same_target = match &prev.provider {
                SyncProviderConfig::WebDav { url: old_url, .. } => sync::normalize_webdav_url(old_url)
                    .map(|u| u.as_str().trim_end_matches('/') == normalized_new.as_str().trim_end_matches('/'))
                    .unwrap_or(false),
                _ => false,
            };
            let is_new_secret = !password.is_empty() && password != SECRET_MASK;
            if is_new_secret {
                let secret = Zeroizing::new(std::mem::take(password));
                vault::set_sync_secret(vault::SYNC_KEY_WEBDAV, &secret)?;
            } else if !same_target {
                let has_existing = vault::get_sync_secret(vault::SYNC_KEY_WEBDAV)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if has_existing {
                    return Err(AppError::Sync(
                        "WebDAV 地址已变更，为防止凭据泄露，请重新输入新地址的应用密码".into(),
                    ));
                }
            }
            *url = normalized_new.as_str().trim_end_matches('/').to_string();
            *password = String::new();
        }
        SyncProviderConfig::GitHub { owner, repo, token, .. } => {
            vault::delete_sync_secret(vault::SYNC_KEY_WEBDAV)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITEE)?;
            let same_target = match &prev.provider {
                SyncProviderConfig::GitHub {
                    owner: old_owner,
                    repo: old_repo,
                    ..
                } => {
                    old_owner.eq_ignore_ascii_case(owner.trim())
                        && old_repo.eq_ignore_ascii_case(repo.trim())
                }
                _ => false,
            };
            let is_new_secret = !token.is_empty() && token != SECRET_MASK;
            if is_new_secret {
                let secret = Zeroizing::new(std::mem::take(token));
                vault::set_sync_secret(vault::SYNC_KEY_GITHUB, &secret)?;
            } else if !same_target {
                let has_existing = vault::get_sync_secret(vault::SYNC_KEY_GITHUB)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if has_existing {
                    return Err(AppError::Sync(
                        "GitHub 仓库已变更，为防止 Token 误用，请重新输入 Personal Access Token".into(),
                    ));
                }
            }
            *token = String::new();
        }
        SyncProviderConfig::Gitee {
            gist_id,
            file_name,
            token,
        } => {
            vault::delete_sync_secret(vault::SYNC_KEY_WEBDAV)?;
            vault::delete_sync_secret(vault::SYNC_KEY_GITHUB)?;
            let normalized_id = if gist_id.trim().is_empty() {
                String::new()
            } else {
                sync::parse_gitee_gist_id(gist_id)?
            };
            let normalized_file = sync::validate_gitee_sync_filename(file_name)?;
            let old_id = match &prev.provider {
                SyncProviderConfig::Gitee { gist_id: old, .. } => old.trim().to_string(),
                _ => String::new(),
            };
            let is_new_secret = !token.is_empty() && token != SECRET_MASK;
            if is_new_secret {
                let secret = Zeroizing::new(std::mem::take(token));
                vault::set_sync_secret(vault::SYNC_KEY_GITEE, &secret)?;
            } else if !normalized_id.is_empty() && old_id != normalized_id {
                let has_existing = vault::get_sync_secret(vault::SYNC_KEY_GITEE)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if has_existing {
                    return Err(AppError::Sync(
                        "Gitee 代码片段已变更，为防止 Token 误用，请重新输入 Gitee 私人令牌".into(),
                    ));
                }
            }
            *gist_id = normalized_id;
            *file_name = normalized_file;
            *token = String::new();
        }
    }
    if settings.save_master_password {
        let is_new_master =
            !settings.master_password.is_empty() && settings.master_password != SECRET_MASK;
        if is_new_master {
            let secret = Zeroizing::new(std::mem::take(&mut settings.master_password));
            vault::set_sync_secret(vault::SYNC_KEY_MASTER, &secret)?;
        }
    } else {
        vault::delete_sync_secret(vault::SYNC_KEY_MASTER)?;
    }
    settings.master_password = String::new();
    vault::save_sync_settings(&settings)?;
    Ok(())
}

struct SyncSecretRollback {
    passwords: Vec<(String, Option<Zeroizing<String>>)>,
    passphrases: Vec<(String, Option<Zeroizing<String>>)>,
}

impl SyncSecretRollback {
    fn rollback(self) {
        for (id, prev) in self.passwords.into_iter().rev() {
            let _ = vault::restore_host_secret(
                &id,
                vault::HostSecretKind::Password,
                prev.as_deref().map(String::as_str),
            );
        }
        for (id, prev) in self.passphrases.into_iter().rev() {
            let _ = vault::restore_host_secret(
                &id,
                vault::HostSecretKind::Passphrase,
                prev.as_deref().map(String::as_str),
            );
        }
    }
}

fn apply_active_secrets_with_rollback(
    secrets: &VaultSecrets,
    active_hosts: &std::collections::HashMap<String, HostEntry>,
) -> AppResult<SyncSecretRollback> {
    let mut rb = SyncSecretRollback {
        passwords: Vec::new(),
        passphrases: Vec::new(),
    };
    for (id, pw) in &secrets.passwords {
        let Some(host) = active_hosts.get(id) else {
            continue;
        };
        let prev = match vault::snapshot_host_secret(id, vault::HostSecretKind::Password) {
            Ok(prev) => prev,
            Err(e) => {
                rb.rollback();
                return Err(e);
            }
        };
        if let Err(e) = vault::set_host_password(host, pw) {
            rb.rollback();
            return Err(e);
        }
        rb.passwords.push((id.clone(), prev));
    }
    for (id, pp) in &secrets.passphrases {
        let Some(host) = active_hosts.get(id) else {
            continue;
        };
        let prev = match vault::snapshot_host_secret(id, vault::HostSecretKind::Passphrase) {
            Ok(prev) => prev,
            Err(e) => {
                rb.rollback();
                return Err(e);
            }
        };
        if let Err(e) = vault::set_key_passphrase(host, pp) {
            rb.rollback();
            return Err(e);
        }
        rb.passphrases.push((id.clone(), prev));
    }
    Ok(rb)
}

fn update_last_synced(created_gitee_id: &Option<String>) -> AppResult<chrono::DateTime<Utc>> {
    let now = Utc::now();
    let mut saved_settings = vault::load_sync_settings()?;
    if let (Some(ref new_id), SyncProviderConfig::Gitee { gist_id, .. }) =
        (created_gitee_id, &mut saved_settings.provider)
    {
        *gist_id = new_id.clone();
    }
    saved_settings.last_synced_at = Some(now);
    vault::save_sync_settings(&saved_settings)?;
    Ok(now)
}

async fn execute_sync_action(master_password: String, action: SyncAction) -> AppResult<SyncSummary> {
    let mut settings = vault::load_sync_settings()?;
    let master_password = if master_password == SECRET_MASK && settings.save_master_password {
        Zeroizing::new(vault::get_sync_secret(vault::SYNC_KEY_MASTER).unwrap_or_default())
    } else {
        Zeroizing::new(master_password)
    };
    if master_password.is_empty() {
        return Err(AppError::Message("主密码不能为空".into()));
    }
    if matches!(action, SyncAction::Upload | SyncAction::Merge) {
        validate_new_master_password(&master_password)?;
    }

    // Hydrate only the matching provider's secret from OS keyring
    match &mut settings.provider {
        SyncProviderConfig::WebDav { password, .. } => {
            *password = vault::get_sync_secret(vault::SYNC_KEY_WEBDAV).unwrap_or_default();
        }
        SyncProviderConfig::GitHub { token, .. } => {
            *token = vault::get_sync_secret(vault::SYNC_KEY_GITHUB).unwrap_or_default();
        }
        SyncProviderConfig::Gitee { token, .. } => {
            *token = vault::get_sync_secret(vault::SYNC_KEY_GITEE).unwrap_or_default();
        }
        _ => {}
    }

    let gitee_create_target = match &settings.provider {
        SyncProviderConfig::Gitee {
            gist_id,
            file_name,
            token,
        } if gist_id.trim().is_empty() => Some((
            if file_name.trim().is_empty() {
                sync::DEFAULT_GITEE_SYNC_FILE.to_string()
            } else {
                file_name.trim().to_string()
            },
            Zeroizing::new(token.clone()),
        )),
        _ => None,
    };

    let provider = sync::build_provider(&settings.provider)?;
    // Never download from or upload to a publicly visible repository/gist.
    provider.ensure_private().await?;
    let local = vault::load_vault()?;

    match action {
        SyncAction::Upload => {
            let mut payload = local.clone();
            if settings.sync_secrets {
                payload.secrets = Some(vault::collect_secrets_for_sync(&local));
            } else {
                payload.secrets = None;
            }
            payload.updated_at = Utc::now();

            let active_hosts = payload.hosts.iter().filter(|h| !h.deleted).count();
            let pw = master_password.clone();
            let encrypted = tokio::task::spawn_blocking(move || encrypt_json(&payload, &pw))
                .await
                .map_err(|e| AppError::Message(format!("加密任务失败: {e}")))??;

            let created_gitee_id = if let Some((file_name, token)) = gitee_create_target {
                let new_id = sync::create_gitee_gist(&file_name, &token, &encrypted).await?;
                Some(new_id)
            } else {
                provider.push(&encrypted).await?;
                None
            };

            let now = update_last_synced(&created_gitee_id)?;
            Ok(SyncSummary {
                pulled: false,
                pushed: true,
                hosts_total: active_hosts,
                merged_hosts: 0,
                synced_at: now,
                message: if let Some(new_id) = created_gitee_id {
                    format!("已新建私密 Gitee 片段（ID: {new_id}），并上传覆盖远端（共 {active_hosts} 台主机）")
                } else {
                    format!("已加密上传并覆盖远端（共 {active_hosts} 台主机）")
                },
            })
        }
        SyncAction::DownloadMerge => {
            if gitee_create_target.is_some() {
                return Err(AppError::Sync(
                    "尚未绑定 Gitee 代码片段 ID，无法下载远端配置；请先填入片段 ID 或执行上传/合并".into(),
                ));
            }
            let Some(bytes) = provider.pull().await? else {
                return Err(AppError::Sync("远端尚未存在加密同步文件，无法下载".into()));
            };
            let pw = master_password.clone();
            let remote: VaultData = tokio::task::spawn_blocking(move || decrypt_json(&bytes, &pw))
                .await
                .map_err(|e| AppError::Message(format!("解密任务失败: {e}")))??;
            let (merged, merged_hosts) = vault::merge_vaults(&local, &remote, settings.sync_secrets);
            let active_hosts: std::collections::HashMap<String, HostEntry> = merged
                .hosts
                .iter()
                .filter(|h| !h.deleted)
                .cloned()
                .map(|h| (h.id.clone(), h))
                .collect();

            let rollback = if settings.sync_secrets {
                if let Some(secrets) = &merged.secrets {
                    Some(apply_active_secrets_with_rollback(secrets, &active_hosts)?)
                } else {
                    None
                }
            } else {
                None
            };

            let mut local_clean = merged.clone();
            local_clean.secrets = None;
            if let Err(e) = vault::save_vault(&local_clean) {
                if let Some(rb) = rollback {
                    rb.rollback();
                }
                return Err(e);
            }
            vault::scrub_deleted_host_secrets(&merged)?;

            let active_host_count = active_hosts.len();
            let now = update_last_synced(&None)?;
            Ok(SyncSummary {
                pulled: true,
                pushed: false,
                hosts_total: active_host_count,
                merged_hosts,
                synced_at: now,
                message: format!("下载合并完成：合并 {merged_hosts} 项变更，当前共 {active_host_count} 台主机（未上传远端）"),
            })
        }
        SyncAction::DownloadOverwrite => {
            if gitee_create_target.is_some() {
                return Err(AppError::Sync(
                    "尚未绑定 Gitee 代码片段 ID，无法下载远端配置；请先填入片段 ID 或执行上传/合并".into(),
                ));
            }
            let Some(bytes) = provider.pull().await? else {
                return Err(AppError::Sync("远端尚未存在加密同步文件，无法覆盖本地".into()));
            };
            let pw = master_password.clone();
            let remote: VaultData = tokio::task::spawn_blocking(move || decrypt_json(&bytes, &pw))
                .await
                .map_err(|e| AppError::Message(format!("解密任务失败: {e}")))??;

            let active_hosts: std::collections::HashMap<String, HostEntry> = remote
                .hosts
                .iter()
                .filter(|h| !h.deleted)
                .cloned()
                .map(|h| (h.id.clone(), h))
                .collect();
            let active_ids: std::collections::HashSet<String> =
                active_hosts.keys().cloned().collect();
            let removed_local = local
                .hosts
                .iter()
                .filter(|h| !h.deleted && !active_ids.contains(&h.id))
                .count();
            let stale_secret_ids: Vec<String> = local
                .hosts
                .iter()
                .filter(|h| !active_ids.contains(&h.id))
                .map(|h| h.id.clone())
                .collect();

            let rollback = if settings.sync_secrets {
                if let Some(secrets) = &remote.secrets {
                    Some(apply_active_secrets_with_rollback(secrets, &active_hosts)?)
                } else {
                    None
                }
            } else {
                None
            };

            let mut local_clean = remote.clone();
            local_clean.secrets = None;
            if let Err(e) = vault::save_vault(&local_clean) {
                if let Some(rb) = rollback {
                    rb.rollback();
                }
                return Err(e);
            }
            // Scrub tombstoned remote hosts and local hosts removed by overwrite only after save succeeds
            vault::scrub_deleted_host_secrets(&remote)?;
            for id in stale_secret_ids {
                vault::delete_host_secrets(&id)?;
            }

            let active_host_count = active_hosts.len();
            let now = update_last_synced(&None)?;
            Ok(SyncSummary {
                pulled: true,
                pushed: false,
                hosts_total: active_host_count,
                merged_hosts: active_host_count,
                synced_at: now,
                message: if removed_local > 0 {
                    format!("已用远端覆盖本地：当前共 {active_host_count} 台主机，移除本地独有 {removed_local} 台（原配置已自动备份）")
                } else {
                    format!("已用远端覆盖本地：当前共 {active_host_count} 台主机（原配置已自动备份）")
                },
            })
        }
        SyncAction::Merge => {
            let (merged, pulled, merged_hosts) = match provider.pull().await? {
                Some(bytes) => {
                    let pw = master_password.clone();
                    let remote: VaultData =
                        tokio::task::spawn_blocking(move || decrypt_json(&bytes, &pw))
                            .await
                            .map_err(|e| AppError::Message(format!("解密任务失败: {e}")))??;
                    let (m, cnt) = vault::merge_vaults(&local, &remote, settings.sync_secrets);
                    (m, true, cnt)
                }
                None => {
                    let mut m = local.clone();
                    if settings.sync_secrets {
                        m.secrets = Some(vault::collect_secrets_for_sync(&local));
                    }
                    (m, false, 0)
                }
            };

            let active_hosts: std::collections::HashMap<String, HostEntry> = merged
                .hosts
                .iter()
                .filter(|h| !h.deleted)
                .cloned()
                .map(|h| (h.id.clone(), h))
                .collect();
            let active_host_count = active_hosts.len();

            if pulled {
                let rollback = if settings.sync_secrets {
                    if let Some(secrets) = &merged.secrets {
                        Some(apply_active_secrets_with_rollback(secrets, &active_hosts)?)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let mut local_clean = merged.clone();
                local_clean.secrets = None;
                if let Err(e) = vault::save_vault(&local_clean) {
                    if let Some(rb) = rollback {
                        rb.rollback();
                    }
                    return Err(e);
                }
                vault::scrub_deleted_host_secrets(&merged)?;
            }

            // Encrypt and push E2EE envelope off the async executor
            let pw = master_password.clone();
            let payload_to_encrypt = merged.clone();
            let encrypted =
                tokio::task::spawn_blocking(move || encrypt_json(&payload_to_encrypt, &pw))
                    .await
                    .map_err(|e| AppError::Message(format!("加密任务失败: {e}")))??;

            let created_gitee_id = if let Some((file_name, token)) = gitee_create_target {
                let new_id = sync::create_gitee_gist(&file_name, &token, &encrypted).await?;
                Some(new_id)
            } else {
                provider.push(&encrypted).await?;
                None
            };

            // Persist merged local vault only after remote creation/push succeeds when initializing a new remote store
            if !pulled {
                vault::scrub_deleted_host_secrets(&merged)?;
                let mut local_clean = merged.clone();
                local_clean.secrets = None;
                vault::save_vault(&local_clean)?;
            }

            let now = update_last_synced(&created_gitee_id)?;
            Ok(SyncSummary {
                pulled,
                pushed: true,
                hosts_total: active_host_count,
                merged_hosts,
                synced_at: now,
                message: if let Some(new_id) = created_gitee_id {
                    format!("已自动新建私密 Gitee 片段（ID: {new_id}），并加密上传 {active_host_count} 台主机")
                } else if pulled {
                    format!("同步完成：合并 {merged_hosts} 项变更，当前共 {active_host_count} 台主机")
                } else {
                    format!("首次初始化远端加密库，已上传 {active_host_count} 台主机")
                },
            })
        }
    }
}

#[tauri::command]
pub async fn sync_now(
    state: State<'_, AppState>,
    master_password: String,
) -> AppResult<SyncSummary> {
    let _guard = state.vault_lock.lock().await;
    execute_sync_action(master_password, SyncAction::Merge).await
}

#[tauri::command]
pub async fn run_sync_action(
    state: State<'_, AppState>,
    master_password: String,
    action: SyncAction,
) -> AppResult<SyncSummary> {
    let _guard = state.vault_lock.lock().await;
    execute_sync_action(master_password, action).await
}
