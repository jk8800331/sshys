use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use futures::future::join_all;
use russh::client::{self, Handle};
use russh::keys::{load_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::timeout;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::model::{AuthMethod, BatchHostResult, HostEntry, HostStatus};
use crate::ssh_config::expand_tilde;
use crate::vault;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const BATCH_CMD_TIMEOUT: Duration = Duration::from_secs(30);
const STATUS_CMD_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_EXEC_OUTPUT_BYTES: usize = 10 * 1024 * 1024;
const SESSION_INPUT_BUFFER: usize = 256;
const HOST_KEY_PROMPT_TIMEOUT: Duration = Duration::from_secs(90);

fn known_hosts_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KnownHostRecord {
    algorithm: String,
    fingerprint_sha256: String,
    first_seen: String,
}

fn known_hosts_path() -> AppResult<std::path::PathBuf> {
    Ok(vault::data_dir()?.join("known_hosts.json"))
}

fn format_target_key(hostname: &str, port: u16, proxy_jump: Option<&str>) -> String {
    let trimmed = hostname.trim().to_ascii_lowercase();
    let host_part = if trimmed.contains(':') && !trimmed.starts_with('[') && !trimmed.ends_with(']') {
        format!("[{trimmed}]")
    } else {
        trimmed
    };
    let base = format!("{host_part}:{port}");
    match proxy_jump.map(str::trim).filter(|s| !s.is_empty()) {
        Some(jump) => format!("{base}|via={}", jump.to_ascii_lowercase()),
        None => base,
    }
}

fn load_known_hosts_from(path: &Path) -> AppResult<HashMap<String, KnownHostRecord>> {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| {
            AppError::Ssh(format!(
                "known_hosts.json 已损坏，为防止中间人攻击已中止连接 ({e})。请检查或手动修复: {}",
                path.display()
            ))
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(AppError::Ssh(format!("无法读取 known_hosts.json: {e}"))),
    }
}

fn save_known_hosts_to(path: &Path, map: &HashMap<String, KnownHostRecord>) -> AppResult<()> {
    let json = serde_json::to_string_pretty(map)?;
    vault::write_private_file(path, json.as_bytes())
}

pub fn remove_known_host(hostname: &str, port: u16, proxy_jump: Option<&str>) -> AppResult<()> {
    let _guard = known_hosts_lock()
        .lock()
        .map_err(|_| AppError::Ssh("known_hosts 锁异常".into()))?;
    let path = known_hosts_path()?;
    let mut map = load_known_hosts_from(&path)?;
    let key = format_target_key(hostname, port, proxy_jump);
    map.remove(&key);
    save_known_hosts_to(&path, &map)
}

#[derive(Default)]
pub struct HostKeyPrompts {
    pending: std::sync::Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl HostKeyPrompts {
    fn register(&self) -> AppResult<(String, oneshot::Receiver<bool>)> {
        let request_id = Uuid::new_v4().to_string();
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .map_err(|_| AppError::Ssh("主机指纹确认状态锁异常".into()))?
            .insert(request_id.clone(), sender);
        Ok((request_id, receiver))
    }

    fn cancel(&self, request_id: &str) {
        if let Ok(mut guard) = self.pending.lock() {
            guard.remove(request_id);
        }
    }

    pub fn respond(&self, request_id: &str, accept: bool) -> AppResult<()> {
        let sender = self
            .pending
            .lock()
            .map_err(|_| AppError::Ssh("主机指纹确认状态锁异常".into()))?
            .remove(request_id)
            .ok_or_else(|| AppError::Ssh("主机指纹确认请求不存在或已超时".into()))?;
        sender
            .send(accept)
            .map_err(|_| AppError::Ssh("主机指纹确认请求已结束".into()))
    }
}

#[derive(Clone)]
pub struct HostKeyPrompt {
    app: AppHandle,
    prompts: Arc<HostKeyPrompts>,
}

impl HostKeyPrompt {
    pub fn new(app: AppHandle, prompts: Arc<HostKeyPrompts>) -> Self {
        Self { app, prompts }
    }

    async fn confirm(
        &self,
        host_label: &str,
        target_key: &str,
        algorithm: &str,
        fingerprint: &str,
    ) -> AppResult<bool> {
        let (request_id, receiver) = self.prompts.register()?;
        let emitted = self.app.emit(
            "ssh:host-key-request",
            serde_json::json!({
                "requestId": request_id,
                "hostLabel": host_label,
                "targetKey": target_key,
                "algorithm": algorithm,
                "fingerprint": fingerprint,
            }),
        );
        if emitted.is_err() {
            self.prompts.cancel(&request_id);
            return Err(AppError::Ssh(
                "无法发起主机指纹确认请求，已中止连接".into(),
            ));
        }
        match timeout(HOST_KEY_PROMPT_TIMEOUT, receiver).await {
            Ok(Ok(accept)) => Ok(accept),
            Ok(Err(_)) => {
                self.prompts.cancel(&request_id);
                Err(AppError::Ssh("主机指纹确认请求已结束，连接中止".into()))
            }
            Err(_) => {
                self.prompts.cancel(&request_id);
                Err(AppError::Ssh(
                    "主机指纹确认超时，连接已中止。请重新连接并核对服务器指纹".into(),
                ))
            }
        }
    }
}

enum KnownHostLookup {
    Match,
    Unknown,
    Mismatch(KnownHostRecord),
}

fn host_key_mismatch_error(target_key: &str, existing: &KnownHostRecord, new_fp: &str) -> AppError {
    AppError::Ssh(format!(
        "主机 [{target_key}] 的 SSH 指纹已变化（疑似中间人攻击或服务器重装）！\n原指纹: {}\n新指纹: {new_fp}\n如确认是服务器重装，请先清除该主机旧指纹后再连接。",
        existing.fingerprint_sha256
    ))
}

fn lookup_known_host_at(path: &Path, target_key: &str, fp: &str) -> AppResult<KnownHostLookup> {
    let _guard = known_hosts_lock()
        .lock()
        .map_err(|_| AppError::Ssh("known_hosts 锁异常".into()))?;
    let map = load_known_hosts_from(path)?;
    match map.get(target_key) {
        Some(existing) if existing.fingerprint_sha256 == fp => Ok(KnownHostLookup::Match),
        Some(existing) => Ok(KnownHostLookup::Mismatch(existing.clone())),
        None => Ok(KnownHostLookup::Unknown),
    }
}

fn pin_known_host_at(path: &Path, target_key: &str, alg: &str, fp: &str) -> AppResult<()> {
    let _guard = known_hosts_lock()
        .lock()
        .map_err(|_| AppError::Ssh("known_hosts 锁异常".into()))?;
    let mut map = load_known_hosts_from(path)?;
    match map.get(target_key) {
        Some(existing) if existing.fingerprint_sha256 == fp => Ok(()),
        Some(existing) => Err(host_key_mismatch_error(target_key, existing, fp)),
        None => {
            map.insert(
                target_key.to_string(),
                KnownHostRecord {
                    algorithm: alg.to_string(),
                    fingerprint_sha256: fp.to_string(),
                    first_seen: Utc::now().to_rfc3339(),
                },
            );
            save_known_hosts_to(path, &map)
        }
    }
}

pub struct ClientHandler {
    target_key: String,
    host_label: String,
    prompt: Option<HostKeyPrompt>,
    remote_forwards: Option<Arc<Mutex<HashMap<u32, u16>>>>,
}

impl ClientHandler {
    async fn verify_server_key(&self, server_public_key: &russh::keys::PublicKey) -> AppResult<bool> {
        let fp = server_public_key.fingerprint(HashAlg::Sha256).to_string();
        let alg = server_public_key.algorithm().to_string();
        let path = known_hosts_path()?;
        match lookup_known_host_at(&path, &self.target_key, &fp)? {
            KnownHostLookup::Match => Ok(true),
            KnownHostLookup::Mismatch(existing) => {
                Err(host_key_mismatch_error(&self.target_key, &existing, &fp))
            }
            KnownHostLookup::Unknown => {
                let Some(prompt) = &self.prompt else {
                    return Err(AppError::Ssh(format!(
                        "主机 [{}] ({}) 尚未固定 SSH 指纹。为避免首次连接遭受中间人攻击，批量执行、状态采集和 SFTP 不会自动信任新主机；请先打开该主机的终端并确认指纹。",
                        self.host_label, self.target_key
                    )));
                };
                if !prompt
                    .confirm(&self.host_label, &self.target_key, &alg, &fp)
                    .await?
                {
                    return Err(AppError::Ssh(format!(
                        "已拒绝信任主机 [{}] 的主机密钥，连接已中止",
                        self.host_label
                    )));
                }
                pin_known_host_at(&path, &self.target_key, &alg, &fp)?;
                Ok(true)
            }
        }
    }
}

impl client::Handler for ClientHandler {
    type Error = AppError;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => self.verify_server_key(key).await,
            // This client has no configured SSH CA trust anchors. Accepting an
            // arbitrary host certificate here would silently bypass the TOFU pin.
            PublicKeyOrCertificate::Certificate(_) => Err(AppError::Ssh(
                "服务器使用了 SSH 主机证书，但当前未配置受信任的 SSH CA，已中止连接".into(),
            )),
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        _open_handle: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let Some(forwards) = &self.remote_forwards else {
            return Ok(());
        };
        let local_port = forwards.lock().await.get(&connected_port).copied();
        if let Some(lp) = local_port {
            tokio::spawn(async move {
                if let Ok(mut local) =
                    tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, lp)).await
                {
                    let mut remote = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                }
            });
        }
        Ok(())
    }
}

pub enum SessionInput {
    Data(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Close,
}

#[derive(Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<String, mpsc::Sender<SessionInput>>>,
}

impl SessionManager {
    pub async fn insert(&self, id: String, tx: mpsc::Sender<SessionInput>) {
        self.sessions.lock().await.insert(id, tx);
    }

    pub async fn send(&self, id: &str, msg: SessionInput) -> AppResult<()> {
        let tx = {
            let map = self.sessions.lock().await;
            map.get(id)
                .cloned()
                .ok_or_else(|| AppError::SessionNotFound(id.to_string()))?
        };
        tx.send(msg)
            .await
            .map_err(|_| AppError::SessionNotFound(id.to_string()))
    }

    pub async fn remove(&self, id: &str) {
        self.sessions.lock().await.remove(id);
    }
}

pub struct ConnectedSession {
    pub handle: Handle<ClientHandler>,
    jump_handle: Option<Handle<ClientHandler>>,
}

impl ConnectedSession {
    pub fn into_parts(self) -> (Handle<ClientHandler>, Option<Handle<ClientHandler>>) {
        (self.handle, self.jump_handle)
    }

    pub async fn disconnect(self) {
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
        if let Some(jump) = self.jump_handle {
            let _ = jump
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
        }
    }
}

fn ssh_config() -> Arc<client::Config> {
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(30));
    config.keepalive_max = 3;
    Arc::new(config)
}

pub struct EphemeralAuth {
    pub password: Option<Zeroizing<String>>,
    pub key_passphrase: Option<Zeroizing<String>>,
}

async fn authenticate(
    session: &mut Handle<ClientHandler>,
    host: &HostEntry,
    auth_override: Option<&EphemeralAuth>,
) -> AppResult<()> {
    match host.auth_method {
        AuthMethod::Password => {
            let owned_pw;
            let pw = match auth_override {
                Some(ov) => ov.password.as_deref().ok_or_else(|| {
                    AppError::Ssh("请先输入登录密码（或保持连接身份不变以使用已保存密码）".into())
                })?,
                None => {
                    owned_pw = vault::get_host_password(host).ok_or_else(|| {
                        AppError::Ssh(format!(
                            "主机 [{}] 没有与当前地址/账号匹配的已保存密码，请先编辑主机重新填入密码",
                            host.name
                        ))
                    })?;
                    &owned_pw
                }
            };
            let res = session.authenticate_password(&host.username, pw.as_str()).await?;
            if !res.success() {
                return Err(AppError::Ssh("密码认证失败，请检查用户名或密码".into()));
            }
            Ok(())
        }
        AuthMethod::Key => {
            let key_path = host
                .key_path
                .clone()
                .unwrap_or_else(|| "~/.ssh/id_ed25519".to_string());
            let expanded = expand_tilde(&key_path);
            let owned_passphrase;
            let passphrase = match auth_override {
                Some(ov) => ov.key_passphrase.as_deref().map(String::as_str),
                None => {
                    owned_passphrase = vault::get_key_passphrase(host);
                    owned_passphrase.as_deref().map(String::as_str)
                }
            };
            let key = load_secret_key(&expanded, passphrase)
                .map_err(|e| AppError::Ssh(format!("加载私钥失败 ({expanded}): {e}")))?;
            let hash_alg = session.best_supported_rsa_hash().await?.flatten();
            let res = session
                .authenticate_publickey(&host.username, PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg))
                .await?;
            if !res.success() {
                return Err(AppError::Ssh("私钥认证失败".into()));
            }
            Ok(())
        }
    }
}

pub async fn connect_host(
    host: &HostEntry,
    all_hosts: &[HostEntry],
    prompt: Option<HostKeyPrompt>,
) -> AppResult<ConnectedSession> {
    connect_host_with_auth(host, all_hosts, prompt, None, None).await
}

pub async fn connect_host_for_forward(
    host: &HostEntry,
    all_hosts: &[HostEntry],
    prompt: Option<HostKeyPrompt>,
    remote_forwards: Option<Arc<Mutex<HashMap<u32, u16>>>>,
) -> AppResult<ConnectedSession> {
    connect_host_with_auth(host, all_hosts, prompt, None, remote_forwards).await
}

pub async fn connect_host_with_auth(
    host: &HostEntry,
    all_hosts: &[HostEntry],
    prompt: Option<HostKeyPrompt>,
    auth_override: Option<&EphemeralAuth>,
    remote_forwards: Option<Arc<Mutex<HashMap<u32, u16>>>>,
) -> AppResult<ConnectedSession> {
    let cfg = ssh_config();
    // Human host-key verification happens inside the handshake. Give the
    // interactive path enough room for the prompt while keeping non-interactive
    // operations (batch/status/SFTP) on the tight timeout.
    let connect_timeout = if prompt.is_some() {
        CONNECT_TIMEOUT + HOST_KEY_PROMPT_TIMEOUT + Duration::from_secs(5)
    } else {
        CONNECT_TIMEOUT
    };
    let (mut session, jump_handle) = if let Some(jump_ref) = host.proxy_jump.as_deref().filter(|s| !s.trim().is_empty()) {
        let jump_host = all_hosts
            .iter()
            .find(|h| !h.deleted && (h.name == jump_ref || h.id == jump_ref))
            .ok_or_else(|| AppError::Ssh(format!("未找到跳板机配置: {jump_ref}")))?;
        let jump_session = timeout(
            connect_timeout,
            connect_direct(cfg.clone(), jump_host, prompt.clone()),
        )
            .await
            .map_err(|_| AppError::Ssh(format!("连接跳板机 [{}] 超时", jump_host.name)))??;
        let target_key = format_target_key(&host.hostname, host.port, Some(&jump_host.id));
        let stream = match jump_session
            .channel_open_direct_tcpip(&host.hostname, host.port as u32, "127.0.0.1", 0)
            .await
        {
            Ok(ch) => ch.into_stream(),
            Err(e) => {
                let _ = jump_session
                    .disconnect(russh::Disconnect::ByApplication, "", "en")
                    .await;
                return Err(e.into());
            }
        };
        let target_session = match timeout(
            connect_timeout,
            client::connect_stream(
                cfg,
                stream,
                ClientHandler {
                    target_key,
                    host_label: host.name.clone(),
                    prompt: prompt.clone(),
                    remote_forwards: remote_forwards.clone(),
                },
            ),
        )
        .await
        {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                let _ = jump_session
                    .disconnect(russh::Disconnect::ByApplication, "", "en")
                    .await;
                return Err(e.into());
            }
            Err(_) => {
                let _ = jump_session
                    .disconnect(russh::Disconnect::ByApplication, "", "en")
                    .await;
                return Err(AppError::Ssh(format!("经跳板机连接 [{}] 超时", host.name)));
            }
        };
        (target_session, Some(jump_session))
    } else {
        let target_key = format_target_key(&host.hostname, host.port, None);
        let target_session = timeout(
            connect_timeout,
            client::connect(
                cfg,
                (host.hostname.as_str(), host.port),
                ClientHandler {
                    target_key,
                    host_label: host.name.clone(),
                    prompt: prompt.clone(),
                    remote_forwards: remote_forwards.clone(),
                },
            ),
        )
        .await
        .map_err(|_| AppError::Ssh(format!("连接 [{}] ({}:{}) 超时", host.name, host.hostname, host.port)))??;
        (target_session, None)
    };

    if let Err(e) = authenticate(&mut session, host, auth_override).await {
        let _ = session.disconnect(russh::Disconnect::ByApplication, "", "en").await;
        if let Some(jump) = jump_handle {
            let _ = jump.disconnect(russh::Disconnect::ByApplication, "", "en").await;
        }
        return Err(e);
    }
    Ok(ConnectedSession {
        handle: session,
        jump_handle,
    })
}

async fn connect_direct(
    cfg: Arc<client::Config>,
    host: &HostEntry,
    prompt: Option<HostKeyPrompt>,
) -> AppResult<Handle<ClientHandler>> {
    let target_key = format_target_key(&host.hostname, host.port, None);
    let mut session = client::connect(
        cfg,
        (host.hostname.as_str(), host.port),
        ClientHandler {
            target_key,
            host_label: host.name.clone(),
            prompt,
            remote_forwards: None,
        },
    )
    .await?;
    if let Err(e) = authenticate(&mut session, host, None).await {
        let _ = session.disconnect(russh::Disconnect::ByApplication, "", "en").await;
        return Err(e);
    }
    Ok(session)
}

/// Test SSH connectivity and authentication using optional in-memory credentials without persisting anything.
pub async fn test_connection(
    app: AppHandle,
    host: &HostEntry,
    all_hosts: &[HostEntry],
    auth_override: &EphemeralAuth,
    prompts: Arc<HostKeyPrompts>,
) -> AppResult<u64> {
    let started = Instant::now();
    let prompt = HostKeyPrompt::new(app, prompts);
    let connected =
        connect_host_with_auth(host, all_hosts, Some(prompt), Some(auth_override), None).await?;
    let latency_ms = started.elapsed().as_millis() as u64;
    connected.disconnect().await;
    Ok(latency_ms)
}

/// Start an interactive PTY session and stream raw bytes via Tauri v2 Channel with 6ms / 32KB coalescing.
pub async fn open_terminal_session(
    app: AppHandle,
    host: HostEntry,
    all_hosts: Vec<HostEntry>,
    cols: u32,
    rows: u32,
    on_output: Channel<InvokeResponseBody>,
    manager: Arc<SessionManager>,
    prompts: Arc<HostKeyPrompts>,
) -> AppResult<String> {
    let prompt = HostKeyPrompt::new(app.clone(), prompts);
    let connected = connect_host(&host, &all_hosts, Some(prompt)).await?;
    let mut channel = match connected.handle.channel_open_session().await {
        Ok(ch) => ch,
        Err(e) => {
            connected.disconnect().await;
            return Err(e.into());
        }
    };
    if let Err(e) = channel
        .request_pty(false, "xterm-256color", cols.max(20), rows.max(5), 0, 0, &[])
        .await
    {
        connected.disconnect().await;
        return Err(e.into());
    }
    if let Err(e) = channel.request_shell(false).await {
        connected.disconnect().await;
        return Err(e.into());
    }

    let session_id = Uuid::new_v4().to_string();
    let (in_tx, mut in_rx) = mpsc::channel::<SessionInput>(SESSION_INPUT_BUFFER);
    manager.insert(session_id.clone(), in_tx).await;

    let sid = session_id.clone();
    tokio::spawn(async move {
        let mut buf: Vec<u8> = Vec::with_capacity(32 * 1024);
        let mut flush_tick = tokio::time::interval(Duration::from_millis(6));
        flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let flush = |b: &mut Vec<u8>, ch: &Channel<InvokeResponseBody>| {
            if !b.is_empty() {
                let payload = std::mem::take(b);
                let _ = ch.send(InvokeResponseBody::Raw(payload));
            }
        };

        loop {
            tokio::select! {
                msg = channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) => {
                            buf.extend_from_slice(&data);
                            if buf.len() >= 32 * 1024 {
                                flush(&mut buf, &on_output);
                            }
                        }
                        Some(ChannelMsg::ExtendedData { data, .. }) => {
                            buf.extend_from_slice(&data);
                            if buf.len() >= 32 * 1024 {
                                flush(&mut buf, &on_output);
                            }
                        }
                        Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                            flush(&mut buf, &on_output);
                            break;
                        }
                        _ => {}
                    }
                }
                _ = flush_tick.tick() => {
                    flush(&mut buf, &on_output);
                }
                input = in_rx.recv() => {
                    match input {
                        Some(SessionInput::Data(bytes)) => {
                            if channel.data(&bytes[..]).await.is_err() {
                                break;
                            }
                        }
                        Some(SessionInput::Resize { cols, rows }) => {
                            let _ = channel.window_change(cols.max(20), rows.max(5), 0, 0).await;
                        }
                        Some(SessionInput::Close) | None => {
                            let _ = channel.eof().await;
                            let _ = channel.close().await;
                            break;
                        }
                    }
                }
            }
        }

        connected.disconnect().await;
        manager.remove(&sid).await;
        let _ = app.emit(
            "ssh:session-closed",
            serde_json::json!({ "sessionId": sid }),
        );
    });

    Ok(session_id)
}

fn append_capped(dst: &mut Vec<u8>, src: &[u8], truncated: &mut bool) {
    if dst.len() >= MAX_EXEC_OUTPUT_BYTES {
        *truncated = true;
        return;
    }
    let remaining = MAX_EXEC_OUTPUT_BYTES - dst.len();
    if src.len() > remaining {
        dst.extend_from_slice(&src[..remaining]);
        *truncated = true;
    } else {
        dst.extend_from_slice(src);
    }
}

pub async fn exec_once(host: &HostEntry, all_hosts: &[HostEntry], command: &str, max_wait: Duration) -> AppResult<(u32, String, String)> {
    let connected = connect_host(host, all_hosts, None).await?;
    let mut channel = match connected.handle.channel_open_session().await {
        Ok(ch) => ch,
        Err(e) => {
            connected.disconnect().await;
            return Err(e.into());
        }
    };
    if let Err(e) = channel.exec(true, command).await {
        connected.disconnect().await;
        return Err(e.into());
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut stdout_truncated = false;
    let mut stderr_truncated = false;
    let mut exit_code: Option<u32> = None;

    let read_res = timeout(max_wait, async {
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => append_capped(&mut stdout, &data, &mut stdout_truncated),
                ChannelMsg::ExtendedData { data, ext } => {
                    if ext == 1 {
                        append_capped(&mut stderr, &data, &mut stderr_truncated);
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => exit_code = Some(exit_status),
                ChannelMsg::Close | ChannelMsg::Eof => {
                    if exit_code.is_some() {
                        break;
                    }
                }
                _ => {}
            }
        }
    })
    .await;

    connected.disconnect().await;

    if read_res.is_err() {
        return Err(AppError::Ssh("命令执行超时".into()));
    }

    let code = exit_code.ok_or_else(|| AppError::Ssh("远端未返回命令退出码（连接可能被异常中断）".into()))?;
    let mut out_str = String::from_utf8_lossy(&stdout).to_string();
    let mut err_str = String::from_utf8_lossy(&stderr).to_string();
    if stdout_truncated {
        out_str.push_str("\n[sshys] stdout 已达到 10 MB 上限并被截断\n");
    }
    if stderr_truncated {
        err_str.push_str("\n[sshys] stderr 已达到 10 MB 上限并被截断\n");
    }

    Ok((code, out_str, err_str))
}

pub async fn batch_exec(hosts: Vec<HostEntry>, all_hosts: Vec<HostEntry>, command: String) -> Vec<BatchHostResult> {
    let futs = hosts.into_iter().map(|host| {
        let all = all_hosts.clone();
        let cmd = command.clone();
        async move {
            let started = Instant::now();
            match exec_once(&host, &all, &cmd, BATCH_CMD_TIMEOUT).await {
                Ok((code, stdout, stderr)) => BatchHostResult {
                    host_id: host.id,
                    host_name: host.name,
                    hostname: host.hostname,
                    ok: code == 0,
                    exit_code: Some(code),
                    stdout,
                    stderr,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error: None,
                },
                Err(e) => BatchHostResult {
                    host_id: host.id,
                    host_name: host.name,
                    hostname: host.hostname,
                    ok: false,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    error: Some(e.to_string()),
                },
            }
        }
    });
    join_all(futs).await
}

const STATUS_PROBE_CMD: &str = r#"sh -c '
read -r _ u1 n1 s1 i1 io1 ir1 so1 st1 _ < /proc/stat
sleep 0.2
read -r _ u2 n2 s2 i2 io2 ir2 so2 st2 _ < /proc/stat
tot1=$((u1+n1+s1+i1+io1+ir1+so1+st1))
tot2=$((u2+n2+s2+i2+io2+ir2+so2+st2))
dt=$((tot2-tot1))
di=$(( (i2+io2) - (i1+io1) ))
cpu="0"
if [ "$dt" -gt 0 ]; then cpu=$(awk "BEGIN{printf \"%.1f\", ($dt-$di)*100/$dt}"); fi
mem=$(free -m 2>/dev/null | awk "/^Mem:/{print \$3\" \"\$2}")
disk=$(df -h / 2>/dev/null | awk "NR==2{print \$3\" \"\$2\" \"\$5}")
load=$(cut -d" " -f1-3 /proc/loadavg 2>/dev/null)
up=$(uptime -p 2>/dev/null || uptime 2>/dev/null | sed "s/.*up //; s/,.*//")
printf "CPU=%s\nMEM=%s\nDISK=%s\nLOAD=%s\nUP=%s\n" "$cpu" "$mem" "$disk" "$load" "$up"
'"#;

pub async fn fetch_host_statuses(hosts: Vec<HostEntry>, all_hosts: Vec<HostEntry>) -> Vec<HostStatus> {
    let futs = hosts.into_iter().map(|host| {
        let all = all_hosts.clone();
        async move {
            let started = Instant::now();
            match exec_once(&host, &all, STATUS_PROBE_CMD, STATUS_CMD_TIMEOUT).await {
                Ok((_, stdout, _)) => {
                    let latency = started.elapsed().as_millis() as u64;
                    parse_status(host, latency, &stdout)
                }
                Err(e) => HostStatus {
                    host_id: host.id,
                    host_name: host.name,
                    hostname: host.hostname,
                    online: false,
                    latency_ms: None,
                    cpu_percent: None,
                    mem_used_mb: None,
                    mem_total_mb: None,
                    mem_percent: None,
                    disk_used: None,
                    disk_total: None,
                    disk_percent: None,
                    load_avg: None,
                    uptime: None,
                    error: Some(e.to_string()),
                    checked_at: Utc::now(),
                },
            }
        }
    });
    join_all(futs).await
}

fn parse_status(host: HostEntry, latency_ms: u64, stdout: &str) -> HostStatus {
    let mut cpu = None;
    let mut mem_used = None;
    let mut mem_total = None;
    let mut mem_pct = None;
    let mut disk_used = None;
    let mut disk_total = None;
    let mut disk_pct = None;
    let mut load = None;
    let mut up = None;

    for line in stdout.lines() {
        if let Some(v) = line.strip_prefix("CPU=") {
            cpu = v.trim().parse::<f32>().ok();
        } else if let Some(v) = line.strip_prefix("MEM=") {
            let p: Vec<&str> = v.split_whitespace().collect();
            if p.len() >= 2 {
                mem_used = p[0].parse::<u64>().ok();
                mem_total = p[1].parse::<u64>().ok();
                if let (Some(u), Some(t)) = (mem_used, mem_total) {
                    if t > 0 {
                        mem_pct = Some((u as f32 / t as f32) * 100.0);
                    }
                }
            }
        } else if let Some(v) = line.strip_prefix("DISK=") {
            let p: Vec<&str> = v.split_whitespace().collect();
            if p.len() >= 3 {
                disk_used = Some(p[0].to_string());
                disk_total = Some(p[1].to_string());
                disk_pct = p[2].trim_end_matches('%').parse::<f32>().ok();
            }
        } else if let Some(v) = line.strip_prefix("LOAD=") {
            load = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("UP=") {
            up = Some(v.trim().to_string());
        }
    }

    HostStatus {
        host_id: host.id,
        host_name: host.name,
        hostname: host.hostname,
        online: true,
        latency_ms: Some(latency_ms),
        cpu_percent: cpu,
        mem_used_mb: mem_used,
        mem_total_mb: mem_total,
        mem_percent: mem_pct,
        disk_used,
        disk_total,
        disk_percent: disk_pct,
        load_avg: load,
        uptime: up,
        error: None,
        checked_at: Utc::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_key_normalizes_case_ipv6_and_jump_host() {
        assert_eq!(format_target_key("Example.COM", 22, None), "example.com:22");
        assert_eq!(format_target_key("::1", 2222, None), "[::1]:2222");
        assert_ne!(
            format_target_key("10.0.0.1", 22, Some("jump-a")),
            format_target_key("10.0.0.1", 22, Some("jump-b"))
        );
    }

    #[test]
    fn known_hosts_fails_closed_on_corrupted_json() {
        let dir = std::env::temp_dir().join(format!("sshys-kh-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("known_hosts.json");
        fs::write(&path, b"{ truncated json").unwrap();

        assert!(load_known_hosts_from(&path).is_err());
        assert!(lookup_known_host_at(&path, "host:22", "SHA256:abc").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tofu_pins_and_rejects_mismatch() {
        let dir = std::env::temp_dir().join(format!("sshys-kh-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("known_hosts.json");

        assert!(matches!(
            lookup_known_host_at(&path, "srv:22", "SHA256:aaa").unwrap(),
            KnownHostLookup::Unknown
        ));
        pin_known_host_at(&path, "srv:22", "ssh-ed25519", "SHA256:aaa").unwrap();
        assert!(matches!(
            lookup_known_host_at(&path, "srv:22", "SHA256:aaa").unwrap(),
            KnownHostLookup::Match
        ));
        pin_known_host_at(&path, "srv:22", "ssh-ed25519", "SHA256:aaa").unwrap();
        assert!(pin_known_host_at(&path, "srv:22", "ssh-ed25519", "SHA256:bbb").is_err());
        assert!(matches!(
            lookup_known_host_at(&path, "srv:22", "SHA256:aaa").unwrap(),
            KnownHostLookup::Match
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_capped_truncates_at_limit() {
        let mut buf = vec![b'a'; MAX_EXEC_OUTPUT_BYTES - 2];
        let mut truncated = false;
        append_capped(&mut buf, b"bcdef", &mut truncated);
        assert_eq!(buf.len(), MAX_EXEC_OUTPUT_BYTES);
        assert!(truncated);
    }
}
