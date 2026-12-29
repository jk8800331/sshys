use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use reqwest::{header, redirect::Policy, Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::model::SyncProviderConfig;
use crate::vault;

pub(crate) const MAX_SYNC_PAYLOAD_BYTES: usize = 32 * 1024 * 1024;
pub const DEFAULT_GITEE_SYNC_FILE: &str = "sshys-vault.enc";
const TABBY_PROTECTED_FILES: &[&str] = &["config.json", "config.yaml", "config.yml", "ssh.auth.json"];
const TABBY_GUARD_ERR: &str = "检测到该 Gitee 片段包含 Tabby 配置文件，为避免破坏原配置已拒绝读写。请留空 Gist ID 让 sshys 自动新建独立私密片段。";

pub(crate) fn build_http_client() -> AppResult<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(Policy::none())
        .build()?)
}

pub(crate) async fn read_response_limited(mut resp: Response, limit: usize) -> AppResult<Vec<u8>> {
    if let Some(len) = resp.content_length() {
        if len as usize > limit {
            return Err(AppError::Sync(format!(
                "远端响应超出大小上限 ({limit} 字节)"
            )));
        }
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > limit {
            return Err(AppError::Sync(format!(
                "远端响应超出大小上限 ({limit} 字节)"
            )));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub fn normalize_webdav_url(raw: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw.trim()).map_err(|e| AppError::Sync(format!("WebDAV URL 无效: {e}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::Sync(
            "WebDAV URL 不能包含嵌入账号或密码，请使用下方账号/密码输入框".into(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(AppError::Sync("WebDAV URL 不能包含查询参数 (?) 或锚点 (#)".into()));
    }
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" => {
            let host = parsed.host_str().unwrap_or("");
            if host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host == "::1" {
                Ok(parsed)
            } else {
                Err(AppError::Sync(
                    "为防止密码明文传输，WebDAV 必须使用 https://（仅本机 localhost 允许 http://）".into(),
                ))
            }
        }
        s => Err(AppError::Sync(format!("不支持的协议: {s}"))),
    }
}

fn sanitize_segment(seg: &str, label: &str) -> AppResult<String> {
    let trimmed = seg.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('%')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(AppError::Sync(format!("{label} 包含非法字符")));
    }
    Ok(trimmed.to_string())
}

fn validate_github_path(raw: &str) -> AppResult<Vec<String>> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return Ok(vec!["sshys-vault.enc".to_string()]);
    }
    if trimmed.contains('\\') || trimmed.contains('?') || trimmed.contains('#') || trimmed.contains('%') {
        return Err(AppError::Sync("GitHub 文件路径包含非法字符".into()));
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        parts.push(sanitize_segment(seg, "GitHub 文件路径")?);
    }
    Ok(parts)
}

fn build_webdav_file_url(raw_base: &str, remote_file: &str) -> AppResult<Url> {
    let mut base = normalize_webdav_url(raw_base)?;
    let file_name = if remote_file.trim().is_empty() {
        "sshys-vault.enc".to_string()
    } else {
        sanitize_segment(remote_file.trim().trim_start_matches('/'), "远端文件名")?
    };
    {
        let mut segs = base
            .path_segments_mut()
            .map_err(|_| AppError::Sync("WebDAV URL 不支持路径拼接".into()))?;
        segs.pop_if_empty();
        segs.push(&file_name);
    }
    Ok(base)
}

fn build_github_api_url(owner: &str, repo: &str, path_segments: &[String]) -> AppResult<Url> {
    let mut url = Url::parse("https://api.github.com")
        .map_err(|e| AppError::Sync(format!("GitHub API URL 无效: {e}")))?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| AppError::Sync("GitHub API URL 不支持路径拼接".into()))?;
        segs.push("repos");
        segs.push(owner);
        segs.push(repo);
        segs.push("contents");
        for part in path_segments {
            segs.push(part);
        }
    }
    Ok(url)
}

fn build_github_repo_url(owner: &str, repo: &str) -> AppResult<Url> {
    let mut url = Url::parse("https://api.github.com")
        .map_err(|e| AppError::Sync(format!("GitHub API URL 无效: {e}")))?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| AppError::Sync("GitHub API URL 不支持路径拼接".into()))?;
        segs.push("repos");
        segs.push(owner);
        segs.push(repo);
    }
    Ok(url)
}

pub fn parse_gitee_gist_id(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Sync("Gitee 代码片段链接或 ID 不能为空".into()));
    }
    let candidate = if trimmed.contains("://") {
        let parsed = Url::parse(trimmed)
            .map_err(|e| AppError::Sync(format!("Gitee 代码片段链接无效: {e}")))?;
        if parsed.scheme() != "https" {
            return Err(AppError::Sync("Gitee 链接必须使用 https://".into()));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AppError::Sync("Gitee 链接不能包含嵌入账号或密码".into()));
        }
        let host = parsed.host_str().unwrap_or("");
        if !host.eq_ignore_ascii_case("gitee.com") {
            return Err(AppError::Sync("仅支持 gitee.com 的代码片段链接".into()));
        }
        let segs: Vec<&str> = parsed
            .path_segments()
            .map(|it| it.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        // Supports /codes/{id}, /user/codes/{id}, /user/gists/{id}, /api/v5/gists/{id}
        if segs.len() >= 2 && segs[0] == "codes" {
            segs[1].to_string()
        } else if segs.len() >= 3 && (segs[1] == "codes" || segs[1] == "gists") {
            segs[2].to_string()
        } else if segs.len() >= 4 && segs[0] == "api" && segs[1] == "v5" && segs[2] == "gists" {
            segs[3].to_string()
        } else {
            return Err(AppError::Sync(
                "无法从链接解析 Gitee 代码片段 ID（示例：https://gitee.com/user/codes/xxxxxxxx）".into(),
            ));
        }
    } else {
        trimmed.to_string()
    };

    if candidate.is_empty()
        || candidate.len() > 128
        || !candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::Sync("Gitee 代码片段 ID 格式无效".into()));
    }
    Ok(candidate)
}

pub fn validate_gitee_sync_filename(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let name = if trimmed.is_empty() {
        DEFAULT_GITEE_SYNC_FILE.to_string()
    } else {
        sanitize_segment(trimmed.trim_start_matches('/'), "Gitee 文件名")?
    };
    if TABBY_PROTECTED_FILES
        .iter()
        .any(|p| name.eq_ignore_ascii_case(p))
    {
        return Err(AppError::Sync(
            "为避免与 Tabby 配置文件冲突，同步文件名不能使用 config.json / config.yaml / config.yml / ssh.auth.json".into(),
        ));
    }
    Ok(name)
}

fn build_gitee_gist_url(gist_id: &str) -> AppResult<Url> {
    let mut url = Url::parse("https://gitee.com/api/v5/gists")
        .map_err(|e| AppError::Sync(format!("Gitee API URL 无效: {e}")))?;
    if !gist_id.is_empty() {
        url.path_segments_mut()
            .map_err(|_| AppError::Sync("Gitee API URL 不支持路径拼接".into()))?
            .push(gist_id);
    }
    Ok(url)
}

pub fn validate_provider_config(cfg: &SyncProviderConfig) -> AppResult<()> {
    match cfg {
        SyncProviderConfig::None => Ok(()),
        SyncProviderConfig::Local { folder_path } => {
            if folder_path.trim().is_empty() {
                return Err(AppError::Sync("请选择本地同步文件夹".into()));
            }
            Ok(())
        }
        SyncProviderConfig::WebDav { url, remote_file, .. } => {
            let _ = build_webdav_file_url(url, remote_file)?;
            Ok(())
        }
        SyncProviderConfig::GitHub {
            owner,
            repo,
            branch,
            path,
            ..
        } => {
            let _ = sanitize_segment(owner, "GitHub Owner")?;
            let _ = sanitize_segment(repo, "GitHub 仓库名")?;
            if !branch.trim().is_empty() {
                let _ = sanitize_segment(branch, "GitHub 分支")?;
            }
            let _ = validate_github_path(path)?;
            Ok(())
        }
        SyncProviderConfig::Gitee {
            gist_id, file_name, ..
        } => {
            if !gist_id.trim().is_empty() {
                let _ = parse_gitee_gist_id(gist_id)?;
            }
            let _ = validate_gitee_sync_filename(file_name)?;
            Ok(())
        }
    }
}

#[async_trait]
pub trait SyncProvider: Send + Sync {
    /// Refuse to read/write vault material through a publicly visible target.
    async fn ensure_private(&self) -> AppResult<()> {
        Ok(())
    }
    async fn pull(&self) -> AppResult<Option<Vec<u8>>>;
    async fn push(&self, payload: &[u8]) -> AppResult<()>;
}

pub fn build_provider(cfg: &SyncProviderConfig) -> AppResult<Box<dyn SyncProvider>> {
    match cfg {
        SyncProviderConfig::None => Err(AppError::Sync("尚未配置多端同步通道".into())),
        SyncProviderConfig::Local { folder_path } => {
            if folder_path.trim().is_empty() {
                return Err(AppError::Sync("请选择本地同步文件夹".into()));
            }
            Ok(Box::new(LocalFolderProvider {
                file_path: PathBuf::from(folder_path.trim()).join("sshys-vault.enc"),
            }))
        }
        SyncProviderConfig::WebDav {
            url,
            username,
            password,
            remote_file,
        } => {
            let full_url = build_webdav_file_url(url, remote_file)?;
            Ok(Box::new(WebDavProvider {
                client: build_http_client()?,
                url: full_url,
                username: username.clone(),
                password: password.clone(),
            }))
        }
        SyncProviderConfig::GitHub {
            owner,
            repo,
            branch,
            path,
            token,
        } => {
            let safe_owner = sanitize_segment(owner, "GitHub Owner")?;
            let safe_repo = sanitize_segment(repo, "GitHub 仓库名")?;
            let safe_branch = if branch.trim().is_empty() {
                "main".to_string()
            } else {
                sanitize_segment(branch, "GitHub 分支")?
            };
            let path_segments = validate_github_path(path)?;
            let api_url = build_github_api_url(&safe_owner, &safe_repo, &path_segments)?;
            let repo_url = build_github_repo_url(&safe_owner, &safe_repo)?;
            Ok(Box::new(GitHubProvider {
                client: build_http_client()?,
                api_url,
                repo_url,
                branch: safe_branch,
                token: token.trim().to_string(),
            }))
        }
        SyncProviderConfig::Gitee {
            gist_id,
            file_name,
            token,
        } => {
            let safe_id = if gist_id.trim().is_empty() {
                String::new()
            } else {
                parse_gitee_gist_id(gist_id)?
            };
            let safe_file = validate_gitee_sync_filename(file_name)?;
            Ok(Box::new(GiteeGistProvider {
                client: build_http_client()?,
                gist_id: safe_id,
                file_name: safe_file,
                token: token.trim().to_string(),
            }))
        }
    }
}

// ---------- 1. Local Folder (iCloud / OneDrive / Dropbox / Syncthing) ----------

struct LocalFolderProvider {
    file_path: PathBuf,
}

#[async_trait]
impl SyncProvider for LocalFolderProvider {
    async fn pull(&self) -> AppResult<Option<Vec<u8>>> {
        if !self.file_path.exists() {
            return Ok(None);
        }
        let meta = fs::metadata(&self.file_path)?;
        if meta.len() as usize > MAX_SYNC_PAYLOAD_BYTES {
            return Err(AppError::Sync("本地同步文件超出大小上限 (32 MB)".into()));
        }
        Ok(Some(fs::read(&self.file_path)?))
    }

    async fn push(&self, payload: &[u8]) -> AppResult<()> {
        if payload.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(AppError::Sync("同步数据超出大小上限 (32 MB)".into()));
        }
        vault::write_private_file(&self.file_path, payload)?;
        Ok(())
    }
}

// ---------- 2. WebDAV (Nutstore / Nextcloud / Synology / AList) ----------

struct WebDavProvider {
    client: Client,
    url: Url,
    username: String,
    password: String,
}

#[async_trait]
impl SyncProvider for WebDavProvider {
    async fn pull(&self) -> AppResult<Option<Vec<u8>>> {
        let resp = self
            .client
            .get(self.url.clone())
            .basic_auth(&self.username, Some(&self.password))
            .send()
            .await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!("WebDAV 拉取失败: HTTP {}", resp.status())));
        }
        Ok(Some(read_response_limited(resp, MAX_SYNC_PAYLOAD_BYTES).await?))
    }

    async fn push(&self, payload: &[u8]) -> AppResult<()> {
        let resp = self
            .client
            .put(self.url.clone())
            .basic_auth(&self.username, Some(&self.password))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(payload.to_vec())
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!("WebDAV 推送失败: HTTP {}", resp.status())));
        }
        Ok(())
    }
}

// ---------- 3. GitHub Private Repo (Contents API) ----------

struct GitHubProvider {
    client: Client,
    api_url: Url,
    repo_url: Url,
    branch: String,
    token: String,
}

#[derive(Deserialize)]
struct GitHubRepoResp {
    private: bool,
}

#[derive(Deserialize)]
struct GitHubContentResp {
    content: String,
    sha: String,
}

#[derive(Serialize)]
struct GitHubPutReq<'a> {
    message: &'a str,
    content: String,
    branch: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha: Option<String>,
}

impl GitHubProvider {
    async fn get_existing(&self) -> AppResult<Option<GitHubContentResp>> {
        let resp = self
            .client
            .get(self.api_url.clone())
            .query(&[("ref", &self.branch)])
            .header(header::USER_AGENT, "sshys/0.1")
            .header(header::ACCEPT, "application/vnd.github+json")
            .bearer_auth(&self.token)
            .send()
            .await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!("GitHub API 错误: HTTP {}", resp.status())));
        }
        // GitHub JSON envelope is base64-encoded (~1.33x), allow slightly larger wrapper
        let raw = read_response_limited(resp, MAX_SYNC_PAYLOAD_BYTES * 2).await?;
        let parsed: GitHubContentResp = serde_json::from_slice(&raw)?;
        Ok(Some(parsed))
    }
}

#[async_trait]
impl SyncProvider for GitHubProvider {
    async fn ensure_private(&self) -> AppResult<()> {
        let resp = self
            .client
            .get(self.repo_url.clone())
            .header(header::USER_AGENT, "sshys/0.1")
            .header(header::ACCEPT, "application/vnd.github+json")
            .bearer_auth(&self.token)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!(
                "无法确认 GitHub 仓库可见性: HTTP {}",
                resp.status()
            )));
        }
        let raw = read_response_limited(resp, 2 * 1024 * 1024).await?;
        let info: GitHubRepoResp = serde_json::from_slice(&raw)?;
        if !info.private {
            return Err(AppError::Sync(
                "GitHub 同步目标不是私有仓库。为避免加密配置公开暴露，已拒绝同步；请改用私有仓库并重新绑定。".into(),
            ));
        }
        Ok(())
    }

    async fn pull(&self) -> AppResult<Option<Vec<u8>>> {
        let Some(existing) = self.get_existing().await? else {
            return Ok(None);
        };
        let cleaned: String = existing.content.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = B64
            .decode(cleaned)
            .map_err(|e| AppError::Sync(format!("GitHub 内容解码失败: {e}")))?;
        if bytes.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(AppError::Sync("GitHub 同步文件超出大小上限 (32 MB)".into()));
        }
        Ok(Some(bytes))
    }

    async fn push(&self, payload: &[u8]) -> AppResult<()> {
        let sha = self.get_existing().await?.map(|r| r.sha);
        let body = GitHubPutReq {
            message: "chore: sync encrypted sshys vault",
            content: B64.encode(payload),
            branch: &self.branch,
            sha,
        };
        let resp = self
            .client
            .put(self.api_url.clone())
            .header(header::USER_AGENT, "sshys/0.1")
            .header(header::ACCEPT, "application/vnd.github+json")
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!("GitHub 推送失败: HTTP {}", resp.status())));
        }
        Ok(())
    }
}

// ---------- 4. Gitee Gist (Private Snippet for sshys only; protects Tabby snippets) ----------

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GiteeGistFile {
    pub content: Option<String>,
    pub raw_url: Option<String>,
    pub truncated: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GiteeGistResp {
    pub id: String,
    #[serde(default)]
    pub public: Option<bool>,
    #[serde(default)]
    pub files: HashMap<String, GiteeGistFile>,
}

#[derive(Serialize)]
struct GiteeFileContent {
    content: String,
}

#[derive(Serialize)]
struct GiteeCreateReq<'a> {
    description: &'a str,
    public: bool,
    files: HashMap<String, GiteeFileContent>,
}

#[derive(Serialize)]
struct GiteePatchReq {
    files: HashMap<String, GiteeFileContent>,
}

pub(crate) fn is_tabby_gist(files: &HashMap<String, GiteeGistFile>, target_file: &str) -> bool {
    if files.keys().any(|name| {
        TABBY_PROTECTED_FILES
            .iter()
            .any(|p| name.eq_ignore_ascii_case(p))
    }) {
        return true;
    }
    files.iter().any(|(name, f)| {
        if name == target_file {
            return false;
        }
        let content = f.content.as_deref().unwrap_or("");
        content.starts_with("profiles:")
            || content.contains("\nprofiles:")
            || content.starts_with("configSync:")
            || content.contains("\nconfigSync:")
            || (content.contains("\"profiles\"") && content.contains("\"type\""))
    })
}

pub(crate) async fn fetch_gitee_gist_json(
    client: &Client,
    gist_id: &str,
    token: Option<&str>,
) -> AppResult<Option<GiteeGistResp>> {
    let url = build_gitee_gist_url(gist_id)?;
    let mut req = client
        .get(url)
        .header(header::USER_AGENT, "sshys/0.1")
        .header(header::ACCEPT, "application/json");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await?;
    match resp.status() {
        StatusCode::NOT_FOUND => Ok(None),
        StatusCode::UNAUTHORIZED => Err(AppError::Sync(
            "Gitee 鉴权失败 (HTTP 401)，请检查私人令牌是否有效且已勾选 gists 权限".into(),
        )),
        StatusCode::FORBIDDEN => Err(AppError::Sync(
            "无权访问该 Gitee 代码片段 (HTTP 403)，若为私有片段请填写勾选了 gists 权限的私人令牌".into(),
        )),
        s if !s.is_success() => Err(AppError::Sync(format!("Gitee API 错误: HTTP {s}"))),
        _ => {
            // Base64 / JSON envelope can exceed raw payload size
            let raw = read_response_limited(resp, MAX_SYNC_PAYLOAD_BYTES * 2).await?;
            let parsed: GiteeGistResp = serde_json::from_slice(&raw)?;
            Ok(Some(parsed))
        }
    }
}

pub(crate) async fn fetch_gitee_raw_text(
    client: &Client,
    raw_url: &str,
    token: Option<&str>,
    limit: usize,
) -> AppResult<String> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| AppError::Sync(format!("Gitee raw URL 无效: {e}")))?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !parsed
            .host_str()
            .map(|h| h.eq_ignore_ascii_case("gitee.com"))
            .unwrap_or(false)
    {
        return Err(AppError::Sync("拒绝拉取非 gitee.com 或不安全的 raw 链接".into()));
    }
    let mut req = client.get(parsed).header(header::USER_AGENT, "sshys/0.1");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(AppError::Sync(format!(
            "拉取 Gitee 片段原始内容失败: HTTP {}",
            resp.status()
        )));
    }
    let bytes = read_response_limited(resp, limit).await?;
    String::from_utf8(bytes)
        .map_err(|e| AppError::Sync(format!("Gitee 片段内容不是有效 UTF-8 文本: {e}")))
}

/// Create a brand-new PRIVATE Gitee Gist dedicated to sshys E2EE vault storage.
pub async fn create_gitee_gist(file_name: &str, token: &str, payload: &[u8]) -> AppResult<String> {
    if payload.len() > MAX_SYNC_PAYLOAD_BYTES {
        return Err(AppError::Sync("同步数据超出大小上限 (32 MB)".into()));
    }
    let clean_token = token.trim();
    if clean_token.is_empty() {
        return Err(AppError::Sync(
            "请先填写 Gitee 私人令牌（需勾选 gists 权限）".into(),
        ));
    }
    let safe_file = validate_gitee_sync_filename(file_name)?;
    let mut files = HashMap::new();
    files.insert(
        safe_file,
        GiteeFileContent {
            content: B64.encode(payload),
        },
    );
    let body = GiteeCreateReq {
        description: "sshys 加密配置同步",
        public: false,
        files,
    };
    let client = build_http_client()?;
    let url = build_gitee_gist_url("")?;
    let resp = client
        .post(url)
        .header(header::USER_AGENT, "sshys/0.1")
        .header(header::ACCEPT, "application/json")
        .bearer_auth(clean_token)
        .json(&body)
        .send()
        .await?;
    match resp.status() {
        StatusCode::UNAUTHORIZED => {
            return Err(AppError::Sync(
                "Gitee 鉴权失败 (HTTP 401)，请检查私人令牌是否有效且已勾选 gists 权限".into(),
            ));
        }
        StatusCode::FORBIDDEN => {
            return Err(AppError::Sync(
                "创建 Gitee 片段被拒绝 (HTTP 403)，请确认私人令牌已勾选 gists 权限".into(),
            ));
        }
        s if !s.is_success() => {
            return Err(AppError::Sync(format!("新建 Gitee 片段失败: HTTP {s}")));
        }
        _ => {}
    }
    let raw = read_response_limited(resp, MAX_SYNC_PAYLOAD_BYTES * 2).await?;
    let created: GiteeGistResp = serde_json::from_slice(&raw)?;
    parse_gitee_gist_id(&created.id)
}

struct GiteeGistProvider {
    client: Client,
    gist_id: String,
    file_name: String,
    token: String,
}

#[async_trait]
impl SyncProvider for GiteeGistProvider {
    async fn ensure_private(&self) -> AppResult<()> {
        if self.gist_id.is_empty() {
            // A brand-new gist is created with public=false by create_gitee_gist.
            return Ok(());
        }
        if self.token.is_empty() {
            return Err(AppError::Sync(
                "请先填写 Gitee 私人令牌（需勾选 gists 权限）".into(),
            ));
        }
        let gist = fetch_gitee_gist_json(&self.client, &self.gist_id, Some(&self.token))
            .await?
            .ok_or_else(|| {
                AppError::Sync("未找到指定的 Gitee 代码片段 (HTTP 404)，已拒绝同步".into())
            })?;
        match gist.public {
            Some(false) => Ok(()),
            Some(true) => Err(AppError::Sync(
                "Gitee 代码片段是公开的。为避免加密配置公开暴露，已拒绝同步；请新建私密片段并重新绑定。".into(),
            )),
            None => Err(AppError::Sync(
                "无法确认 Gitee 代码片段的可见性（API 未返回 public 字段），已拒绝同步".into(),
            )),
        }
    }

    async fn pull(&self) -> AppResult<Option<Vec<u8>>> {
        if self.token.is_empty() {
            return Err(AppError::Sync(
                "请先填写 Gitee 私人令牌（需勾选 gists 权限）".into(),
            ));
        }
        if self.gist_id.is_empty() {
            return Ok(None);
        }
        let gist = fetch_gitee_gist_json(&self.client, &self.gist_id, Some(&self.token))
            .await?
            .ok_or_else(|| {
                AppError::Sync(
                    "未找到指定的 Gitee 代码片段 (HTTP 404)，请检查 Gist ID；如需自动新建独立片段请留空 Gist ID".into(),
                )
            })?;
        if is_tabby_gist(&gist.files, &self.file_name) {
            return Err(AppError::Sync(TABBY_GUARD_ERR.into()));
        }
        let Some(file) = gist.files.get(&self.file_name) else {
            return Ok(None);
        };
        let text = if file.truncated == Some(true)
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
                .ok_or_else(|| AppError::Sync("Gitee 同步文件内容为空".into()))?;
            fetch_gitee_raw_text(
                &self.client,
                raw_url,
                Some(&self.token),
                MAX_SYNC_PAYLOAD_BYTES * 2,
            )
            .await?
        } else {
            file.content.clone().unwrap_or_default()
        };
        let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = B64
            .decode(cleaned)
            .map_err(|e| AppError::Sync(format!("Gitee 同步内容解码失败: {e}")))?;
        if bytes.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(AppError::Sync("Gitee 同步文件超出大小上限 (32 MB)".into()));
        }
        Ok(Some(bytes))
    }

    async fn push(&self, payload: &[u8]) -> AppResult<()> {
        if payload.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(AppError::Sync("同步数据超出大小上限 (32 MB)".into()));
        }
        if self.token.is_empty() {
            return Err(AppError::Sync(
                "请先填写 Gitee 私人令牌（需勾选 gists 权限）".into(),
            ));
        }
        if self.gist_id.is_empty() {
            return Err(AppError::Sync("尚未创建 sshys 专属 Gitee 片段".into()));
        }
        // Defense-in-depth: re-check remote snippet before PATCH so Tabby configs are never overwritten.
        let gist = fetch_gitee_gist_json(&self.client, &self.gist_id, Some(&self.token))
            .await?
            .ok_or_else(|| {
                AppError::Sync("未找到指定的 Gitee 代码片段 (HTTP 404)，请检查 Gist ID".into())
            })?;
        if is_tabby_gist(&gist.files, &self.file_name) {
            return Err(AppError::Sync(TABBY_GUARD_ERR.into()));
        }
        let mut files = HashMap::new();
        files.insert(
            self.file_name.clone(),
            GiteeFileContent {
                content: B64.encode(payload),
            },
        );
        let body = GiteePatchReq { files };
        let url = build_gitee_gist_url(&self.gist_id)?;
        let resp = self
            .client
            .patch(url)
            .header(header::USER_AGENT, "sshys/0.1")
            .header(header::ACCEPT, "application/json")
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await?;
        match resp.status() {
            StatusCode::UNAUTHORIZED => {
                return Err(AppError::Sync(
                    "Gitee 鉴权失败 (HTTP 401)，请检查私人令牌是否有效且已勾选 gists 权限".into(),
                ));
            }
            StatusCode::FORBIDDEN => {
                return Err(AppError::Sync(
                    "写入 Gitee 片段被拒绝 (HTTP 403)，请确认私人令牌已勾选 gists 权限且归属该片段".into(),
                ));
            }
            StatusCode::NOT_FOUND => {
                return Err(AppError::Sync(
                    "未找到指定的 Gitee 代码片段 (HTTP 404)，请检查 Gist ID".into(),
                ));
            }
            s if !s.is_success() => {
                return Err(AppError::Sync(format!("Gitee 推送失败: HTTP {s}")));
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gitee_gist_urls_and_rejects_bad_inputs() {
        assert_eq!(
            parse_gitee_gist_id("20mka4hue7zcj1wf8lb5t63").unwrap(),
            "20mka4hue7zcj1wf8lb5t63"
        );
        assert_eq!(
            parse_gitee_gist_id("https://gitee.com/jk8800331/codes/20mka4hue7zcj1wf8lb5t63").unwrap(),
            "20mka4hue7zcj1wf8lb5t63"
        );
        assert_eq!(
            parse_gitee_gist_id("https://gitee.com/api/v5/gists/abc_123-XYZ").unwrap(),
            "abc_123-XYZ"
        );
        assert_eq!(
            parse_gitee_gist_id("https://gitee.com/codes/abc_123-XYZ").unwrap(),
            "abc_123-XYZ"
        );
        assert!(parse_gitee_gist_id("http://gitee.com/u/codes/abc").is_err());
        assert!(parse_gitee_gist_id("https://evil.example.com/u/codes/abc").is_err());
        assert!(parse_gitee_gist_id("https://user:pass@gitee.com/u/codes/abc").is_err());
        assert!(parse_gitee_gist_id("../secret").is_err());
        assert!(parse_gitee_gist_id("bad id?x=1").is_err());
    }

    #[test]
    fn gitee_sync_guards_against_tabby_files() {
        assert!(validate_gitee_sync_filename("sshys-vault.enc").is_ok());
        assert!(validate_gitee_sync_filename("config.json").is_err());
        assert!(validate_gitee_sync_filename("config.yaml").is_err());
        assert!(validate_gitee_sync_filename("ssh.auth.json").is_err());

        let mut tabby_files = HashMap::new();
        tabby_files.insert(
            "config.json".into(),
            GiteeGistFile {
                content: Some("version: 8\nprofiles: []\n".into()),
                raw_url: None,
                truncated: None,
            },
        );
        assert!(is_tabby_gist(&tabby_files, "sshys-vault.enc"));

        let mut yaml_files = HashMap::new();
        yaml_files.insert(
            "backup.txt".into(),
            GiteeGistFile {
                content: Some("version: 8\nprofiles:\n  - type: ssh\n".into()),
                raw_url: None,
                truncated: None,
            },
        );
        assert!(is_tabby_gist(&yaml_files, "sshys-vault.enc"));

        let mut own_files = HashMap::new();
        own_files.insert(
            "sshys-vault.enc".into(),
            GiteeGistFile {
                content: Some("eyJ2IjoyfQ==".into()),
                raw_url: None,
                truncated: None,
            },
        );
        assert!(!is_tabby_gist(&own_files, "sshys-vault.enc"));

        // Even if sshys-vault.enc exists alongside a disguised Tabby JSON/YAML file, refuse to write.
        let mut mixed = own_files.clone();
        mixed.insert(
            "backup.txt".into(),
            GiteeGistFile {
                content: Some(r#"{"profiles":[{"type":"ssh"}]}"#.into()),
                raw_url: None,
                truncated: None,
            },
        );
        assert!(is_tabby_gist(&mixed, "sshys-vault.enc"));
    }

    #[test]
    fn webdav_url_rejects_userinfo_query_fragment_and_plain_http() {
        assert!(normalize_webdav_url("https://dav.example.com/sshys").is_ok());
        assert!(normalize_webdav_url("http://127.0.0.1:8080/dav").is_ok());
        assert!(normalize_webdav_url("http://localhost:8080/dav").is_ok());
        assert!(normalize_webdav_url("http://evil.example.com/dav").is_err());
        assert!(normalize_webdav_url("https://user:pass@dav.example.com/dav").is_err());
        assert!(normalize_webdav_url("https://dav.example.com/dav?token=abc").is_err());
        assert!(normalize_webdav_url("https://dav.example.com/dav#frag").is_err());
    }

    #[test]
    fn segments_reject_url_injection_and_encoded_traversal() {
        assert!(sanitize_segment("alice", "owner").is_ok());
        assert!(sanitize_segment("a%2fb", "owner").is_err());
        assert!(sanitize_segment("a?b=1", "repo").is_err());
        assert!(sanitize_segment("main#x", "branch").is_err());
        assert!(sanitize_segment("..secret", "file").is_err());
        assert!(sanitize_segment("has space", "file").is_err());
        assert!(validate_github_path("dir/sshys-vault.enc").is_ok());
        assert!(validate_github_path("dir/file?ref=main").is_err());
        assert!(validate_github_path("dir/%2e%2e/x").is_err());
    }

    #[test]
    fn builds_clean_urls() {
        let wd = build_webdav_file_url("https://dav.example.com/sshys/", "vault.enc").unwrap();
        assert_eq!(wd.as_str(), "https://dav.example.com/sshys/vault.enc");

        let segs = validate_github_path("sub/sshys-vault.enc").unwrap();
        let gh = build_github_api_url("octo", "vault", &segs).unwrap();
        assert_eq!(
            gh.as_str(),
            "https://api.github.com/repos/octo/vault/contents/sub/sshys-vault.enc"
        );
    }
}
