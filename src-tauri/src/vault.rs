use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use keyring::Entry;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::model::{AuthMethod, HostEntry, HostUpsertInput, HostView, Snippet, SyncSettings, VaultData, VaultSecrets};

const KEYRING_SERVICE: &str = "com.sshys.desktop";
const PASS_PREFIX: &str = "pw:";
const PASSPHRASE_PREFIX: &str = "pp:";
const BOUND_SECRET_PREFIX: &str = "sshys-bound-secret-v1:";
pub const SYNC_KEY_WEBDAV: &str = "sync:webdav";
pub const SYNC_KEY_GITHUB: &str = "sync:github";
pub const SYNC_KEY_GITEE: &str = "sync:gitee";
pub const SYNC_KEY_MASTER: &str = "sync:master";

#[derive(Clone, Copy, Debug)]
pub enum HostSecretKind {
    Password,
    Passphrase,
}

#[derive(Serialize, Deserialize)]
struct BoundSecret {
    v: u8,
    bind: String,
    value: String,
}

enum BoundSecretState {
    /// Credential written by an older sshys version; it will be bound to the
    /// current host identity on first successful read.
    Legacy(Zeroizing<String>),
    Matched(Zeroizing<String>),
    /// The entry exists but belongs to a different host/account identity.
    Retired,
}

#[cfg(unix)]
fn set_dir_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_dir_private(_path: &Path) {}

/// Atomically write a private file (0600 on Unix) via a fresh temp file + rename
/// so readers never observe truncated content and pre-existing symlinks are never followed.
pub fn write_private_file(path: &Path, data: &[u8]) -> AppResult<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_path = parent.join(format!(".{file_name}.tmp-{}", Uuid::new_v4()));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let write_res = (|| -> AppResult<()> {
        let mut file = opts.open(&tmp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

pub fn data_dir() -> AppResult<PathBuf> {
    let base = dirs::config_dir().ok_or_else(|| AppError::Message("无法定位用户配置目录".into()))?;
    let dir = base.join("sshys");
    let backups = dir.join("backups");
    fs::create_dir_all(&backups)?;
    set_dir_private(&dir);
    set_dir_private(&backups);
    Ok(dir)
}

pub fn vault_path() -> AppResult<PathBuf> {
    Ok(data_dir()?.join("vault.json"))
}

pub fn sync_settings_path() -> AppResult<PathBuf> {
    Ok(data_dir()?.join("sync.json"))
}

pub fn load_vault() -> AppResult<VaultData> {
    let path = vault_path()?;
    if !path.exists() {
        let v = VaultData::default();
        save_vault(&v)?;
        return Ok(v);
    }
    let content = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&content)?)
}

pub fn save_vault(vault: &VaultData) -> AppResult<()> {
    let path = vault_path()?;
    // Keep lightweight private snapshot before overwriting
    if path.exists() {
        let backup_name = format!(
            "vault-{}-{}.json",
            Utc::now().format("%Y%m%d-%H%M%S%3f"),
            &Uuid::new_v4().simple().to_string()[..6]
        );
        let backup_dir = data_dir()?.join("backups");
        let backup_path = backup_dir.join(backup_name);
        if let Ok(prev) = fs::read(&path) {
            let _ = write_private_file(&backup_path, &prev);
        }
        prune_backups(&backup_dir, 10);
    }
    let json = serde_json::to_string_pretty(vault)?;
    write_private_file(&path, json.as_bytes())?;
    Ok(())
}

fn prune_backups(dir: &PathBuf, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    files.sort();
    if files.len() > keep {
        for old in &files[..files.len() - keep] {
            let _ = fs::remove_file(old);
        }
    }
}

pub fn load_sync_settings() -> AppResult<SyncSettings> {
    let path = sync_settings_path()?;
    if !path.exists() {
        return Ok(SyncSettings::default());
    }
    let content = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&content)?)
}

pub fn save_sync_settings(settings: &SyncSettings) -> AppResult<()> {
    let path = sync_settings_path()?;
    let json = serde_json::to_string_pretty(settings)?;
    write_private_file(&path, json.as_bytes())?;
    Ok(())
}

// ---------- OS Native Keyring helpers (macOS Keychain / Windows Credential Manager / Linux Secret Service) ----------

fn keyring_entry(key: &str) -> AppResult<Entry> {
    Entry::new(KEYRING_SERVICE, key).map_err(|e| AppError::Message(format!("凭据库初始化失败: {e}")))
}

fn host_secret_key(host_id: &str, kind: HostSecretKind) -> String {
    match kind {
        HostSecretKind::Password => format!("{PASS_PREFIX}{host_id}"),
        HostSecretKind::Passphrase => format!("{PASSPHRASE_PREFIX}{host_id}"),
    }
}

fn connection_binding(host: &HostEntry) -> String {
    fn feed(hasher: &mut Sha256, value: &[u8]) {
        hasher.update((value.len() as u64).to_be_bytes());
        hasher.update(value);
    }

    let mut hasher = Sha256::new();
    feed(&mut hasher, b"sshys-host-identity-v1");
    feed(&mut hasher, host.hostname.trim().to_ascii_lowercase().as_bytes());
    hasher.update(host.port.to_be_bytes());
    feed(&mut hasher, host.username.as_bytes());
    feed(
        &mut hasher,
        match &host.auth_method {
            AuthMethod::Password => b"password",
            AuthMethod::Key => b"key",
        },
    );
    match host.effective_key_path() {
        Some(path) => {
            feed(&mut hasher, b"key");
            feed(&mut hasher, path.as_bytes());
        }
        None => feed(&mut hasher, b"no-key"),
    }
    match host
        .proxy_jump
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(jump) => {
            feed(&mut hasher, b"jump");
            feed(&mut hasher, jump.as_bytes());
        }
        None => feed(&mut hasher, b"no-jump"),
    }
    format!("{:x}", hasher.finalize())
}

fn encode_bound_secret(host: &HostEntry, secret: &str) -> AppResult<Zeroizing<String>> {
    let wrapped = BoundSecret {
        v: 1,
        bind: connection_binding(host),
        value: secret.to_string(),
    };
    let json = serde_json::to_string(&wrapped)?;
    Ok(Zeroizing::new(format!("{BOUND_SECRET_PREFIX}{json}")))
}

fn inspect_bound_secret(host: &HostEntry, raw: &str) -> BoundSecretState {
    let Some(json) = raw.strip_prefix(BOUND_SECRET_PREFIX) else {
        return BoundSecretState::Legacy(Zeroizing::new(raw.to_string()));
    };
    match serde_json::from_str::<BoundSecret>(json) {
        Ok(wrapped)
            if wrapped.v == 1 && wrapped.bind == connection_binding(host) =>
        {
            BoundSecretState::Matched(Zeroizing::new(wrapped.value))
        }
        _ => BoundSecretState::Retired,
    }
}

fn raw_keyring_value(entry: &Entry) -> AppResult<Option<Zeroizing<String>>> {
    match entry.get_password() {
        Ok(value) => Ok(Some(Zeroizing::new(value))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::Message(format!("读取系统凭据库失败: {e}"))),
    }
}

fn delete_keyring_entry(entry: &Entry) -> AppResult<()> {
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AppError::Message(format!("清理系统凭据库失败: {e}"))),
    }
}

fn set_bound_host_secret(host: &HostEntry, kind: HostSecretKind, secret: &str) -> AppResult<()> {
    let entry = keyring_entry(&host_secret_key(&host.id, kind))?;
    if secret.is_empty() {
        return delete_keyring_entry(&entry);
    }
    let wrapped = encode_bound_secret(host, secret)?;
    let label = match kind {
        HostSecretKind::Password => "保存密码",
        HostSecretKind::Passphrase => "保存私钥口令",
    };
    entry
        .set_password(&wrapped)
        .map_err(|e| AppError::Message(format!("{label}到系统凭据库失败: {e}")))
}

fn get_bound_host_secret(host: &HostEntry, kind: HostSecretKind) -> Option<Zeroizing<String>> {
    let entry = keyring_entry(&host_secret_key(&host.id, kind)).ok()?;
    let raw = raw_keyring_value(&entry).ok()??;
    match inspect_bound_secret(host, &raw) {
        BoundSecretState::Matched(secret) => Some(secret),
        BoundSecretState::Legacy(secret) => {
            // Migrate legacy plaintext-in-keyring entries in place. If the
            // binding cannot be persisted, fail closed and require re-entry.
            let wrapped = encode_bound_secret(host, &secret).ok()?;
            entry.set_password(&wrapped).ok()?;
            Some(secret)
        }
        BoundSecretState::Retired => None,
    }
}

pub fn set_host_password(host: &HostEntry, password: &str) -> AppResult<()> {
    set_bound_host_secret(host, HostSecretKind::Password, password)
}

pub fn get_host_password(host: &HostEntry) -> Option<Zeroizing<String>> {
    get_bound_host_secret(host, HostSecretKind::Password)
}

pub fn set_key_passphrase(host: &HostEntry, passphrase: &str) -> AppResult<()> {
    set_bound_host_secret(host, HostSecretKind::Passphrase, passphrase)
}

pub fn get_key_passphrase(host: &HostEntry) -> Option<Zeroizing<String>> {
    get_bound_host_secret(host, HostSecretKind::Passphrase)
}

fn delete_host_secret_of_kind(host_id: &str, kind: HostSecretKind) -> AppResult<()> {
    let entry = keyring_entry(&host_secret_key(host_id, kind))?;
    delete_keyring_entry(&entry)
}

pub fn delete_host_password(host_id: &str) -> AppResult<()> {
    delete_host_secret_of_kind(host_id, HostSecretKind::Password)
}

pub fn delete_key_passphrase(host_id: &str) -> AppResult<()> {
    delete_host_secret_of_kind(host_id, HostSecretKind::Passphrase)
}

pub fn delete_host_secrets(host_id: &str) -> AppResult<()> {
    let password_res = delete_host_secret_of_kind(host_id, HostSecretKind::Password);
    let passphrase_res = delete_host_secret_of_kind(host_id, HostSecretKind::Passphrase);
    password_res.and(passphrase_res)
}

/// Read the raw keyring value for rollback purposes. It includes the host
/// identity binding, so a failed import/sync can restore the exact prior entry.
pub fn snapshot_host_secret(
    host_id: &str,
    kind: HostSecretKind,
) -> AppResult<Option<Zeroizing<String>>> {
    let entry = keyring_entry(&host_secret_key(host_id, kind))?;
    raw_keyring_value(&entry)
}

pub fn restore_host_secret(
    host_id: &str,
    kind: HostSecretKind,
    raw: Option<&str>,
) -> AppResult<()> {
    let entry = keyring_entry(&host_secret_key(host_id, kind))?;
    match raw.filter(|value| !value.is_empty()) {
        Some(value) => entry
            .set_password(value)
            .map_err(|e| AppError::Message(format!("恢复系统凭据失败: {e}"))),
        None => delete_keyring_entry(&entry),
    }
}

pub fn set_sync_secret(key: &str, secret: &str) -> AppResult<()> {
    let entry = keyring_entry(key)?;
    if secret.is_empty() {
        return delete_keyring_entry(&entry);
    }
    entry
        .set_password(secret)
        .map_err(|e| AppError::Message(format!("保存同步凭据失败: {e}")))
}

pub fn get_sync_secret(key: &str) -> Option<String> {
    keyring_entry(key).ok()?.get_password().ok()
}

pub fn delete_sync_secret(key: &str) -> AppResult<()> {
    let entry = keyring_entry(key)?;
    delete_keyring_entry(&entry)
}

// ---------- Host CRUD & Views ----------

pub fn to_host_views(vault: &VaultData) -> Vec<HostView> {
    let mut views: Vec<HostView> = vault
        .hosts
        .iter()
        .filter(|h| !h.deleted)
        .map(|h| HostView {
            id: h.id.clone(),
            name: h.name.clone(),
            group: h.group.clone(),
            hostname: h.hostname.clone(),
            port: h.port,
            username: h.username.clone(),
            auth_method: h.auth_method.clone(),
            key_path: h.key_path.clone(),
            proxy_jump: h.proxy_jump.clone(),
            terminal_theme: h.terminal_theme.clone(),
            tags: h.tags.clone(),
            description: h.description.clone(),
            has_password: get_host_password(h).is_some(),
            updated_at: h.updated_at,
        })
        .collect();
    views.sort_by(|a, b| a.group.cmp(&b.group).then_with(|| a.name.cmp(&b.name)));
    views
}

fn is_bad_control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

fn validate_host_field(value: &str, label: &str) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::Message(format!("{label}不能为空")));
    }
    if trimmed.chars().any(is_bad_control) {
        return Err(AppError::Message(format!("{label}包含非法控制字符")));
    }
    Ok(trimmed.to_string())
}

pub fn upsert_host(vault: &mut VaultData, input: HostUpsertInput) -> AppResult<HostEntry> {
    let now = Utc::now();
    let name = validate_host_field(&input.name, "主机别名")?;
    let hostname = validate_host_field(&input.hostname, "主机地址")?;
    if hostname.chars().any(|c| c.is_whitespace()) {
        return Err(AppError::Message("主机地址不能包含空白字符".into()));
    }
    let username = validate_host_field(&input.username, "用户名")?;
    let group = {
        let g = input.group.trim();
        if g.is_empty() {
            "默认分组".to_string()
        } else if g.chars().any(is_bad_control) {
            return Err(AppError::Message("分组名包含非法控制字符".into()));
        } else {
            g.to_string()
        }
    };
    let port = if input.port == 0 { 22 } else { input.port };
    let key_path = input.key_path.filter(|s| !s.trim().is_empty());
    if let Some(ref kp) = key_path {
        if kp.chars().any(is_bad_control) {
            return Err(AppError::Message("私钥路径包含非法控制字符".into()));
        }
    }
    let proxy_jump = input.proxy_jump.filter(|s| !s.trim().is_empty());
    if let Some(ref pj) = proxy_jump {
        if pj.chars().any(is_bad_control) {
            return Err(AppError::Message("跳板机名称包含非法控制字符".into()));
        }
    }
    let terminal_theme = input
        .terminal_theme
        .filter(|s| !s.trim().is_empty() && s != "follow-ui");

    let (entry, identity_changed) = if let Some(id) = input.id.filter(|s| !s.is_empty()) {
        if let Some(existing) = vault.hosts.iter_mut().find(|h| h.id == id) {
            let mut candidate = HostEntry::new(
                name.clone(),
                group.clone(),
                hostname.clone(),
                port,
                username.clone(),
                input.auth_method.clone(),
            );
            candidate.key_path = key_path.clone();
            candidate.proxy_jump = proxy_jump.clone();
            let identity_changed = !existing.same_connection_identity(&candidate);
            existing.name = name;
            existing.group = group;
            existing.hostname = hostname;
            existing.port = port;
            existing.username = username;
            existing.auth_method = input.auth_method;
            existing.key_path = key_path;
            existing.proxy_jump = proxy_jump;
            existing.terminal_theme = terminal_theme;
            existing.tags = input.tags;
            existing.description = input.description;
            existing.updated_at = now;
            existing.deleted = false;
            (existing.clone(), identity_changed)
        } else {
            return Err(AppError::HostNotFound(id));
        }
    } else {
        let mut h = HostEntry::new(
            name,
            group,
            hostname,
            port,
            username,
            input.auth_method,
        );
        h.key_path = key_path;
        h.proxy_jump = proxy_jump;
        h.terminal_theme = terminal_theme;
        h.tags = input.tags;
        h.description = input.description;
        vault.hosts.push(h.clone());
        (h, false)
    };

    // A credential is only valid for the exact endpoint/account/auth identity
    // it was entered for. Clear it when any connection-identity field changes;
    // a newly supplied password/passphrase below is then bound to the new
    // identity. Display-only edits (name/group/tags/description/theme) keep it.
    if identity_changed {
        delete_host_secrets(&entry.id)?;
    }

    if let Some(pw) = input.password.map(Zeroizing::new) {
        if !pw.is_empty() {
            set_host_password(&entry, &pw)?;
        }
    }
    if let Some(pp) = input.key_passphrase.map(Zeroizing::new) {
        if !pp.is_empty() {
            set_key_passphrase(&entry, &pp)?;
        }
    }

    vault.updated_at = now;
    Ok(entry)
}

pub fn soft_delete_host(vault: &mut VaultData, id: &str) -> AppResult<()> {
    let host = vault
        .hosts
        .iter_mut()
        .find(|h| h.id == id)
        .ok_or_else(|| AppError::HostNotFound(id.to_string()))?;
    host.deleted = true;
    host.updated_at = Utc::now();
    vault.updated_at = Utc::now();
    delete_host_secrets(id)?;
    Ok(())
}

pub fn effective_group_name(group: &str) -> &str {
    let trimmed = group.trim();
    if trimmed.is_empty() {
        "默认分组"
    } else {
        trimmed
    }
}

pub fn rename_group(vault: &mut VaultData, old_group: &str, new_group: &str) -> AppResult<usize> {
    let old_clean = effective_group_name(old_group);
    let new_clean = validate_host_field(new_group, "分组名")?;
    if old_clean == new_clean {
        return Ok(0);
    }
    let now = Utc::now();
    let mut updated = 0usize;
    for h in vault.hosts.iter_mut().filter(|h| !h.deleted) {
        if effective_group_name(&h.group) == old_clean {
            h.group = new_clean.clone();
            h.updated_at = now;
            updated += 1;
        }
    }
    if updated > 0 {
        vault.updated_at = now;
    }
    Ok(updated)
}

pub fn move_host_to_group(
    vault: &mut VaultData,
    host_id: &str,
    new_group: &str,
) -> AppResult<HostEntry> {
    let clean_group = {
        let g = new_group.trim();
        if g.is_empty() {
            "默认分组".to_string()
        } else if g.chars().any(is_bad_control) {
            return Err(AppError::Message("分组名包含非法控制字符".into()));
        } else {
            g.to_string()
        }
    };
    let now = Utc::now();
    let entry = vault
        .hosts
        .iter_mut()
        .find(|h| h.id == host_id && !h.deleted)
        .ok_or_else(|| AppError::HostNotFound(host_id.to_string()))?;
    if effective_group_name(&entry.group) != clean_group {
        entry.group = clean_group;
        entry.updated_at = now;
        vault.updated_at = now;
    }
    Ok(entry.clone())
}

// ---------- Secret bundling for E2EE sync ----------

pub fn collect_secrets_for_sync(vault: &VaultData) -> VaultSecrets {
    let mut secrets = VaultSecrets::default();
    for h in &vault.hosts {
        if h.deleted {
            continue;
        }
        if let Some(pw) = get_host_password(h) {
            secrets.passwords.insert(h.id.clone(), pw.to_string());
        }
        if let Some(pp) = get_key_passphrase(h) {
            secrets.passphrases.insert(h.id.clone(), pp.to_string());
        }
    }
    secrets
}

/// Remove local OS keyring credentials for any host marked deleted (tombstoned).
pub fn scrub_deleted_host_secrets(vault: &VaultData) -> AppResult<()> {
    for h in &vault.hosts {
        if h.deleted {
            delete_host_secrets(&h.id)?;
        }
    }
    Ok(())
}

/// Record-level Last-Write-Wins merge preserving tombstones (soft deletes).
pub fn merge_vaults(local: &VaultData, remote: &VaultData, sync_secrets: bool) -> (VaultData, usize) {
    let mut host_map: HashMap<String, HostEntry> = HashMap::new();
    let mut merged_count = 0usize;

    for h in &local.hosts {
        host_map.insert(h.id.clone(), h.clone());
    }
    for rh in &remote.hosts {
        match host_map.get(&rh.id) {
            Some(lh) if lh.updated_at >= rh.updated_at => {}
            _ => {
                host_map.insert(rh.id.clone(), rh.clone());
                merged_count += 1;
            }
        }
    }

    let mut snip_map: HashMap<String, Snippet> = HashMap::new();
    for s in &local.snippets {
        snip_map.insert(s.id.clone(), s.clone());
    }
    for rs in &remote.snippets {
        match snip_map.get(&rs.id) {
            Some(ls) if ls.updated_at >= rs.updated_at => {}
            _ => {
                snip_map.insert(rs.id.clone(), rs.clone());
            }
        }
    }

    let merged_hosts: Vec<HostEntry> = host_map.into_values().collect();
    let active_ids: std::collections::HashSet<String> = merged_hosts
        .iter()
        .filter(|h| !h.deleted)
        .map(|h| h.id.clone())
        .collect();
    let local_by_id: HashMap<&str, &HostEntry> =
        local.hosts.iter().map(|h| (h.id.as_str(), h)).collect();
    let identity_changed_ids: std::collections::HashSet<String> = merged_hosts
        .iter()
        .filter(|merged| {
            local_by_id
                .get(merged.id.as_str())
                .map(|local_host| !local_host.same_connection_identity(merged))
                .unwrap_or(false)
        })
        .map(|h| h.id.clone())
        .collect();

    let merged_secrets = if sync_secrets {
        let mut s = collect_secrets_for_sync(local);
        // Never carry a local credential over to a different host/account.
        // A remote vault may explicitly supply a different secret below.
        s.passwords.retain(|id, _| !identity_changed_ids.contains(id));
        s.passphrases.retain(|id, _| !identity_changed_ids.contains(id));
        if let Some(rs) = &remote.secrets {
            for (k, v) in &rs.passwords {
                if active_ids.contains(k) {
                    s.passwords.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            for (k, v) in &rs.passphrases {
                if active_ids.contains(k) {
                    s.passphrases.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            // If remote host entry won LWW and is still active, prefer remote secret
            for rh in &remote.hosts {
                if !active_ids.contains(&rh.id) {
                    continue;
                }
                let remote_newer = local
                    .hosts
                    .iter()
                    .find(|lh| lh.id == rh.id)
                    .map(|lh| rh.updated_at > lh.updated_at)
                    .unwrap_or(true);
                if remote_newer {
                    if let Some(pw) = rs.passwords.get(&rh.id) {
                        s.passwords.insert(rh.id.clone(), pw.clone());
                    }
                    if let Some(pp) = rs.passphrases.get(&rh.id) {
                        s.passphrases.insert(rh.id.clone(), pp.clone());
                    }
                }
            }
        }
        // Scrub any secrets belonging to deleted or unknown hosts
        s.passwords.retain(|id, _| active_ids.contains(id));
        s.passphrases.retain(|id, _| active_ids.contains(id));
        Some(s)
    } else {
        // Preserve remote encrypted secrets (minus tombstoned hosts) so a device with
        // sync_secrets=false never wipes other devices' synced credentials.
        remote.secrets.as_ref().map(|rs| {
            let mut preserved = rs.clone();
            preserved.passwords.retain(|id, _| active_ids.contains(id));
            preserved.passphrases.retain(|id, _| active_ids.contains(id));
            preserved
        })
    };

    // Merge port_forwards with LWW (dropping rules for deleted hosts)
    let mut pf_map: HashMap<String, crate::model::PortForwardRule> = HashMap::new();
    for r in local.port_forwards.iter().chain(remote.port_forwards.iter()) {
        if !active_ids.contains(&r.host_id) {
            continue;
        }
        pf_map
            .entry(r.id.clone())
            .and_modify(|existing| {
                if r.updated_at > existing.updated_at {
                    *existing = r.clone();
                }
            })
            .or_insert_with(|| r.clone());
    }

    let merged = VaultData {
        version: local.version.max(remote.version),
        hosts: merged_hosts,
        snippets: snip_map.into_values().collect(),
        port_forwards: pf_map.into_values().collect(),
        secrets: merged_secrets,
        updated_at: Utc::now(),
    };
    (merged, merged_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AuthMethod;
    use chrono::Duration;

    #[test]
    fn merge_uses_lww_and_respects_tombstone() {
        let t1 = Utc::now();
        let t2 = t1 + Duration::seconds(60);

        let mut h_local = HostEntry::new("api".into(), "prod".into(), "1.1.1.1".into(), 22, "root".into(), AuthMethod::Key);
        h_local.updated_at = t1;
        let id = h_local.id.clone();

        let mut h_remote = h_local.clone();
        h_remote.deleted = true;
        h_remote.updated_at = t2;

        let local = VaultData { version: 1, hosts: vec![h_local], snippets: vec![], port_forwards: vec![], secrets: None, updated_at: t1 };
        let remote = VaultData { version: 1, hosts: vec![h_remote], snippets: vec![], port_forwards: vec![], secrets: None, updated_at: t2 };

        let (merged, count) = merge_vaults(&local, &remote, false);
        assert_eq!(count, 1);
        let item = merged.hosts.iter().find(|h| h.id == id).unwrap();
        assert!(item.deleted);
    }

    #[test]
    fn merge_scrubs_secrets_for_deleted_hosts() {
        let t1 = Utc::now();
        let t2 = t1 + Duration::seconds(60);

        let mut h = HostEntry::new("db".into(), "prod".into(), "10.0.0.2".into(), 22, "root".into(), AuthMethod::Password);
        h.updated_at = t1;
        let id = h.id.clone();

        let mut h_del = h.clone();
        h_del.deleted = true;
        h_del.updated_at = t2;

        let mut rs = VaultSecrets::default();
        rs.passwords.insert(id.clone(), "should-be-removed".into());

        let local = VaultData { version: 1, hosts: vec![h], snippets: vec![], port_forwards: vec![], secrets: None, updated_at: t1 };
        let remote = VaultData { version: 1, hosts: vec![h_del], snippets: vec![], port_forwards: vec![], secrets: Some(rs), updated_at: t2 };

        let (merged, _) = merge_vaults(&local, &remote, true);
        let secrets = merged.secrets.unwrap();
        assert!(!secrets.passwords.contains_key(&id));
    }

    #[test]
    fn merge_with_sync_secrets_false_preserves_remote_active_secrets() {
        let t1 = Utc::now();
        let h_active = HostEntry::new("app".into(), "prod".into(), "10.0.0.3".into(), 22, "deploy".into(), AuthMethod::Password);
        let active_id = h_active.id.clone();

        let mut h_del = HostEntry::new("old".into(), "prod".into(), "10.0.0.4".into(), 22, "deploy".into(), AuthMethod::Password);
        h_del.deleted = true;
        let del_id = h_del.id.clone();

        let mut rs = VaultSecrets::default();
        rs.passwords.insert(active_id.clone(), "keep-me".into());
        rs.passwords.insert(del_id.clone(), "scrub-me".into());

        let local = VaultData { version: 1, hosts: vec![h_active.clone()], snippets: vec![], port_forwards: vec![], secrets: None, updated_at: t1 };
        let remote = VaultData { version: 1, hosts: vec![h_active, h_del], snippets: vec![], port_forwards: vec![], secrets: Some(rs), updated_at: t1 };

        let (merged, _) = merge_vaults(&local, &remote, false);
        let preserved = merged.secrets.expect("remote secrets should be preserved");
        assert_eq!(preserved.passwords.get(&active_id).map(|s| s.as_str()), Some("keep-me"));
        assert!(!preserved.passwords.contains_key(&del_id));
    }

    #[test]
    fn upsert_host_rejects_empty_and_control_chars() {
        let mut v = VaultData::default();
        let bad = HostUpsertInput {
            id: None,
            name: "bad\nname".into(),
            group: "prod".into(),
            hostname: "10.0.0.1".into(),
            port: 22,
            username: "root".into(),
            auth_method: AuthMethod::Key,
            key_path: None,
            proxy_jump: None,
            terminal_theme: None,
            tags: vec![],
            description: String::new(),
            password: None,
            key_passphrase: None,
        };
        assert!(upsert_host(&mut v, bad).is_err());

        let bad_host = HostUpsertInput {
            id: None,
            name: "ok".into(),
            group: "prod".into(),
            hostname: "10.0.0.1 extra".into(),
            port: 22,
            username: "root".into(),
            auth_method: AuthMethod::Key,
            key_path: None,
            proxy_jump: None,
            terminal_theme: None,
            tags: vec![],
            description: String::new(),
            password: None,
            key_passphrase: None,
        };
        assert!(upsert_host(&mut v, bad_host).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn write_private_file_replaces_symlink_and_sets_0600() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("sshys-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        fs::write(&victim, b"original").unwrap();
        let link = dir.join("vault.json");
        symlink(&victim, &link).unwrap();

        write_private_file(&link, b"new-secret").unwrap();
        assert_eq!(fs::read(&victim).unwrap(), b"original");
        assert_eq!(fs::read(&link).unwrap(), b"new-secret");
        let mode = fs::metadata(&link).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_and_move_group_update_matching_active_hosts_only() {
        let mut v = VaultData::default();
        let h1 = HostEntry::new("a".into(), "".into(), "1.1.1.1".into(), 22, "root".into(), AuthMethod::Key);
        let h2 = HostEntry::new("b".into(), "默认分组".into(), "1.1.1.2".into(), 22, "root".into(), AuthMethod::Key);
        let mut h3 = HostEntry::new("c".into(), "默认分组".into(), "1.1.1.3".into(), 22, "root".into(), AuthMethod::Key);
        h3.deleted = true;
        let h1_id = h1.id.clone();
        v.hosts = vec![h1, h2, h3];

        let changed = rename_group(&mut v, "默认分组", "基础节点").unwrap();
        assert_eq!(changed, 2);
        assert_eq!(v.hosts[0].group, "基础节点");
        assert_eq!(v.hosts[1].group, "基础节点");
        assert_eq!(v.hosts[2].group, "默认分组");

        assert!(rename_group(&mut v, "基础节点", "bad\nname").is_err());

        let moved = move_host_to_group(&mut v, &h1_id, "生产环境").unwrap();
        assert_eq!(moved.group, "生产环境");
        assert_eq!(v.hosts[0].group, "生产环境");
        assert_eq!(v.hosts[1].group, "基础节点");
    }

    #[test]
    fn connection_identity_ignores_display_fields_and_default_key_path() {
        let mut host = HostEntry::new(
            "prod".into(),
            "生产".into(),
            "Example.COM".into(),
            22,
            "deploy".into(),
            AuthMethod::Key,
        );
        let mut default_key = host.clone();
        default_key.key_path = Some("~/.ssh/id_ed25519".into());
        assert!(host.same_connection_identity(&default_key));

        let mut renamed = host.clone();
        renamed.name = "prod-renamed".into();
        renamed.group = "其他".into();
        renamed.tags = vec!["tag".into()];
        renamed.description = "description".into();
        renamed.terminal_theme = Some("dracula".into());
        assert!(host.same_connection_identity(&renamed));

        host.key_path = Some("/tmp/other-key".into());
        assert!(!host.same_connection_identity(&default_key));

        let mut different_port = host.clone();
        different_port.port = 2222;
        assert!(!host.same_connection_identity(&different_port));

        let mut different_host = host.clone();
        different_host.hostname = "evil.example".into();
        assert!(!host.same_connection_identity(&different_host));

        let mut password = HostEntry::new(
            "p".into(),
            "生产".into(),
            "10.0.0.1".into(),
            22,
            "root".into(),
            AuthMethod::Password,
        );
        let mut with_ignored_key = password.clone();
        with_ignored_key.key_path = Some("/unused/key".into());
        assert!(password.same_connection_identity(&with_ignored_key));
        password.proxy_jump = Some("jump-a".into());
        assert!(!password.same_connection_identity(&with_ignored_key));
    }

    #[test]
    fn bound_secret_is_retired_when_host_identity_changes() {
        let host = HostEntry::new(
            "prod".into(),
            "生产".into(),
            "10.0.0.1".into(),
            22,
            "deploy".into(),
            AuthMethod::Password,
        );
        let wrapped = encode_bound_secret(&host, "secret-value").unwrap();
        assert!(matches!(
            inspect_bound_secret(&host, &wrapped),
            BoundSecretState::Matched(value) if value.as_str() == "secret-value"
        ));

        let mut moved = host.clone();
        moved.hostname = "203.0.113.10".into();
        assert!(matches!(
            inspect_bound_secret(&moved, &wrapped),
            BoundSecretState::Retired
        ));

        assert!(matches!(
            inspect_bound_secret(&host, "legacy-raw-secret"),
            BoundSecretState::Legacy(value) if value.as_str() == "legacy-raw-secret"
        ));
        assert!(matches!(
            inspect_bound_secret(&host, "sshys-bound-secret-v1:not-json"),
            BoundSecretState::Retired
        ));
    }
}
