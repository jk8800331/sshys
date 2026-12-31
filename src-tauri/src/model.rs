use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    Password,
    Key,
}

impl Default for AuthMethod {
    fn default() -> Self {
        Self::Password
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEntry {
    pub id: String,
    pub name: String,
    pub group: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub auth_method: AuthMethod,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub proxy_jump: Option<String>,
    #[serde(default)]
    pub terminal_theme: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub description: String,
    /// When syncing secrets is enabled, password is stored inside the E2EE vault payload.
    /// When returned to the UI, we mask it and expose `hasPassword`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_secret_ref: Option<String>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted: bool,
}

impl HostEntry {
    pub fn new(
        name: String,
        group: String,
        hostname: String,
        port: u16,
        username: String,
        auth_method: AuthMethod,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            group,
            hostname,
            port,
            username,
            auth_method,
            key_path: None,
            proxy_jump: None,
            terminal_theme: None,
            tags: Vec::new(),
            description: String::new(),
            encrypted_secret_ref: None,
            updated_at: Utc::now(),
            deleted: false,
        }
    }

    /// Fields that determine which server/account a stored credential may be
    /// used for. Display-only fields (name, group, tags, description, theme)
    /// are intentionally excluded.
    pub fn same_connection_identity(&self, other: &HostEntry) -> bool {
        let self_jump = self
            .proxy_jump
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let other_jump = other
            .proxy_jump
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        self.hostname.trim().eq_ignore_ascii_case(other.hostname.trim())
            && self.port == other.port
            && self.username == other.username
            && self.auth_method == other.auth_method
            && self.effective_key_path() == other.effective_key_path()
            && self_jump == other_jump
    }

    /// The key path used for authentication. Password-auth hosts have no key
    /// identity, and key-auth hosts without an explicit path use the same
    /// default as `authenticate`.
    pub fn effective_key_path(&self) -> Option<&str> {
        match &self.auth_method {
            AuthMethod::Key => Some(
                self.key_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("~/.ssh/id_ed25519"),
            ),
            AuthMethod::Password => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostView {
    pub id: String,
    pub name: String,
    pub group: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: Option<String>,
    pub proxy_jump: Option<String>,
    pub terminal_theme: Option<String>,
    pub tags: Vec<String>,
    pub description: String,
    pub has_password: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostUpsertInput {
    pub id: Option<String>,
    pub name: String,
    pub group: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: Option<String>,
    pub proxy_jump: Option<String>,
    #[serde(default)]
    pub terminal_theme: Option<String>,
    pub tags: Vec<String>,
    pub description: String,
    /// Optional plaintext password submitted from form; persisted in OS keyring (and E2EE vault if enabled).
    pub password: Option<String>,
    /// Optional private key passphrase submitted from form.
    pub key_passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostTestInput {
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: Option<String>,
    pub proxy_jump: Option<String>,
    pub password: Option<String>,
    pub key_passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestConnectionResult {
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub description: String,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PortForwardType {
    Local,
    Remote,
    Socks5,
}

impl Default for PortForwardType {
    fn default() -> Self {
        Self::Local
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortForwardRule {
    pub id: String,
    pub name: String,
    pub host_id: String,
    #[serde(default)]
    pub forward_type: PortForwardType,
    pub local_port: u16,
    #[serde(default)]
    pub remote_host: String,
    #[serde(default)]
    pub remote_port: u16,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortForwardStatus {
    pub rule_id: String,
    pub host_id: String,
    pub running: bool,
    pub active_conns: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSecrets {
    /// host_id -> password or key passphrase
    #[serde(default)]
    pub passwords: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub passphrases: std::collections::HashMap<String, String>,
}

impl Drop for VaultSecrets {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        for v in self.passwords.values_mut() {
            v.zeroize();
        }
        for v in self.passphrases.values_mut() {
            v.zeroize();
        }
    }
}

/// Logical vault content (plaintext in memory, encrypted on sync).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultData {
    pub version: u32,
    pub hosts: Vec<HostEntry>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub port_forwards: Vec<PortForwardRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<VaultSecrets>,
    pub updated_at: DateTime<Utc>,
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            version: 1,
            hosts: Vec::new(),
            snippets: vec![
                Snippet {
                    id: "default-disk".to_string(),
                    name: "查看磁盘占用".to_string(),
                    command: "df -h".to_string(),
                    description: "检查所有挂载点剩余空间".to_string(),
                    updated_at: Utc::now(),
                    deleted: false,
                },
                Snippet {
                    id: "default-mem".to_string(),
                    name: "查看内存与负载".to_string(),
                    command: "uptime && free -h".to_string(),
                    description: "快速巡检负载和内存".to_string(),
                    updated_at: Utc::now(),
                    deleted: false,
                },
                Snippet {
                    id: "default-docker".to_string(),
                    name: "Docker 容器列表".to_string(),
                    command: "docker ps --format 'table {{.Names}}\\t{{.Status}}\\t{{.Ports}}'".to_string(),
                    description: "查看正在运行的容器".to_string(),
                    updated_at: Utc::now(),
                    deleted: false,
                },
            ],
            secrets: None,
            port_forwards: Vec::new(),
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SyncProviderConfig {
    None,
    Local {
        folder_path: String,
    },
    WebDav {
        url: String,
        username: String,
        password: String,
        remote_file: String,
    },
    GitHub {
        owner: String,
        repo: String,
        branch: String,
        path: String,
        token: String,
    },
    Gitee {
        gist_id: String,
        file_name: String,
        token: String,
    },
}

impl Default for SyncProviderConfig {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSettings {
    pub provider: SyncProviderConfig,
    pub sync_secrets: bool,
    #[serde(default)]
    pub save_master_password: bool,
    /// Never persisted to sync.json; only used for masked/new secret transport with the UI.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub master_password: String,
    pub last_synced_at: Option<DateTime<Utc>>,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            provider: SyncProviderConfig::None,
            sync_secrets: true,
            save_master_password: false,
            master_password: String::new(),
            last_synced_at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncAction {
    Merge,
    Upload,
    DownloadMerge,
    DownloadOverwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub pulled: bool,
    pub pushed: bool,
    pub hosts_total: usize,
    pub merged_hosts: usize,
    pub synced_at: DateTime<Utc>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchHostResult {
    pub host_id: String,
    pub host_name: String,
    pub hostname: String,
    pub ok: bool,
    pub exit_code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    pub host_id: String,
    pub host_name: String,
    pub hostname: String,
    pub online: bool,
    pub latency_ms: Option<u64>,
    pub cpu_percent: Option<f32>,
    pub mem_used_mb: Option<u64>,
    pub mem_total_mb: Option<u64>,
    pub mem_percent: Option<f32>,
    pub disk_used: Option<String>,
    pub disk_total: Option<String>,
    pub disk_percent: Option<f32>,
    pub load_avg: Option<String>,
    pub uptime: Option<String>,
    pub error: Option<String>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<u64>,
    pub permissions: Option<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    Append,
    Overwrite,
    Replace,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImportHostStatus {
    New,
    Conflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewItem {
    pub name: String,
    pub group: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: Option<String>,
    pub proxy_jump: Option<String>,
    pub has_plaintext_password: bool,
    pub status: ImportHostStatus,
    pub existing_host_name: Option<String>,
    pub existing_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub preview_id: String,
    pub source_type: String,
    pub source: String,
    pub file_name: String,
    pub existing_host_count: usize,
    pub total_parsed: usize,
    pub new_count: usize,
    pub conflict_count: usize,
    pub skipped_non_ssh: usize,
    pub skipped_templates: usize,
    pub skipped_invalid: usize,
    pub skipped_dup_in_source: usize,
    pub with_password: usize,
    pub with_key: usize,
    pub with_jump_host: usize,
    pub missing_password: usize,
    pub groups: Vec<String>,
    pub has_vault: bool,
    pub has_auth_file: bool,
    pub items: Vec<ImportPreviewItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub source: String,
    pub file_name: String,
    pub mode: ImportMode,
    pub imported: usize,
    pub updated: usize,
    pub skipped_existing: usize,
    pub removed_existing: usize,
    pub skipped_non_ssh: usize,
    pub skipped_templates: usize,
    pub skipped_invalid: usize,
    pub skipped_dup_in_source: usize,
    pub with_password: usize,
    pub with_key: usize,
    pub with_jump_host: usize,
    pub missing_password: usize,
    pub groups_mapped: usize,
    pub has_vault: bool,
    pub has_auth_file: bool,
}
