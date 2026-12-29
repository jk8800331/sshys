use std::path::Path;

use russh_sftp::client::SftpSession;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::model::{HostEntry, SftpEntry};
use crate::ssh::{connect_host, ConnectedSession};

async fn open_sftp(host: &HostEntry, all_hosts: &[HostEntry]) -> AppResult<(ConnectedSession, SftpSession)> {
    let connected = connect_host(host, all_hosts, None).await?;
    let channel = match connected.handle.channel_open_session().await {
        Ok(ch) => ch,
        Err(e) => {
            connected.disconnect().await;
            return Err(e.into());
        }
    };
    if let Err(e) = channel.request_subsystem(true, "sftp").await {
        connected.disconnect().await;
        return Err(AppError::Sftp(format!("启动 SFTP 子系统失败: {e}")));
    }
    let sftp = match SftpSession::new(channel.into_stream()).await {
        Ok(s) => s,
        Err(e) => {
            connected.disconnect().await;
            return Err(AppError::Sftp(format!("初始化 SFTP 会话失败: {e}")));
        }
    };
    Ok((connected, sftp))
}

fn is_bad_control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

fn join_remote(dir: &str, name: &str) -> String {
    let base = if dir.is_empty() { "/" } else { dir };
    if base.ends_with('/') {
        format!("{base}{name}")
    } else {
        format!("{base}/{name}")
    }
}

fn validate_remote_name(name: &str) -> AppResult<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(is_bad_control)
    {
        return Err(AppError::Sftp("非法的远端文件或目录名".into()));
    }
    Ok(())
}

fn validate_remote_path(path: &str) -> AppResult<()> {
    if path.is_empty() || path.chars().any(is_bad_control) || path.contains('\\') {
        return Err(AppError::Sftp("非法的远端路径".into()));
    }
    for seg in path.split('/') {
        if seg == ".." {
            return Err(AppError::Sftp("远端路径不允许包含 ..".into()));
        }
    }
    Ok(())
}

pub async fn list_dir(host: &HostEntry, all_hosts: &[HostEntry], remote_dir: &str) -> AppResult<(String, Vec<SftpEntry>)> {
    let target = if remote_dir.trim().is_empty() { "." } else { remote_dir.trim() };
    validate_remote_path(target)?;

    let (connected, sftp) = open_sftp(host, all_hosts).await?;
    let resolved = match sftp.canonicalize(target).await {
        Ok(p) => p,
        Err(e) if target == "." => {
            let _ = e;
            ".".to_string()
        }
        Err(e) => {
            let _ = sftp.close().await;
            connected.disconnect().await;
            return Err(AppError::Sftp(format!("解析目录 [{target}] 失败: {e}")));
        }
    };

    let entries = match sftp.read_dir(&resolved).await {
        Ok(e) => e,
        Err(e) => {
            let _ = sftp.close().await;
            connected.disconnect().await;
            return Err(AppError::Sftp(format!("读取目录 [{resolved}] 失败: {e}")));
        }
    };

    let mut list: Vec<SftpEntry> = entries
        .into_iter()
        .filter(|e| {
            let n = e.file_name();
            n != "." && n != ".."
        })
        .map(|e| {
            let meta = e.metadata();
            let name = e.file_name();
            let is_dir = meta.is_dir();
            SftpEntry {
                path: join_remote(&resolved, &name),
                name,
                is_dir,
                size: meta.size.unwrap_or(0),
                modified: meta.mtime.map(|m| m as u64),
                permissions: meta.permissions,
            }
        })
        .collect();

    list.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));

    let _ = sftp.close().await;
    connected.disconnect().await;
    Ok((resolved, list))
}

pub async fn upload_file(host: &HostEntry, all_hosts: &[HostEntry], local_path: &str, remote_dir: &str) -> AppResult<String> {
    let dir = if remote_dir.trim().is_empty() { "." } else { remote_dir.trim() };
    validate_remote_path(dir)?;

    let lp = Path::new(local_path);
    if !lp.is_file() {
        return Err(AppError::Sftp(format!("本地文件不存在: {local_path}")));
    }
    let file_name = lp
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::Sftp("无法解析本地文件名".into()))?;
    validate_remote_name(file_name)?;
    let remote_path = join_remote(dir, file_name);

    let (connected, sftp) = open_sftp(host, all_hosts).await?;
    let mut local_file = tokio::fs::File::open(lp).await?;
    let mut remote_file = match sftp.create(&remote_path).await {
        Ok(f) => f,
        Err(e) => {
            let _ = sftp.close().await;
            connected.disconnect().await;
            return Err(AppError::Sftp(format!("创建远端文件 [{remote_path}] 失败: {e}")));
        }
    };

    let mut buf = vec![0u8; 64 * 1024];
    let transfer_res: AppResult<()> = async {
        loop {
            let n = local_file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            remote_file
                .write_all(&buf[..n])
                .await
                .map_err(|e| AppError::Sftp(format!("上传写入失败: {e}")))?;
        }
        remote_file
            .flush()
            .await
            .map_err(|e| AppError::Sftp(format!("远端文件刷新失败: {e}")))?;
        Ok(())
    }
    .await;

    let _ = sftp.close().await;
    connected.disconnect().await;
    transfer_res?;
    Ok(remote_path)
}

pub async fn download_file(host: &HostEntry, all_hosts: &[HostEntry], remote_path: &str, local_path: &str) -> AppResult<u64> {
    validate_remote_path(remote_path)?;
    let target_path = Path::new(local_path);
    let Some(file_name) = target_path.file_name().and_then(|name| name.to_str()) else {
        return Err(AppError::Sftp("非法的本地下载路径".into()));
    };
    if local_path.trim().is_empty() || file_name.is_empty() {
        return Err(AppError::Sftp("非法的本地下载路径".into()));
    }
    let parent = target_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    // Download to a fresh private temp file and only then replace the target.
    // On Unix, rename replaces a symlink itself rather than following it, so a
    // local attacker cannot win a symlink-swap race between check and write.
    let temp_path = parent.join(format!(".{file_name}.sshys-download-{}", Uuid::new_v4()));

    let (connected, sftp) = open_sftp(host, all_hosts).await?;
    let mut remote_file = match sftp.open(remote_path).await {
        Ok(f) => f,
        Err(e) => {
            let _ = sftp.close().await;
            connected.disconnect().await;
            return Err(AppError::Sftp(format!("打开远端文件 [{remote_path}] 失败: {e}")));
        }
    };
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        options.mode(0o600);
    }
    let mut local_file = match options.open(&temp_path).await {
        Ok(f) => f,
        Err(e) => {
            let _ = sftp.close().await;
            connected.disconnect().await;
            return Err(e.into());
        }
    };

    let mut total: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];
    let transfer_res: AppResult<()> = async {
        loop {
            let n = remote_file
                .read(&mut buf)
                .await
                .map_err(|e| AppError::Sftp(format!("下载读取失败: {e}")))?;
            if n == 0 {
                break;
            }
            local_file.write_all(&buf[..n]).await?;
            total += n as u64;
        }
        local_file.flush().await?;
        Ok(())
    }
    .await;

    drop(local_file);
    let _ = sftp.close().await;
    connected.disconnect().await;
    if let Err(e) = transfer_res {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(e);
    }

    if let Err(rename_err) = tokio::fs::rename(&temp_path, target_path).await {
        #[cfg(windows)]
        {
            // Windows rename may refuse to replace an existing file. Only remove
            // a confirmed regular, non-symlink target before retrying.
            match tokio::fs::symlink_metadata(target_path).await {
                Ok(meta) if meta.file_type().is_file() && !meta.file_type().is_symlink() => {
                    if let Err(e) = tokio::fs::remove_file(target_path).await {
                        let _ = tokio::fs::remove_file(&temp_path).await;
                        return Err(e.into());
                    }
                    if let Err(e) = tokio::fs::rename(&temp_path, target_path).await {
                        let _ = tokio::fs::remove_file(&temp_path).await;
                        return Err(e.into());
                    }
                }
                Ok(_) => {
                    let _ = tokio::fs::remove_file(&temp_path).await;
                    return Err(AppError::Sftp(
                        "拒绝覆盖非普通文件或符号链接目标".into(),
                    ));
                }
                Err(_) => {
                    let _ = tokio::fs::remove_file(&temp_path).await;
                    return Err(rename_err.into());
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(rename_err.into());
        }
    }
    Ok(total)
}

pub async fn remove_entry(host: &HostEntry, all_hosts: &[HostEntry], remote_path: &str, is_dir: bool) -> AppResult<()> {
    validate_remote_path(remote_path)?;
    if matches!(remote_path.trim(), "/" | "." | "..") {
        return Err(AppError::Sftp("禁止删除根目录或相对路径".into()));
    }
    let (connected, sftp) = open_sftp(host, all_hosts).await?;
    let res = if is_dir {
        sftp.remove_dir(remote_path).await
    } else {
        sftp.remove_file(remote_path).await
    };
    let _ = sftp.close().await;
    connected.disconnect().await;
    res.map_err(|e| AppError::Sftp(format!("删除失败: {e}")))
}

pub async fn make_dir(host: &HostEntry, all_hosts: &[HostEntry], remote_path: &str) -> AppResult<()> {
    let trimmed = remote_path.trim_end_matches('/');
    validate_remote_path(trimmed)?;
    let name = trimmed
        .rsplit('/')
        .next()
        .ok_or_else(|| AppError::Sftp("非法的目录路径".into()))?;
    validate_remote_name(name)?;
    let (connected, sftp) = open_sftp(host, all_hosts).await?;
    let res = sftp.create_dir(trimmed).await;
    let _ = sftp.close().await;
    connected.disconnect().await;
    res.map_err(|e| AppError::Sftp(format!("创建目录失败: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_path_rejects_traversal_and_control_chars() {
        assert!(validate_remote_path("/opt/app/data").is_ok());
        assert!(validate_remote_path("/opt/../etc/passwd").is_err());
        assert!(validate_remote_path("/opt/app\nrm").is_err());
        assert!(validate_remote_path("/opt\\app").is_err());
        assert!(validate_remote_name("file.txt").is_ok());
        assert!(validate_remote_name("../evil").is_err());
        assert!(validate_remote_name("a/b").is_err());
    }
}
