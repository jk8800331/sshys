use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use russh::client::Handle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, Mutex};

use crate::error::{AppError, AppResult};
use crate::model::{HostEntry, PortForwardRule, PortForwardStatus, PortForwardType};
use crate::ssh::{self, ClientHandler, HostKeyPrompt, HostKeyPrompts};

struct RunningTunnel {
    host_id: String,
    stop_tx: watch::Sender<bool>,
    active_conns: Arc<AtomicUsize>,
    error: Arc<Mutex<Option<String>>>,
}

#[derive(Default)]
pub struct PortForwardManager {
    tunnels: Mutex<HashMap<String, RunningTunnel>>,
}

impl PortForwardManager {
    pub async fn list_statuses(&self) -> Vec<PortForwardStatus> {
        let map = self.tunnels.lock().await;
        let mut out = Vec::with_capacity(map.len());
        for (rule_id, t) in map.iter() {
            let err = t.error.lock().await.clone();
            out.push(PortForwardStatus {
                rule_id: rule_id.clone(),
                host_id: t.host_id.clone(),
                running: err.is_none() && !*t.stop_tx.borrow(),
                active_conns: t.active_conns.load(Ordering::Relaxed),
                error: err,
            });
        }
        out
    }

    pub async fn stop(&self, rule_id: &str) {
        let tunnel = self.tunnels.lock().await.remove(rule_id);
        if let Some(t) = tunnel {
            let _ = t.stop_tx.send(true);
        }
    }

    pub async fn start(
        self: &Arc<Self>,
        app: tauri::AppHandle,
        prompts: Arc<HostKeyPrompts>,
        rule: PortForwardRule,
        host: HostEntry,
        all_hosts: Vec<HostEntry>,
    ) -> AppResult<()> {
        if rule.local_port == 0 {
            return Err(AppError::Message("本地端口必须在 1-65535 之间".into()));
        }
        match rule.forward_type {
            PortForwardType::Local => {
                if rule.remote_host.trim().is_empty() || rule.remote_port == 0 {
                    return Err(AppError::Message("本地转发需要填写有效的远端地址和端口".into()));
                }
            }
            PortForwardType::Remote => {
                if rule.remote_port == 0 {
                    return Err(AppError::Message("远程转发需要填写有效的远端监听端口".into()));
                }
            }
            PortForwardType::Socks5 => {}
        }

        // Stop any existing tunnel with same id
        self.stop(&rule.id).await;

        let listener = match rule.forward_type {
            PortForwardType::Local | PortForwardType::Socks5 => {
                let bind_addr = (Ipv4Addr::LOCALHOST, rule.local_port);
                let l = TcpListener::bind(bind_addr).await.map_err(|e| {
                    AppError::Message(format!(
                        "绑定本地端口 127.0.0.1:{} 失败: {e}",
                        rule.local_port
                    ))
                })?;
                Some(l)
            }
            PortForwardType::Remote => None,
        };

        let remote_forwards = match rule.forward_type {
            PortForwardType::Remote => {
                let mut map = HashMap::new();
                map.insert(rule.remote_port as u32, rule.local_port);
                Some(Arc::new(Mutex::new(map)))
            }
            _ => None,
        };

        let prompt = HostKeyPrompt::new(app, prompts);
        let connected =
            ssh::connect_host_for_forward(&host, &all_hosts, Some(prompt), remote_forwards).await?;
        let (handle, jump_handle) = connected.into_parts();
        let handle = Arc::new(handle);

        let (stop_tx, mut stop_rx) = watch::channel(false);
        let active_conns = Arc::new(AtomicUsize::new(0));
        let error_slot = Arc::new(Mutex::new(None));

        let rule_id = rule.id.clone();
        self.tunnels.lock().await.insert(
            rule_id.clone(),
            RunningTunnel {
                host_id: rule.host_id.clone(),
                stop_tx,
                active_conns: active_conns.clone(),
                error: error_slot.clone(),
            },
        );

        let manager = self.clone();
        match rule.forward_type {
            PortForwardType::Local => {
                let listener = listener.expect("local listener");
                let remote_host = rule.remote_host.trim().to_string();
                let remote_port = rule.remote_port as u32;
                tokio::spawn(async move {
                    let _keep_jump = jump_handle;
                    loop {
                        tokio::select! {
                            _ = stop_rx.changed() => break,
                            accepted = listener.accept() => {
                                match accepted {
                                    Ok((stream, _peer)) => {
                                        let h = handle.clone();
                                        let rh = remote_host.clone();
                                        let conns = active_conns.clone();
                                        conns.fetch_add(1, Ordering::Relaxed);
                                        tokio::spawn(async move {
                                            let _ = proxy_local_tcp(h, stream, &rh, remote_port).await;
                                            conns.fetch_sub(1, Ordering::Relaxed);
                                        });
                                    }
                                    Err(e) => {
                                        *error_slot.lock().await = Some(format!("accept 失败: {e}"));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    let _ = handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
                    manager.tunnels.lock().await.remove(&rule_id);
                });
            }
            PortForwardType::Socks5 => {
                let listener = listener.expect("socks5 listener");
                tokio::spawn(async move {
                    let _keep_jump = jump_handle;
                    loop {
                        tokio::select! {
                            _ = stop_rx.changed() => break,
                            accepted = listener.accept() => {
                                match accepted {
                                    Ok((stream, _peer)) => {
                                        let h = handle.clone();
                                        let conns = active_conns.clone();
                                        conns.fetch_add(1, Ordering::Relaxed);
                                        tokio::spawn(async move {
                                            let _ = proxy_socks5(h, stream).await;
                                            conns.fetch_sub(1, Ordering::Relaxed);
                                        });
                                    }
                                    Err(e) => {
                                        *error_slot.lock().await = Some(format!("accept 失败: {e}"));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    let _ = handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
                    manager.tunnels.lock().await.remove(&rule_id);
                });
            }
            PortForwardType::Remote => {
                let rport = rule.remote_port as u32;
                let res = handle.tcpip_forward("127.0.0.1", rport).await;
                if let Err(e) = res {
                    let _ = handle
                        .disconnect(russh::Disconnect::ByApplication, "", "en")
                        .await;
                    self.tunnels.lock().await.remove(&rule_id);
                    return Err(AppError::Ssh(format!("申请远程端口转发失败 (127.0.0.1:{rport}): {e}")));
                }
                tokio::spawn(async move {
                    let _keep_jump = jump_handle;
                    let _ = stop_rx.changed().await;
                    let _ = handle.cancel_tcpip_forward("127.0.0.1", rport).await;
                    let _ = handle
                        .disconnect(russh::Disconnect::ByApplication, "", "en")
                        .await;
                    manager.tunnels.lock().await.remove(&rule_id);
                });
            }
        }

        Ok(())
    }
}

async fn proxy_local_tcp(
    handle: Arc<Handle<ClientHandler>>,
    mut local: TcpStream,
    remote_host: &str,
    remote_port: u32,
) -> AppResult<()> {
    let channel = handle
        .channel_open_direct_tcpip(remote_host, remote_port, "127.0.0.1", 0)
        .await?;
    let mut remote = channel.into_stream();
    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
    Ok(())
}

async fn proxy_socks5(handle: Arc<Handle<ClientHandler>>, mut client: TcpStream) -> AppResult<()> {
    // Greeting: VER, NMETHODS, METHODS...
    let mut header = [0u8; 2];
    client.read_exact(&mut header).await?;
    if header[0] != 0x05 {
        return Err(AppError::Message("非 SOCKS5 协议".into()));
    }
    let mut methods = vec![0u8; header[1] as usize];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        let _ = client.write_all(&[0x05, 0xFF]).await;
        return Err(AppError::Message("仅支持无认证 SOCKS5".into()));
    }
    client.write_all(&[0x05, 0x00]).await?;

    // Request: VER, CMD, RSV, ATYP, DST.ADDR, DST.PORT
    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        let _ = client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Err(AppError::Message("仅支持 SOCKS5 CONNECT".into()));
    }

    let dst_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut domain = vec![0u8; len[0] as usize];
            client.read_exact(&mut domain).await?;
            String::from_utf8(domain).map_err(|_| AppError::Message("无效域名".into()))?
        }
        0x04 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        }
        _ => {
            let _ = client
                .write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(AppError::Message("不支持的地址类型".into()));
        }
    };
    let mut port_buf = [0u8; 2];
    client.read_exact(&mut port_buf).await?;
    let dst_port = u16::from_be_bytes(port_buf) as u32;

    let channel = match handle
        .channel_open_direct_tcpip(&dst_host, dst_port, "127.0.0.1", 0)
        .await
    {
        Ok(ch) => ch,
        Err(e) => {
            let _ = client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(e.into());
        }
    };

    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    let mut remote = channel.into_stream();
    let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
    Ok(())
}
