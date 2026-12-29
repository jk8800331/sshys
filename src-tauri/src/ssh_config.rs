use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::model::{
    AuthMethod, HostEntry, ImportHostStatus, ImportMode, ImportPreview, ImportPreviewItem,
    ImportResult, VaultData,
};

pub fn default_ssh_config_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("无法定位用户主目录".into()))?;
    Ok(home.join(".ssh").join("config"))
}

pub struct ParsedSshConfig {
    pub source: String,
    pub file_name: String,
    pub entries: Vec<HostEntry>,
    pub skipped_templates: usize,
    pub skipped_invalid: usize,
    pub skipped_dup_in_source: usize,
}

/// Parse hosts from `~/.ssh/config` (and direct `Include` files) without mutating the vault.
pub fn parse_ssh_config(path: Option<String>) -> AppResult<ParsedSshConfig> {
    let cfg_path = match path.filter(|s| !s.trim().is_empty()) {
        Some(p) => PathBuf::from(expand_tilde(p.trim())),
        None => default_ssh_config_path()?,
    };
    if !cfg_path.exists() {
        return Err(AppError::Message(format!("配置文件不存在: {}", cfg_path.display())));
    }

    let mut visited = HashSet::new();
    let mut files = Vec::new();
    let cfg_canon = cfg_path.canonicalize().ok();
    let allowed_root = cfg_canon
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf);
    if let Some(ref canon) = cfg_canon {
        visited.insert(canon.clone());
    }
    files.push(cfg_path.clone());
    if let Ok(root_text) = fs::read_to_string(&cfg_path) {
        let base_dir = cfg_path.parent().unwrap_or_else(|| Path::new("."));
        let is_within_root = |cand: &Path| -> bool {
            allowed_root
                .as_deref()
                .map(|root| cand.starts_with(root))
                .unwrap_or(false)
        };
        for line in root_text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed
                .strip_prefix("Include ")
                .or_else(|| trimmed.strip_prefix("include "))
            {
                let expanded = expand_tilde(rest.trim());
                let pattern = if Path::new(&expanded).is_absolute() {
                    PathBuf::from(expanded)
                } else {
                    base_dir.join(expanded)
                };
                if let Some(parent) = pattern.parent() {
                    if pattern.file_name().and_then(|s| s.to_str()) == Some("*") && parent.is_dir() {
                        if let Ok(entries) = fs::read_dir(parent) {
                            for e in entries.flatten() {
                                let p = e.path();
                                if p.is_file() {
                                    if let Ok(c) = p.canonicalize() {
                                        if is_within_root(&c) && visited.insert(c) {
                                            files.push(p);
                                        }
                                    }
                                }
                            }
                        }
                    } else if pattern.is_file() {
                        if let Ok(c) = pattern.canonicalize() {
                            if is_within_root(&c) && visited.insert(c) {
                                files.push(pattern);
                            }
                        }
                    }
                }
            }
        }
    }

    let now = Utc::now();
    let mut entries = Vec::new();
    let mut seen_names = HashSet::new();
    let mut skipped_templates = 0usize;
    let mut skipped_invalid = 0usize;
    let mut skipped_dup_in_source = 0usize;

    let flush = |cur: Option<HostEntry>,
                 entries: &mut Vec<HostEntry>,
                 seen: &mut HashSet<String>,
                 skipped_templates: &mut usize,
                 skipped_invalid: &mut usize,
                 skipped_dup: &mut usize| {
        let Some(h) = cur else { return };
        if h.name.contains('*') || h.name.contains('?') {
            *skipped_templates += 1;
            return;
        }
        if h.name.is_empty() || h.hostname.is_empty() || h.name.starts_with('-') {
            *skipped_invalid += 1;
            return;
        }
        if !seen.insert(h.name.clone()) {
            *skipped_dup += 1;
            return;
        }
        entries.push(h);
    };

    for file in files {
        let Ok(content) = fs::read_to_string(&file) else { continue };
        let default_group = sanitize_line(
            file.file_name()
                .and_then(|s| s.to_str())
                .filter(|s| *s != "config")
                .unwrap_or("导入"),
        );

        let mut pending_desc = String::new();
        let mut pending_group = String::new();
        let mut pending_theme: Option<String> = None;
        let mut pending_tags: Vec<String> = Vec::new();
        let mut current: Option<HostEntry> = None;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(d) = trimmed.strip_prefix("# desc:") {
                pending_desc = sanitize_line(d.trim());
                continue;
            }
            if let Some(g) = trimmed.strip_prefix("# group:") {
                pending_group = sanitize_line(g.trim());
                continue;
            }
            if let Some(th) = trimmed.strip_prefix("# theme:") {
                let val = sanitize_line(th.trim());
                if !val.is_empty() {
                    pending_theme = Some(val);
                }
                continue;
            }
            if let Some(t) = trimmed.strip_prefix("# tags:") {
                pending_tags = t
                    .split(',')
                    .map(|s| sanitize_line(s.trim()))
                    .filter(|s| !s.is_empty())
                    .collect();
                continue;
            }
            if trimmed.starts_with('#') {
                continue;
            }

            let mut parts = trimmed.splitn(2, |c: char| c.is_whitespace() || c == '=');
            let key = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let val = parts.next().unwrap_or("").trim().trim_start_matches('=').trim();

            if key == "host" {
                flush(
                    current.take(),
                    &mut entries,
                    &mut seen_names,
                    &mut skipped_templates,
                    &mut skipped_invalid,
                    &mut skipped_dup_in_source,
                );
                let first_alias = sanitize_line(val.split_whitespace().next().unwrap_or(""));
                let mut h = HostEntry::new(
                    first_alias,
                    if pending_group.is_empty() {
                        default_group.clone()
                    } else {
                        std::mem::take(&mut pending_group)
                    },
                    String::new(),
                    22,
                    "root".to_string(),
                    AuthMethod::Key,
                );
                h.description = std::mem::take(&mut pending_desc);
                h.terminal_theme = pending_theme.take();
                h.tags = std::mem::take(&mut pending_tags);
                h.updated_at = now;
                current = Some(h);
                continue;
            }

            if let Some(h) = current.as_mut() {
                match key.as_str() {
                    "hostname" => h.hostname = sanitize_token(val, false),
                    "user" => h.username = sanitize_token(val, false),
                    "port" => {
                        if let Ok(p) = val.parse::<u16>() {
                            if p > 0 {
                                h.port = p;
                            }
                        }
                    }
                    "identityfile" => {
                        let cleaned = sanitize_line(val);
                        if !cleaned.is_empty() {
                            h.key_path = Some(expand_tilde(&cleaned));
                            h.auth_method = AuthMethod::Key;
                        }
                    }
                    "proxyjump" => {
                        let cleaned = sanitize_token(val, true);
                        if !cleaned.is_empty() {
                            h.proxy_jump = Some(cleaned);
                        }
                    }
                    _ => {}
                }
            }
        }
        flush(
            current.take(),
            &mut entries,
            &mut seen_names,
            &mut skipped_templates,
            &mut skipped_invalid,
            &mut skipped_dup_in_source,
        );
    }

    let file_name = cfg_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("config")
        .to_string();

    Ok(ParsedSshConfig {
        source: cfg_path.display().to_string(),
        file_name,
        entries,
        skipped_templates,
        skipped_invalid,
        skipped_dup_in_source,
    })
}

pub fn build_ssh_preview(
    preview_id: String,
    parsed: &ParsedSshConfig,
    existing_hosts: &[HostEntry],
) -> ImportPreview {
    let existing_active: HashMap<&str, &HostEntry> = existing_hosts
        .iter()
        .filter(|h| !h.deleted)
        .map(|h| (h.name.as_str(), h))
        .collect();

    let mut items = Vec::with_capacity(parsed.entries.len());
    let mut groups_set = BTreeSet::new();
    let mut new_count = 0usize;
    let mut conflict_count = 0usize;
    let mut with_jump_host = 0usize;

    for h in &parsed.entries {
        groups_set.insert(h.group.clone());
        if h.proxy_jump.is_some() {
            with_jump_host += 1;
        }
        let existing = existing_active.get(h.name.as_str()).copied();
        let status = if existing.is_some() {
            conflict_count += 1;
            ImportHostStatus::Conflict
        } else {
            new_count += 1;
            ImportHostStatus::New
        };
        items.push(ImportPreviewItem {
            name: h.name.clone(),
            group: h.group.clone(),
            hostname: h.hostname.clone(),
            port: h.port,
            username: h.username.clone(),
            auth_method: h.auth_method.clone(),
            key_path: h.key_path.clone(),
            proxy_jump: h.proxy_jump.clone(),
            has_plaintext_password: false,
            status,
            existing_host_name: existing.map(|e| e.name.clone()),
            existing_group: existing.map(|e| e.group.clone()),
        });
    }

    ImportPreview {
        preview_id,
        source_type: "ssh_config".to_string(),
        source: parsed.source.clone(),
        file_name: parsed.file_name.clone(),
        existing_host_count: existing_active.len(),
        total_parsed: parsed.entries.len(),
        new_count,
        conflict_count,
        skipped_non_ssh: 0,
        skipped_templates: parsed.skipped_templates,
        skipped_invalid: parsed.skipped_invalid,
        skipped_dup_in_source: parsed.skipped_dup_in_source,
        with_password: 0,
        with_key: parsed.entries.len(),
        with_jump_host,
        missing_password: 0,
        groups: groups_set.into_iter().collect(),
        has_vault: false,
        has_auth_file: false,
        items,
    }
}

pub struct AppliedSecretCleanup {
    pub delete_all_secrets: Vec<String>,
    pub delete_passwords: Vec<String>,
    pub delete_passphrases: Vec<String>,
}

/// Apply parsed SSH config entries into `vault` according to `mode`.
/// Returns secret IDs that should be scrubbed AFTER `vault.json` is saved.
pub fn apply_ssh_import(
    parsed: &ParsedSshConfig,
    mode: ImportMode,
    vault: &mut VaultData,
) -> AppResult<(ImportResult, AppliedSecretCleanup)> {
    let now = Utc::now();
    let mut imported = 0usize;
    let mut updated = 0usize;
    let mut skipped_existing = 0usize;
    let mut removed_existing = 0usize;
    let mut with_jump_host = 0usize;
    let mut groups_set = HashSet::new();
    let mut cleanup = AppliedSecretCleanup {
        delete_all_secrets: Vec::new(),
        delete_passwords: Vec::new(),
        delete_passphrases: Vec::new(),
    };

    match mode {
        ImportMode::Append => {
            let existing_names: HashSet<String> = vault
                .hosts
                .iter()
                .filter(|h| !h.deleted)
                .map(|h| h.name.clone())
                .collect();
            for h in &parsed.entries {
                if existing_names.contains(&h.name) {
                    skipped_existing += 1;
                    continue;
                }
                let mut cloned = h.clone();
                cloned.id = Uuid::new_v4().to_string();
                cloned.updated_at = now;
                groups_set.insert(cloned.group.clone());
                if cloned.proxy_jump.is_some() {
                    with_jump_host += 1;
                }
                vault.hosts.push(cloned);
                imported += 1;
            }
        }
        ImportMode::Overwrite => {
            let mut idx_by_name: HashMap<String, usize> = vault
                .hosts
                .iter()
                .enumerate()
                .filter(|(_, h)| !h.deleted)
                .map(|(i, h)| (h.name.clone(), i))
                .collect();
            for h in &parsed.entries {
                if let Some(&idx) = idx_by_name.get(&h.name) {
                    let target = &mut vault.hosts[idx];
                    if !target.same_connection_identity(h) {
                        cleanup.delete_all_secrets.push(target.id.clone());
                    }
                    target.group = h.group.clone();
                    target.hostname = h.hostname.clone();
                    target.port = h.port;
                    target.username = h.username.clone();
                    target.auth_method = h.auth_method.clone();
                    target.key_path = h.key_path.clone();
                    target.proxy_jump = h.proxy_jump.clone();
                    if !h.tags.is_empty() {
                        target.tags = h.tags.clone();
                    }
                    if !h.description.is_empty() {
                        target.description = h.description.clone();
                    }
                    if h.terminal_theme.is_some() {
                        target.terminal_theme = h.terminal_theme.clone();
                    }
                    target.updated_at = now;
                    groups_set.insert(target.group.clone());
                    if target.proxy_jump.is_some() {
                        with_jump_host += 1;
                    }
                    updated += 1;
                } else {
                    let mut cloned = h.clone();
                    cloned.id = Uuid::new_v4().to_string();
                    cloned.updated_at = now;
                    let name = cloned.name.clone();
                    groups_set.insert(cloned.group.clone());
                    if cloned.proxy_jump.is_some() {
                        with_jump_host += 1;
                    }
                    idx_by_name.insert(name, vault.hosts.len());
                    vault.hosts.push(cloned);
                    imported += 1;
                }
            }
        }
        ImportMode::Replace => {
            if parsed.entries.is_empty() {
                return Err(AppError::Message(
                    "未解析到任何有效主机，已取消替换以避免清空现有主机".into(),
                ));
            }
            for existing in vault.hosts.iter_mut().filter(|h| !h.deleted) {
                existing.deleted = true;
                existing.updated_at = now;
                cleanup.delete_all_secrets.push(existing.id.clone());
                removed_existing += 1;
            }
            for h in &parsed.entries {
                let mut cloned = h.clone();
                cloned.id = Uuid::new_v4().to_string();
                cloned.updated_at = now;
                groups_set.insert(cloned.group.clone());
                if cloned.proxy_jump.is_some() {
                    with_jump_host += 1;
                }
                vault.hosts.push(cloned);
                imported += 1;
            }
        }
    }

    if imported > 0 || updated > 0 || removed_existing > 0 {
        vault.updated_at = now;
    }

    let result = ImportResult {
        source: parsed.source.clone(),
        file_name: parsed.file_name.clone(),
        mode,
        imported,
        updated,
        skipped_existing,
        removed_existing,
        skipped_non_ssh: 0,
        skipped_templates: parsed.skipped_templates,
        skipped_invalid: parsed.skipped_invalid,
        skipped_dup_in_source: parsed.skipped_dup_in_source,
        with_password: 0,
        with_key: imported + updated,
        with_jump_host,
        missing_password: 0,
        groups_mapped: groups_set.len(),
        has_vault: false,
        has_auth_file: false,
    };

    Ok((result, cleanup))
}

/// Import hosts from `~/.ssh/config` (and direct `Include` files) in Append mode.
pub fn import_ssh_config(path: Option<String>, vault: &mut VaultData) -> AppResult<usize> {
    let parsed = parse_ssh_config(path)?;
    let (result, _) = apply_ssh_import(&parsed, ImportMode::Append, vault)?;
    Ok(result.imported)
}

pub(crate) fn is_bad_control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

pub(crate) fn sanitize_line(val: &str) -> String {
    val.chars().filter(|&c| !is_bad_control(c)).collect()
}

pub(crate) fn sanitize_token(val: &str, strip_leading_dash: bool) -> String {
    let cleaned: String = val
        .chars()
        .filter(|&c| {
            !is_bad_control(c)
                && !c.is_whitespace()
                && !matches!(c, '*' | '?' | '"' | '\'')
        })
        .collect();
    if strip_leading_dash {
        cleaned.trim_start_matches('-').to_string()
    } else {
        cleaned
    }
}

fn format_identity_path(val: &str) -> String {
    let cleaned: String = val.chars().filter(|&c| !is_bad_control(c) && c != '"').collect();
    if cleaned.chars().any(char::is_whitespace) {
        format!("\"{cleaned}\"")
    } else {
        cleaned
    }
}

pub fn export_ssh_config_text(vault: &VaultData) -> String {
    let mut out = String::from("# Generated by sshys\n\n");
    for h in vault.hosts.iter().filter(|h| !h.deleted) {
        let host_alias = sanitize_token(&h.name, true);
        let host_addr = sanitize_token(&h.hostname, true);
        let user = sanitize_token(&h.username, false);
        if host_alias.is_empty() || host_addr.is_empty() || user.is_empty() {
            continue;
        }
        if !h.group.is_empty() {
            out.push_str(&format!("# group: {}\n", sanitize_line(&h.group)));
        }
        if !h.tags.is_empty() {
            let tags: Vec<String> = h.tags.iter().map(|t| sanitize_line(t)).collect();
            out.push_str(&format!("# tags: {}\n", tags.join(", ")));
        }
        if !h.description.is_empty() {
            out.push_str(&format!("# desc: {}\n", sanitize_line(&h.description)));
        }
        if let Some(th) = &h.terminal_theme {
            if !th.is_empty() {
                out.push_str(&format!("# theme: {}\n", sanitize_line(th)));
            }
        }
        let port = if h.port == 0 { 22 } else { h.port };
        out.push_str(&format!("Host {host_alias}\n"));
        out.push_str(&format!("    HostName {host_addr}\n"));
        out.push_str(&format!("    User {user}\n"));
        out.push_str(&format!("    Port {port}\n"));
        if let Some(k) = &h.key_path {
            let formatted = format_identity_path(k);
            if !formatted.is_empty() {
                out.push_str(&format!("    IdentityFile {formatted}\n"));
            }
        }
        if let Some(pj) = &h.proxy_jump {
            let safe_pj = sanitize_token(pj, true);
            if !safe_pj.is_empty() {
                out.push_str(&format!("    ProxyJump {safe_pj}\n"));
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_strips_control_chars_preventing_directive_injection() {
        let mut vault = VaultData::default();
        let mut h = HostEntry::new(
            "safe\nProxyCommand whoami".into(),
            "prod".into(),
            "10.0.0.1\r\nMatch all".into(),
            22,
            "deploy".into(),
            AuthMethod::Key,
        );
        h.description = "desc\nInjected\u{2028}Match".into();
        vault.hosts.push(h);
        let text = export_ssh_config_text(&vault);
        assert!(!text.contains("\nProxyCommand "));
        assert!(!text.contains("\nMatch "));
        assert!(!text.contains("\nInjected"));
        assert!(!text.contains('\u{2028}'));
    }

    #[test]
    fn export_neutralizes_wildcards_whitespace_and_leading_dash() {
        let mut vault = VaultData::default();
        let mut h = HostEntry::new(
            "-prod *".into(),
            "prod".into(),
            "10.0.0.1 ?".into(),
            0,
            "deploy user".into(),
            AuthMethod::Key,
        );
        h.proxy_jump = Some("-oProxyCommand=id".into());
        h.key_path = Some("/Users/alice/my key/id_ed25519".into());
        vault.hosts.push(h);
        let text = export_ssh_config_text(&vault);
        assert!(text.contains("Host prod\n"));
        assert!(text.contains("HostName 10.0.0.1\n"));
        assert!(text.contains("Port 22\n"));
        assert!(text.contains("ProxyJump oProxyCommand=id\n"));
        assert!(text.contains("IdentityFile \"/Users/alice/my key/id_ed25519\"\n"));
    }

    #[test]
    fn ssh_import_modes_append_overwrite_and_replace() {
        let mut existing = HostEntry::new(
            "web-1".into(),
            "旧组".into(),
            "10.0.0.1".into(),
            22,
            "root".into(),
            AuthMethod::Password,
        );
        existing.terminal_theme = Some("dracula".into());
        let old_id = existing.id.clone();
        let keep = HostEntry::new(
            "old-only".into(),
            "旧组".into(),
            "10.0.0.9".into(),
            22,
            "root".into(),
            AuthMethod::Key,
        );
        let parsed = ParsedSshConfig {
            source: "/tmp/config".into(),
            file_name: "config".into(),
            entries: vec![
                HostEntry::new("web-1".into(), "新组".into(), "10.0.0.2".into(), 2222, "deploy".into(), AuthMethod::Key),
                HostEntry::new("api-1".into(), "新组".into(), "10.0.0.3".into(), 22, "deploy".into(), AuthMethod::Key),
            ],
            skipped_templates: 1,
            skipped_invalid: 0,
            skipped_dup_in_source: 0,
        };

        // Preview
        let preview = build_ssh_preview("p1".into(), &parsed, &[existing.clone(), keep.clone()]);
        assert_eq!(preview.new_count, 1);
        assert_eq!(preview.conflict_count, 1);
        assert_eq!(preview.existing_host_count, 2);

        // Append
        let mut v_append = VaultData { version: 1, hosts: vec![existing.clone(), keep.clone()], snippets: vec![], secrets: None, updated_at: Utc::now() };
        let (r_append, _) = apply_ssh_import(&parsed, ImportMode::Append, &mut v_append).unwrap();
        assert_eq!(r_append.imported, 1);
        assert_eq!(r_append.skipped_existing, 1);
        assert_eq!(v_append.hosts.iter().find(|h| h.id == old_id).unwrap().hostname, "10.0.0.1");

        // Overwrite
        let mut v_over = VaultData { version: 1, hosts: vec![existing.clone(), keep.clone()], snippets: vec![], secrets: None, updated_at: Utc::now() };
        let (r_over, cleanup_over) = apply_ssh_import(&parsed, ImportMode::Overwrite, &mut v_over).unwrap();
        assert_eq!(r_over.imported, 1);
        assert_eq!(r_over.updated, 1);
        let updated_web = v_over.hosts.iter().find(|h| h.id == old_id).unwrap();
        assert_eq!(updated_web.hostname, "10.0.0.2");
        assert_eq!(updated_web.port, 2222);
        assert_eq!(updated_web.group, "新组");
        assert_eq!(updated_web.terminal_theme.as_deref(), Some("dracula"));
        assert_eq!(cleanup_over.delete_passwords, vec![old_id.clone()]);

        // Replace
        let mut v_rep = VaultData { version: 1, hosts: vec![existing, keep], snippets: vec![], secrets: None, updated_at: Utc::now() };
        let (r_rep, cleanup_rep) = apply_ssh_import(&parsed, ImportMode::Replace, &mut v_rep).unwrap();
        assert_eq!(r_rep.imported, 2);
        assert_eq!(r_rep.removed_existing, 2);
        assert_eq!(cleanup_rep.delete_all_secrets.len(), 2);
        assert_eq!(v_rep.hosts.iter().filter(|h| !h.deleted).count(), 2);
        assert_eq!(v_rep.hosts.iter().filter(|h| h.deleted).count(), 2);

        // Replace safety guard on empty parsed config
        let empty = ParsedSshConfig {
            source: "/tmp/empty".into(),
            file_name: "empty".into(),
            entries: vec![],
            skipped_templates: 0,
            skipped_invalid: 0,
            skipped_dup_in_source: 0,
        };
        assert!(apply_ssh_import(&empty, ImportMode::Replace, &mut v_rep).is_err());
    }
}

pub fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest).to_string_lossy().to_string();
        }
    }
    path.to_string()
}
