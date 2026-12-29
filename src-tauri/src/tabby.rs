use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::model::{
    AuthMethod, HostEntry, ImportHostStatus, ImportMode, ImportPreview, ImportPreviewItem,
    ImportResult, VaultData,
};
use crate::ssh_config::{expand_tilde, sanitize_line, sanitize_token, AppliedSecretCleanup};
use crate::sync::{
    build_http_client, fetch_gitee_gist_json, fetch_gitee_raw_text, parse_gitee_gist_id,
    GiteeGistFile, MAX_SYNC_PAYLOAD_BYTES,
};
use crate::vault;

const DEFAULT_TABBY_GROUP: &str = "Tabby 导入";
const TABBY_CONFIG_CANDIDATES: &[&str] = &["config.yaml", "config.yml", "config.json"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabbyImportSummary {
    pub source: String,
    pub file_name: String,
    pub imported: usize,
    pub skipped_existing: usize,
    pub skipped_non_ssh: usize,
    pub skipped_templates: usize,
    pub skipped_invalid: usize,
    pub with_password: usize,
    pub with_key: usize,
    pub with_jump_host: usize,
    pub missing_password: usize,
    pub groups_mapped: usize,
    pub has_vault: bool,
    pub has_auth_file: bool,
}

pub fn default_tabby_config_path() -> AppResult<PathBuf> {
    let base = dirs::config_dir().ok_or_else(|| AppError::Message("无法定位用户配置目录".into()))?;
    Ok(base.join("tabby").join("config.yaml"))
}

struct ParsedProfile {
    tabby_id: Option<String>,
    host: HostEntry,
    password: Option<Zeroizing<String>>,
    jump_ref: Option<String>,
    matched_existing: Option<(String, String, String)>, // (id, name, group)
    mapped_group: bool,
}

struct ParsedTabbyItem {
    host: HostEntry,
    password: Option<Zeroizing<String>>,
    matched_existing: Option<(String, String, String)>,
    mapped_group: bool,
}

struct ParsedTabbyBatch {
    items: Vec<ParsedTabbyItem>,
    existing_host_count: usize,
    skipped_non_ssh: usize,
    skipped_templates: usize,
    skipped_invalid: usize,
    skipped_dup_in_source: usize,
    has_vault: bool,
    has_auth_file: bool,
}

fn value_as_nonempty_str(v: Option<&Value>) -> Option<String> {
    let raw = match v? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn value_as_bool(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn is_valid_host_or_user(raw: &str, reject_leading_dash: bool) -> bool {
    if raw.is_empty() {
        return false;
    }
    if reject_leading_dash && raw.starts_with('-') {
        return false;
    }
    !raw.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '*' | '?' | '"' | '\'' | '\u{2028}' | '\u{2029}')
    })
}

fn value_as_port(v: Option<&Value>) -> u16 {
    match v {
        Some(Value::Number(n)) => n
            .as_u64()
            .filter(|&p| (1..=65535).contains(&p))
            .map(|p| p as u16)
            .unwrap_or(22),
        Some(Value::String(s)) => s
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(22),
        _ => 22,
    }
}

fn looks_like_opaque_id(s: &str) -> bool {
    s.len() >= 24 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn clean_private_key_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = if let Some(rest) = trimmed.strip_prefix("file://") {
        let rest_no_host = rest
            .strip_prefix("localhost/")
            .map(|r| format!("/{r}"))
            .unwrap_or_else(|| rest.to_string());
        let decoded = percent_decode_path(&rest_no_host);
        // Handle file:///C:/... on Windows
        let bytes = decoded.as_bytes();
        if bytes.len() >= 4
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
            && (bytes[3] == b'/' || bytes[3] == b'\\')
        {
            decoded[1..].to_string()
        } else {
            decoded
        }
    } else {
        trimmed.to_string()
    };
    let expanded = sanitize_line(&expand_tilde(&stripped));
    let final_path = expanded.trim();
    if final_path.is_empty() {
        None
    } else {
        Some(final_path.to_string())
    }
}

fn extract_first_private_key(options: &serde_yaml_ng::Mapping) -> Option<String> {
    match options.get(Value::String("privateKeys".into())) {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|item| item.as_str())
            .find_map(clean_private_key_path),
        Some(Value::String(s)) => clean_private_key_path(s),
        _ => options
            .get(Value::String("privateKey".into()))
            .and_then(Value::as_str)
            .and_then(clean_private_key_path),
    }
}

fn unique_name(base: &str, hostname: &str, port: u16, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let with_host = format!("{base} ({hostname})");
    if used.insert(with_host.clone()) {
        return with_host;
    }
    let with_port = format!("{base} ({hostname}:{port})");
    if used.insert(with_port.clone()) {
        return with_port;
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base} ({hostname}:{port} #{n})");
        if used.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}

fn parse_tabby_batch(
    yaml_text: &str,
    existing_hosts: &[HostEntry],
    has_auth_file: bool,
) -> AppResult<ParsedTabbyBatch> {
    if yaml_text.len() > MAX_SYNC_PAYLOAD_BYTES {
        return Err(AppError::Message("Tabby 配置文件超出大小上限 (32 MB)".into()));
    }
    let root: Value = serde_yaml_ng::from_str(yaml_text)
        .map_err(|e| AppError::Message(format!("解析 Tabby 配置失败（不是有效的 YAML/JSON）: {e}")))?;

    if let Some(s) = root.as_str() {
        if s.trim_start().starts_with("U2FsdGVkX") {
            return Err(AppError::Message(
                "检测到该 Tabby 配置已使用插件密码加密（CryptoJS），请先在 Tabby 中关闭加密或导出明文 config.yaml 后再导入".into(),
            ));
        }
    }

    let root_map = root
        .as_mapping()
        .ok_or_else(|| AppError::Message("Tabby 配置根节点必须是对象格式".into()))?;

    let has_vault = root_map
        .get(Value::String("vault".into()))
        .map(|v| {
            !v.is_null()
                && match v {
                    Value::Mapping(m) => !m.is_empty(),
                    Value::String(s) => !s.trim().is_empty(),
                    _ => true,
                }
        })
        .unwrap_or(false);

    // Map Tabby group id -> group display name
    let mut group_map: HashMap<String, String> = HashMap::new();
    if let Some(Value::Sequence(groups)) = root_map.get(Value::String("groups".into())) {
        for g in groups {
            let Some(gm) = g.as_mapping() else { continue };
            let Some(id) = value_as_nonempty_str(gm.get(Value::String("id".into()))) else {
                continue;
            };
            let Some(name) = value_as_nonempty_str(gm.get(Value::String("name".into()))) else {
                continue;
            };
            let safe_name = sanitize_line(&name);
            if !safe_name.is_empty() {
                group_map.insert(id, safe_name);
            }
        }
    }

    let profiles = root_map
        .get(Value::String("profiles".into()))
        .and_then(Value::as_sequence)
        .ok_or_else(|| AppError::Message("未在配置中找到 profiles 列表，请确认是 Tabby 配置文件".into()))?;

    let now = Utc::now();
    let mut skipped_non_ssh = 0usize;
    let mut skipped_templates = 0usize;
    let mut skipped_invalid = 0usize;
    let mut skipped_dup_in_source = 0usize;

    // Index existing active hosts for conflict detection and jumpHost resolution
    let mut used_names: HashSet<String> = HashSet::new();
    let mut existing_by_name_and_addr: HashMap<(String, String, u16, String), (String, String, String)> =
        HashMap::new();
    let mut existing_by_addr_with_prefix: HashMap<(String, u16, String), Vec<(String, String, String)>> =
        HashMap::new();
    let mut existing_host_count = 0usize;
    for h in existing_hosts.iter().filter(|h| !h.deleted) {
        existing_host_count += 1;
        used_names.insert(h.name.clone());
        let addr_key = (h.hostname.to_ascii_lowercase(), h.port, h.username.clone());
        let info = (h.id.clone(), h.name.clone(), h.group.clone());
        existing_by_name_and_addr.insert(
            (h.name.clone(), addr_key.0.clone(), addr_key.1, addr_key.2.clone()),
            info.clone(),
        );
        existing_by_addr_with_prefix
            .entry(addr_key)
            .or_default()
            .push(info);
    }

    // Pass 1: extract SSH profiles, match existing hosts, and assign unique names for new hosts
    let mut parsed: Vec<ParsedProfile> = Vec::new();
    let mut tabby_id_to_name: HashMap<String, String> = HashMap::new();
    let mut seen_in_batch: HashMap<(String, String, u16, String), String> = HashMap::new();

    for item in profiles {
        let Some(pm) = item.as_mapping() else {
            skipped_invalid += 1;
            continue;
        };
        let ptype = value_as_nonempty_str(pm.get(Value::String("type".into())))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if ptype != "ssh" {
            skipped_non_ssh += 1;
            continue;
        }
        if value_as_bool(pm.get(Value::String("isTemplate".into()))) {
            skipped_templates += 1;
            continue;
        }
        let Some(options) = pm
            .get(Value::String("options".into()))
            .and_then(Value::as_mapping)
        else {
            skipped_invalid += 1;
            continue;
        };

        let raw_host = match value_as_nonempty_str(options.get(Value::String("host".into()))) {
            Some(h) => h,
            None => {
                skipped_invalid += 1;
                continue;
            }
        };
        if !is_valid_host_or_user(&raw_host, true) {
            skipped_invalid += 1;
            continue;
        }
        let hostname = sanitize_token(&raw_host, true);

        let username = match value_as_nonempty_str(options.get(Value::String("user".into()))) {
            Some(u) => {
                if !is_valid_host_or_user(&u, false) {
                    skipped_invalid += 1;
                    continue;
                }
                sanitize_token(&u, false)
            }
            None => "root".to_string(),
        };
        let port = value_as_port(options.get(Value::String("port".into())));

        let raw_name = value_as_nonempty_str(pm.get(Value::String("name".into())))
            .map(|n| sanitize_line(&n))
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("{username}@{hostname}"));
        let base_name = raw_name.trim().to_string();

        let (group, mapped_group) = match value_as_nonempty_str(pm.get(Value::String("group".into()))) {
            Some(gid) => {
                if let Some(mapped) = group_map.get(&gid) {
                    (mapped.clone(), true)
                } else if looks_like_opaque_id(&gid) {
                    (DEFAULT_TABBY_GROUP.to_string(), false)
                } else {
                    let clean = sanitize_line(&gid);
                    if clean.is_empty() {
                        (DEFAULT_TABBY_GROUP.to_string(), false)
                    } else {
                        (clean, false)
                    }
                }
            }
            None => (DEFAULT_TABBY_GROUP.to_string(), false),
        };

        let key_path = extract_first_private_key(options);
        let auth_raw = value_as_nonempty_str(options.get(Value::String("auth".into())))
            .map(|s| s.to_ascii_lowercase());
        let auth_method = match auth_raw.as_deref() {
            Some("publickey") | Some("public-key") | Some("key") | Some("agent") => AuthMethod::Key,
            Some("password") | Some("keyboard-interactive") => AuthMethod::Password,
            _ if key_path.is_some() => AuthMethod::Key,
            _ => AuthMethod::Password,
        };

        let password = if auth_method == AuthMethod::Password {
            match options.get(Value::String("password".into())) {
                Some(Value::String(pw)) if !pw.is_empty() => Some(Zeroizing::new(pw.clone())),
                _ => None,
            }
        } else {
            None
        };
        let jump_ref = value_as_nonempty_str(options.get(Value::String("jumpHost".into())));
        let tabby_id = value_as_nonempty_str(pm.get(Value::String("id".into())));

        // Deduplicate identical items inside the same import batch
        let addr_key = (hostname.to_ascii_lowercase(), port, username.clone());
        let batch_key = (base_name.clone(), addr_key.0.clone(), addr_key.1, addr_key.2.clone());
        if let Some(batch_name) = seen_in_batch.get(&batch_key).cloned() {
            if let Some(id) = tabby_id {
                tabby_id_to_name.insert(id, batch_name);
            }
            skipped_dup_in_source += 1;
            continue;
        }

        let disambig_host = format!("{base_name} ({hostname})");
        let disambig_port = format!("{base_name} ({hostname}:{port})");
        let matched_existing = existing_by_name_and_addr
            .get(&batch_key)
            .or_else(|| {
                existing_by_name_and_addr.get(&(
                    disambig_host.clone(),
                    addr_key.0.clone(),
                    addr_key.1,
                    addr_key.2.clone(),
                ))
            })
            .or_else(|| {
                existing_by_name_and_addr.get(&(
                    disambig_port.clone(),
                    addr_key.0.clone(),
                    addr_key.1,
                    addr_key.2.clone(),
                ))
            })
            .or_else(|| {
                existing_by_addr_with_prefix
                    .get(&addr_key)
                    .and_then(|infos| {
                        infos.iter().find(|(_, n, _)| {
                            n == &base_name
                                || n.starts_with(&format!("{base_name} ({hostname}:{port} #"))
                        })
                    })
            })
            .cloned();

        let final_name = if let Some((_, ref existing_name, _)) = matched_existing {
            existing_name.clone()
        } else {
            unique_name(&base_name, &hostname, port, &mut used_names)
        };
        seen_in_batch.insert(batch_key, final_name.clone());
        if let Some(ref id) = tabby_id {
            tabby_id_to_name.insert(id.clone(), final_name.clone());
        }

        let mut host = HostEntry::new(final_name, group, hostname, port, username, auth_method);
        host.key_path = key_path;
        host.tags = vec!["tabby".to_string()];
        host.updated_at = now;

        parsed.push(ParsedProfile {
            tabby_id,
            host,
            password,
            jump_ref,
            matched_existing,
            mapped_group,
        });
    }

    // Pass 2: resolve Tabby jumpHost profile IDs / names to sshys host aliases
    let mut items = Vec::with_capacity(parsed.len());
    for mut p in parsed {
        let _ = p.tabby_id;
        if let Some(jref) = p.jump_ref {
            let resolved = tabby_id_to_name.get(&jref).cloned().or_else(|| {
                let clean = sanitize_line(&jref);
                if used_names.contains(&clean) {
                    Some(clean)
                } else {
                    None
                }
            });
            if let Some(jump_name) = resolved {
                if jump_name != p.host.name {
                    p.host.proxy_jump = Some(jump_name);
                }
            }
        }
        items.push(ParsedTabbyItem {
            host: p.host,
            password: p.password,
            matched_existing: p.matched_existing,
            mapped_group: p.mapped_group,
        });
    }

    Ok(ParsedTabbyBatch {
        items,
        existing_host_count,
        skipped_non_ssh,
        skipped_templates,
        skipped_invalid,
        skipped_dup_in_source,
        has_vault,
        has_auth_file,
    })
}

pub fn preview_tabby_yaml(
    preview_id: String,
    source_type: &str,
    yaml_text: &str,
    existing_hosts: &[HostEntry],
    source: &str,
    file_name: &str,
    has_auth_file: bool,
) -> AppResult<ImportPreview> {
    let batch = parse_tabby_batch(yaml_text, existing_hosts, has_auth_file)?;
    let mut groups_set = BTreeSet::new();
    let mut preview_items = Vec::with_capacity(batch.items.len());
    let mut new_count = 0usize;
    let mut conflict_count = 0usize;
    let mut with_password = 0usize;
    let mut with_key = 0usize;
    let mut with_jump_host = 0usize;
    let mut missing_password = 0usize;

    for item in &batch.items {
        groups_set.insert(item.host.group.clone());
        if item.host.proxy_jump.is_some() {
            with_jump_host += 1;
        }
        if item.host.auth_method == AuthMethod::Key {
            with_key += 1;
        } else if item.password.is_some() {
            with_password += 1;
        } else {
            missing_password += 1;
        }
        let status = if item.matched_existing.is_some() {
            conflict_count += 1;
            ImportHostStatus::Conflict
        } else {
            new_count += 1;
            ImportHostStatus::New
        };
        preview_items.push(ImportPreviewItem {
            name: item.host.name.clone(),
            group: item.host.group.clone(),
            hostname: item.host.hostname.clone(),
            port: item.host.port,
            username: item.host.username.clone(),
            auth_method: item.host.auth_method.clone(),
            key_path: item.host.key_path.clone(),
            proxy_jump: item.host.proxy_jump.clone(),
            has_plaintext_password: item.password.is_some(),
            status,
            existing_host_name: item.matched_existing.as_ref().map(|(_, n, _)| n.clone()),
            existing_group: item.matched_existing.as_ref().map(|(_, _, g)| g.clone()),
        });
    }

    Ok(ImportPreview {
        preview_id,
        source_type: source_type.to_string(),
        source: source.to_string(),
        file_name: file_name.to_string(),
        existing_host_count: batch.existing_host_count,
        total_parsed: batch.items.len(),
        new_count,
        conflict_count,
        skipped_non_ssh: batch.skipped_non_ssh,
        skipped_templates: batch.skipped_templates,
        skipped_invalid: batch.skipped_invalid,
        skipped_dup_in_source: batch.skipped_dup_in_source,
        with_password,
        with_key,
        with_jump_host,
        missing_password,
        groups: groups_set.into_iter().collect(),
        has_vault: batch.has_vault,
        has_auth_file: batch.has_auth_file,
        items: preview_items,
    })
}

pub struct TabbySecretRollback {
    entries: Vec<(String, Option<Zeroizing<String>>)>,
}

impl TabbySecretRollback {
    pub fn rollback(self) {
        for (id, prev) in self.entries.into_iter().rev() {
            let _ = vault::restore_host_secret(
                &id,
                vault::HostSecretKind::Password,
                prev.as_deref().map(String::as_str),
            );
        }
    }
}

/// Apply Tabby YAML into `vault_data` according to `mode`.
/// Returns `(result, rollback_guard, deferred_secret_cleanup)`. Call `rollback_guard.rollback()` if
/// `vault::save_vault` fails; otherwise scrub `deferred_secret_cleanup` after `save_vault` succeeds.
pub fn apply_tabby_import(
    yaml_text: &str,
    source: &str,
    file_name: &str,
    has_auth_file: bool,
    mode: ImportMode,
    vault_data: &mut VaultData,
) -> AppResult<(ImportResult, TabbySecretRollback, AppliedSecretCleanup)> {
    let parse_existing: &[HostEntry] = if mode == ImportMode::Replace {
        &[]
    } else {
        &vault_data.hosts
    };
    let batch = parse_tabby_batch(yaml_text, parse_existing, has_auth_file)?;
    if mode == ImportMode::Replace && batch.items.is_empty() {
        return Err(AppError::Message(
            "未解析到任何有效 SSH 主机，已取消替换以避免清空现有主机".into(),
        ));
    }

    let now = Utc::now();
    let mut imported = 0usize;
    let mut updated = 0usize;
    let mut skipped_existing = 0usize;
    let mut removed_existing = 0usize;
    let mut with_password = 0usize;
    let mut with_key = 0usize;
    let mut with_jump_host = 0usize;
    let mut missing_password = 0usize;
    let mut groups_set = HashSet::new();

    let mut rollback = TabbySecretRollback {
        entries: Vec::new(),
    };
    let mut cleanup = AppliedSecretCleanup {
        delete_all_secrets: Vec::new(),
        delete_passwords: Vec::new(),
        delete_passphrases: Vec::new(),
    };

    // Determine password writes first and apply them with full rollback before mutating vault_data.
    let mut planned_writes: Vec<(String, HostEntry, Zeroizing<String>, bool)> = Vec::new();
    for item in &batch.items {
        let Some(ref pw) = item.password else { continue };
        match (mode, &item.matched_existing) {
            (ImportMode::Append, Some(_)) => {}
            (ImportMode::Overwrite, Some((existing_id, _, _))) => {
                let mut bound_host = item.host.clone();
                bound_host.id = existing_id.clone();
                planned_writes.push((existing_id.clone(), bound_host, pw.clone(), true));
            }
            _ => {
                planned_writes.push((
                    item.host.id.clone(),
                    item.host.clone(),
                    pw.clone(),
                    false,
                ));
            }
        }
    }

    for (host_id, bound_host, pw, may_have_prev) in planned_writes {
        let prev = if may_have_prev {
            match vault::snapshot_host_secret(&host_id, vault::HostSecretKind::Password) {
                Ok(prev) => prev,
                Err(e) => {
                    rollback.rollback();
                    return Err(e);
                }
            }
        } else {
            None
        };
        if let Err(e) = vault::set_host_password(&bound_host, &pw) {
            rollback.rollback();
            return Err(e);
        }
        rollback.entries.push((host_id, prev));
    }

    if mode == ImportMode::Replace {
        for existing in vault_data.hosts.iter_mut().filter(|h| !h.deleted) {
            existing.deleted = true;
            existing.updated_at = now;
            cleanup.delete_all_secrets.push(existing.id.clone());
            removed_existing += 1;
        }
    }

    for item in batch.items {
        match (mode, item.matched_existing) {
            (ImportMode::Append, Some(_)) => {
                skipped_existing += 1;
            }
            (ImportMode::Overwrite, Some((existing_id, _, _))) => {
                if let Some(target) = vault_data
                    .hosts
                    .iter_mut()
                    .find(|h| h.id == existing_id && !h.deleted)
                {
                    let identity_changed = !target.same_connection_identity(&item.host);
                    if identity_changed {
                        cleanup.delete_passphrases.push(target.id.clone());
                        if item.password.is_none() {
                            cleanup.delete_passwords.push(target.id.clone());
                        }
                    }
                    target.group = item.host.group.clone();
                    target.hostname = item.host.hostname;
                    target.port = item.host.port;
                    target.username = item.host.username;
                    target.auth_method = item.host.auth_method.clone();
                    target.key_path = item.host.key_path;
                    target.proxy_jump = item.host.proxy_jump.clone();
                    if !target.tags.iter().any(|t| t == "tabby") {
                        target.tags.push("tabby".to_string());
                    }
                    target.updated_at = now;

                    if item.mapped_group {
                        groups_set.insert(target.group.clone());
                    }
                    if target.proxy_jump.is_some() {
                        with_jump_host += 1;
                    }
                    if target.auth_method == AuthMethod::Key {
                        with_key += 1;
                    } else if item.password.is_some() {
                        with_password += 1;
                    } else if vault::get_host_password(target).is_none() {
                        missing_password += 1;
                    }
                    updated += 1;
                }
            }
            _ => {
                if item.mapped_group {
                    groups_set.insert(item.host.group.clone());
                }
                if item.host.proxy_jump.is_some() {
                    with_jump_host += 1;
                }
                if item.host.auth_method == AuthMethod::Key {
                    with_key += 1;
                } else if item.password.is_some() {
                    with_password += 1;
                } else {
                    missing_password += 1;
                }
                vault_data.hosts.push(item.host);
                imported += 1;
            }
        }
    }

    if imported > 0 || updated > 0 || removed_existing > 0 {
        vault_data.updated_at = now;
    }

    let result = ImportResult {
        source: source.to_string(),
        file_name: file_name.to_string(),
        mode,
        imported,
        updated,
        skipped_existing,
        removed_existing,
        skipped_non_ssh: batch.skipped_non_ssh,
        skipped_templates: batch.skipped_templates,
        skipped_invalid: batch.skipped_invalid,
        skipped_dup_in_source: batch.skipped_dup_in_source,
        with_password,
        with_key,
        with_jump_host,
        missing_password,
        groups_mapped: groups_set.len(),
        has_vault: batch.has_vault,
        has_auth_file: batch.has_auth_file,
    };

    Ok((result, rollback, cleanup))
}

fn result_to_legacy_summary(r: &ImportResult) -> TabbyImportSummary {
    TabbyImportSummary {
        source: r.source.clone(),
        file_name: r.file_name.clone(),
        imported: r.imported,
        skipped_existing: r.skipped_existing + r.skipped_dup_in_source,
        skipped_non_ssh: r.skipped_non_ssh,
        skipped_templates: r.skipped_templates,
        skipped_invalid: r.skipped_invalid,
        with_password: r.with_password,
        with_key: r.with_key,
        with_jump_host: r.with_jump_host,
        missing_password: r.missing_password,
        groups_mapped: r.groups_mapped,
        has_vault: r.has_vault,
        has_auth_file: r.has_auth_file,
    }
}

pub struct LoadedTabbyLocal {
    pub source: String,
    pub file_name: String,
    pub yaml_text: Zeroizing<String>,
}

pub fn read_tabby_local(path: Option<String>) -> AppResult<LoadedTabbyLocal> {
    let cfg_path = match path.filter(|s| !s.trim().is_empty()) {
        Some(p) => PathBuf::from(expand_tilde(p.trim())),
        None => default_tabby_config_path()?,
    };
    if !cfg_path.exists() {
        return Err(AppError::Message(format!(
            "Tabby 配置文件不存在: {}",
            cfg_path.display()
        )));
    }
    let meta = fs::metadata(&cfg_path)?;
    if meta.len() as usize > MAX_SYNC_PAYLOAD_BYTES {
        return Err(AppError::Message("Tabby 配置文件超出大小上限 (32 MB)".into()));
    }
    let content = Zeroizing::new(fs::read_to_string(&cfg_path)?);
    let file_name = cfg_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config.yaml")
        .to_string();
    Ok(LoadedTabbyLocal {
        source: cfg_path.display().to_string(),
        file_name,
        yaml_text: content,
    })
}

/// Read-only import from a local Tabby `config.yaml` file (Append mode).
pub fn import_tabby_local(
    path: Option<String>,
    vault_data: &mut VaultData,
) -> AppResult<TabbyImportSummary> {
    let loaded = read_tabby_local(path)?;
    let (result, _, _) = apply_tabby_import(
        &loaded.yaml_text,
        &loaded.source,
        &loaded.file_name,
        false,
        ImportMode::Append,
        vault_data,
    )?;
    Ok(result_to_legacy_summary(&result))
}

fn pick_tabby_gist_file(files: &HashMap<String, GiteeGistFile>) -> Option<(String, &GiteeGistFile)> {
    // Priority order covers both native config.yaml and tabby-sync-config's config.json (YAML body).
    for candidate in TABBY_CONFIG_CANDIDATES {
        if let Some((name, file)) = files
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(candidate))
        {
            let has_inline = file
                .content
                .as_deref()
                .map(|c| !c.trim().is_empty())
                .unwrap_or(false);
            let has_raw = file
                .raw_url
                .as_deref()
                .map(|u| !u.trim().is_empty())
                .unwrap_or(false);
            if has_inline || has_raw {
                return Some((name.clone(), file));
            }
        }
    }

    files
        .iter()
        .find(|(name, file)| {
            if name.eq_ignore_ascii_case("ssh.auth.json") {
                return false;
            }
            let content = file.content.as_deref().unwrap_or("");
            content.starts_with("profiles:")
                || content.contains("\nprofiles:")
                || content.contains("\"profiles\"")
        })
        .map(|(name, file)| (name.clone(), file))
}

fn auth_file_is_nonempty(files: &HashMap<String, GiteeGistFile>) -> bool {
    let Some((_, file)) = files
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("ssh.auth.json"))
    else {
        return false;
    };
    match file.content.as_deref().map(str::trim) {
        Some("") | Some("[]") | Some("{}") | None => false,
        Some(_) => true,
    }
}

pub struct FetchedTabbyGitee {
    pub source: String,
    pub file_name: String,
    pub yaml_text: Zeroizing<String>,
    pub has_auth_file: bool,
}

/// Strictly read-only network fetch from a Gitee code snippet (Gist). Never modifies the remote snippet.
pub async fn fetch_tabby_from_gitee(
    gist_url_or_id: &str,
    token: Option<&str>,
) -> AppResult<FetchedTabbyGitee> {
    let gist_id = parse_gitee_gist_id(gist_url_or_id)?;
    let clean_token = token.map(str::trim).filter(|s| !s.is_empty());
    let client = build_http_client()?;

    let gist = fetch_gitee_gist_json(&client, &gist_id, clean_token)
        .await?
        .ok_or_else(|| {
            AppError::Message("未找到该 Gitee 代码片段 (HTTP 404)，请检查链接或 ID 是否正确".into())
        })?;

    let (chosen_name, file) = pick_tabby_gist_file(&gist.files).ok_or_else(|| {
        AppError::Message(
            "该 Gitee 代码片段中未找到 Tabby 配置文件（支持 config.yaml / config.yml / config.json）".into(),
        )
    })?;

    let yaml_text = if file.truncated == Some(true)
        || file
            .content
            .as_deref()
            .map(|c| c.trim().is_empty())
            .unwrap_or(true)
    {
        let raw_url = file
            .raw_url
            .as_deref()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| AppError::Message("Gitee 代码片段内容为空".into()))?;
        Zeroizing::new(
            fetch_gitee_raw_text(&client, raw_url, clean_token, MAX_SYNC_PAYLOAD_BYTES).await?,
        )
    } else {
        Zeroizing::new(file.content.clone().unwrap_or_default())
    };

    Ok(FetchedTabbyGitee {
        source: format!("Gitee 代码片段 ({gist_id})"),
        file_name: chosen_name,
        yaml_text,
        has_auth_file: auth_file_is_nonempty(&gist.files),
    })
}

pub fn import_fetched_tabby(
    fetched: &FetchedTabbyGitee,
    vault_data: &mut VaultData,
) -> AppResult<TabbyImportSummary> {
    let (result, _, _) = apply_tabby_import(
        &fetched.yaml_text,
        &fetched.source,
        &fetched.file_name,
        fetched.has_auth_file,
        ImportMode::Append,
        vault_data,
    )?;
    Ok(result_to_legacy_summary(&result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_tabby_yaml(
        yaml_text: &str,
        existing_hosts: &[HostEntry],
        source: &str,
        file_name: &str,
        has_auth_file: bool,
    ) -> AppResult<(Vec<(HostEntry, Option<String>)>, TabbyImportSummary)> {
        let preview = preview_tabby_yaml(
            "test-preview".into(),
            "tabby_local",
            yaml_text,
            existing_hosts,
            source,
            file_name,
            has_auth_file,
        )?;
        let batch = parse_tabby_batch(yaml_text, existing_hosts, has_auth_file)?;
        let mut results = Vec::new();
        let mut skipped_existing = 0usize;
        let mut with_password = 0usize;
        let mut with_key = 0usize;
        let mut with_jump_host = 0usize;
        let mut missing_password = 0usize;
        let mut mapped_groups = HashSet::new();
        for item in batch.items {
            if item.matched_existing.is_some() {
                skipped_existing += 1;
                continue;
            }
            if item.mapped_group {
                mapped_groups.insert(item.host.group.clone());
            }
            if item.host.proxy_jump.is_some() {
                with_jump_host += 1;
            }
            if item.host.auth_method == AuthMethod::Key {
                with_key += 1;
            } else if item.password.is_some() {
                with_password += 1;
            } else {
                missing_password += 1;
            }
            results.push((item.host, item.password.map(|p| p.to_string())));
        }
        let summary = TabbyImportSummary {
            source: preview.source,
            file_name: preview.file_name,
            imported: results.len(),
            skipped_existing: skipped_existing + batch.skipped_dup_in_source,
            skipped_non_ssh: batch.skipped_non_ssh,
            skipped_templates: batch.skipped_templates,
            skipped_invalid: batch.skipped_invalid,
            with_password,
            with_key,
            with_jump_host,
            missing_password,
            groups_mapped: mapped_groups.len(),
            has_vault: batch.has_vault,
            has_auth_file: batch.has_auth_file,
        };
        Ok((results, summary))
    }

    #[test]
    fn imports_real_world_tabby_yaml_with_groups_missing_user_keys_and_jump_host() {
        let sample = r#"
version: 8
groups:
  - id: grp-prod
    name: 生产环境
  - id: grp-db
    name: 数据库
profiles:
  - type: ssh
    name: bastion
    group: grp-prod
    id: ssh:custom:bastion:1
    options:
      host: 198.51.100.1
      auth: publicKey
      privateKeys:
        - file:///Users/alice/my%20keys/id_ed25519
      forwardedPorts: []
      scripts: []
      input: {}
  - type: ssh
    name: app-01
    group: grp-prod
    id: ssh:custom:app01:2
    options:
      host: 10.0.1.10
      auth: password
      jumpHost: ssh:custom:bastion:1
  - type: ssh
    name: db-01
    group: 550e8400-e29b-41d4-a716-446655440000
    id: ssh:custom:db01:3
    options:
      host: 10.0.2.20
      user: postgres
      port: 2222
      password: demo-plaintext-pass
  - type: ssh
    name: ssh-template
    isTemplate: true
    id: ssh:template
    options:
      host: example.com
  - type: local
    name: Zsh
    id: local:zsh
    options:
      command: /bin/zsh
"#;

        let (results, summary) =
            parse_tabby_yaml(sample, &[], "test", "config.json", false).unwrap();

        assert_eq!(summary.imported, 3);
        assert_eq!(summary.skipped_templates, 1);
        assert_eq!(summary.skipped_non_ssh, 1);
        assert_eq!(summary.with_key, 1);
        assert_eq!(summary.with_password, 1);
        assert_eq!(summary.missing_password, 1);
        assert_eq!(summary.with_jump_host, 1);
        assert_eq!(summary.groups_mapped, 1);

        let (bastion, bastion_pw) = &results[0];
        assert_eq!(bastion.name, "bastion");
        assert_eq!(bastion.group, "生产环境");
        assert_eq!(bastion.username, "root");
        assert_eq!(bastion.port, 22);
        assert_eq!(bastion.auth_method, AuthMethod::Key);
        assert_eq!(bastion.key_path.as_deref(), Some("/Users/alice/my keys/id_ed25519"));
        assert!(bastion_pw.is_none());

        let (app, app_pw) = &results[1];
        assert_eq!(app.name, "app-01");
        assert_eq!(app.group, "生产环境");
        assert_eq!(app.username, "root");
        assert_eq!(app.auth_method, AuthMethod::Password);
        assert_eq!(app.proxy_jump.as_deref(), Some("bastion"));
        assert!(app_pw.is_none());

        let (db, db_pw) = &results[2];
        assert_eq!(db.name, "db-01");
        assert_eq!(db.group, DEFAULT_TABBY_GROUP);
        assert_eq!(db.username, "postgres");
        assert_eq!(db.port, 2222);
        assert_eq!(db_pw.as_deref(), Some("demo-plaintext-pass"));
    }

    #[test]
    fn reimport_is_idempotent_and_disambiguates_same_name_different_hosts() {
        let yaml = r#"
profiles:
  - type: ssh
    name: web
    id: id-1
    options:
      host: 10.0.0.1
      user: root
  - type: ssh
    name: web
    id: id-2
    options:
      host: 10.0.0.2
      user: root
"#;
        let (first, s1) = parse_tabby_yaml(yaml, &[], "test", "config.yaml", false).unwrap();
        assert_eq!(s1.imported, 2);
        assert_eq!(first[0].0.name, "web");
        assert_eq!(first[1].0.name, "web (10.0.0.2)");

        let existing: Vec<HostEntry> = first.into_iter().map(|(h, _)| h).collect();
        let (second, s2) = parse_tabby_yaml(yaml, &existing, "test", "config.yaml", false).unwrap();
        assert_eq!(s2.imported, 0);
        assert_eq!(s2.skipped_existing, 2);
        assert!(second.is_empty());
    }

    #[test]
    fn picks_config_json_over_empty_gistfile_and_auth_file() {
        let mut files = HashMap::new();
        files.insert(
            "gistfile1.txt".into(),
            GiteeGistFile {
                content: Some(" ".into()),
                raw_url: None,
                truncated: None,
            },
        );
        files.insert(
            "ssh.auth.json".into(),
            GiteeGistFile {
                content: Some("[]".into()),
                raw_url: None,
                truncated: None,
            },
        );
        files.insert(
            "config.json".into(),
            GiteeGistFile {
                content: Some("version: 8\nprofiles: []\n".into()),
                raw_url: None,
                truncated: None,
            },
        );
        let (name, _) = pick_tabby_gist_file(&files).unwrap();
        assert_eq!(name, "config.json");
        assert!(!auth_file_is_nonempty(&files));
    }

    #[test]
    fn cleans_file_uris_and_windows_drive_paths() {
        assert_eq!(
            clean_private_key_path("file:///Users/alice/id_rsa").as_deref(),
            Some("/Users/alice/id_rsa")
        );
        assert_eq!(
            clean_private_key_path("file:///C:/Users/alice/id%20rsa").as_deref(),
            Some("C:/Users/alice/id rsa")
        );
        assert_eq!(
            clean_private_key_path("file://localhost/Users/alice/id_ed25519").as_deref(),
            Some("/Users/alice/id_ed25519")
        );
    }

    #[test]
    fn rejects_invalid_host_user_dedups_batch_and_detects_encrypted_config() {
        let yaml = r#"
profiles:
  - type: ssh
    name: bad-host
    options:
      host: "10.0.0.1\nProxyCommand id"
  - type: ssh
    name: dash-host
    options:
      host: "-oProxyCommand=id"
  - type: ssh
    name: bad-user
    options:
      host: 10.0.0.5
      user: "root evil"
  - type: ssh
    name: dup
    id: id-a
    options:
      host: 10.0.0.9
      user: root
  - type: ssh
    name: dup
    id: id-b
    options:
      host: 10.0.0.9
      user: root
  - type: ssh
    name: child
    options:
      host: 10.0.0.10
      jumpHost: id-b
"#;
        let (res, summary) = parse_tabby_yaml(yaml, &[], "test", "config.yaml", false).unwrap();
        assert_eq!(summary.skipped_invalid, 3);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(summary.imported, 2);
        assert_eq!(res[1].0.proxy_jump.as_deref(), Some("dup"));

        let err = parse_tabby_yaml("U2FsdGVkX1+abc==", &[], "test", "config.json", false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("CryptoJS"));
    }

    #[test]
    fn tabby_overwrite_and_replace_modes_behave_cleanly() {
        let mut existing = HostEntry::new(
            "web".into(),
            "旧组".into(),
            "10.0.0.1".into(),
            22,
            "root".into(),
            AuthMethod::Key,
        );
        existing.key_path = Some("/old/key".into());
        existing.tags = vec!["prod".into()];
        let existing_id = existing.id.clone();

        let other = HostEntry::new(
            "keep-me".into(),
            "其他".into(),
            "10.0.0.99".into(),
            22,
            "root".into(),
            AuthMethod::Key,
        );

        let yaml = r#"
groups:
  - id: g1
    name: 新组
profiles:
  - type: ssh
    name: web
    group: g1
    id: id-web
    options:
      host: 10.0.0.1
      user: root
      auth: publicKey
      privateKeys:
        - /new/key
  - type: ssh
    name: api
    group: g1
    id: id-api
    options:
      host: 10.0.0.2
      user: deploy
      auth: publicKey
      jumpHost: id-web
"#;

        let preview = preview_tabby_yaml(
            "p".into(),
            "tabby_local",
            yaml,
            &[existing.clone(), other.clone()],
            "test",
            "config.yaml",
            false,
        )
        .unwrap();
        assert_eq!(preview.new_count, 1);
        assert_eq!(preview.conflict_count, 1);
        assert_eq!(preview.existing_host_count, 2);

        let mut v_over = VaultData {
            version: 1,
            hosts: vec![existing.clone(), other.clone()],
            snippets: vec![],
            secrets: None,
            updated_at: Utc::now(),
        };
        let (r_over, _, _) =
            apply_tabby_import(yaml, "test", "config.yaml", false, ImportMode::Overwrite, &mut v_over)
                .unwrap();
        assert_eq!(r_over.imported, 1);
        assert_eq!(r_over.updated, 1);
        let updated_web = v_over.hosts.iter().find(|h| h.id == existing_id).unwrap();
        assert_eq!(updated_web.group, "新组");
        assert_eq!(updated_web.key_path.as_deref(), Some("/new/key"));
        assert!(updated_web.tags.contains(&"prod".to_string()));
        assert!(updated_web.tags.contains(&"tabby".to_string()));
        let api = v_over.hosts.iter().find(|h| h.name == "api").unwrap();
        assert_eq!(api.proxy_jump.as_deref(), Some("web"));

        let mut v_rep = VaultData {
            version: 1,
            hosts: vec![existing, other],
            snippets: vec![],
            secrets: None,
            updated_at: Utc::now(),
        };
        let (r_rep, _, cleanup_rep) =
            apply_tabby_import(yaml, "test", "config.yaml", false, ImportMode::Replace, &mut v_rep)
                .unwrap();
        assert_eq!(r_rep.imported, 2);
        assert_eq!(r_rep.removed_existing, 2);
        assert_eq!(cleanup_rep.delete_all_secrets.len(), 2);
        assert_eq!(v_rep.hosts.iter().filter(|h| !h.deleted).count(), 2);
    }
}
