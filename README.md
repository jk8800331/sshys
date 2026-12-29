# sshys

轻量、跨平台（**macOS / Windows / Linux**）的现代 SSH 客户端，基于 **Tauri v2 + Vue 3 + TypeScript + Rust (`russh` / `russh-sftp`)** 构建。

## 核心功能

- **存密码自动登录**：密码与私钥口令保存在系统原生凭据库（macOS Keychain / Windows Credential Manager / Linux Secret Service），不落明文配置，双击主机直接自动登录；支持 **`ProxyJump` 跳板机** 与 **SSH 私钥**。
- **高性能交互终端**：`xterm.js` + WebGL GPU 加速，Rust 后端通过 Tauri v2 二进制 `Channel` 做 **6ms / 32KB 微批缓冲**，兼顾低延迟与高速日志吞吐。
- **SFTP 文件管理**：内置目录浏览、上传、下载、新建目录、删除（三端原生文件选择器）。
- **批量并发执行**：勾选多台主机并发执行同一条命令，支持常用命令片段（Snippets），汇总每台 stdout / stderr / 退出码与耗时。
- **轻量状态监控**：无需在服务器安装任何 Agent，按需通过 SSH 采集 CPU、内存、磁盘、Load Average、运行时间与延迟。
- **零知识多端加密同步（E2EE）**：
  - 本地使用 **`Argon2id + AES-256-GCM`** 加密为 `sshys-vault.enc`；
  - 支持 **记录级 Last-Write-Wins + 软删除（Tombstone）** 合并，避免多设备覆盖丢数据；
  - 可插拔通道：
    - **本地同步目录**（iCloud Drive / OneDrive / Dropbox / Syncthing）
    - **WebDAV**（坚果云 / Nextcloud / 群晖 NAS / AList）
    - **GitHub 私有仓库**（自带历史版本）
  - 可自主勾选是否同时加密同步主机密码与私钥口令。
- **兼容 `~/.ssh/config`**：一键导入（支持 `Include` 与 `# group:` / `# tags:` / `# desc:` 注释元数据）与导出。

## 本地开发

环境要求：Node.js 20+、pnpm、Rust stable。

```bash
# 安装前端依赖
pnpm install

# 启动桌面端开发模式
pnpm tauri:dev

# 仅校验/构建前端
pnpm build

# 运行 Rust 单元测试（加密/合并等）
cd src-tauri && cargo test
```

## 三端打包（GitHub Actions）

推送版本标签（例如 `git tag v0.1.0 && git push --tags`），仓库内的 [`.github/workflows/release.yml`](.github/workflows/release.yml) 会自动构建：
- macOS Apple Silicon (`.dmg`)
- macOS Intel (`.dmg`)
- Windows (`.exe` / `.msi`)
- Linux (`.AppImage` / `.deb`)

## 安全说明

- **本地凭据隔离**：`vault.json` 与 `backups/` 不含明文密码；主机密码、私钥口令与同步凭据按服务商分键存放在操作系统原生凭据库（macOS Keychain / Windows Credential Manager / Linux Secret Service）。
- **SSH 主机指纹校验（TOFU）**：首次连接自动记录 SHA-256 指纹到 `known_hosts.json`（Unix 下权限 `0600`）；后续若指纹发生变化将立即中断连接并提示新旧指纹。
- **E2EE 多端同步（信封 v2）**：使用 `Argon2id + AES-256-GCM` 加密，信封头通过 AAD 绑定防篡改；解密后擦除内存密钥；合并时自动清理已删除主机的密码。
- **传输与配置安全**：WebDAV 强制 `https://`（仅 `localhost` 允许 `http://`）；导出 `~/.ssh/config` 自动过滤控制字符防止指令注入；启用严格 Tauri CSP。
- 安全漏洞报告请参阅 [SECURITY.md](SECURITY.md)。
