# sshys

轻量、跨平台（**macOS / Windows / Linux**）的现代 SSH 客户端，基于 **Tauri v2 + Vue 3 + TypeScript + Rust (`russh` / `russh-sftp`)** 构建。

## 界面预览

**终端主界面：分组管理、多标签会话与 WebGL 终端**

[![终端主界面](docs/screenshots/terminal.png)](docs/screenshots/terminal.png)

<table>
  <tr>
    <td width="50%" align="center">
      <b>批量并发执行</b><br/>
      <a href="docs/screenshots/batch.png"><img src="docs/screenshots/batch.png" alt="批量并发执行" width="100%"/></a>
    </td>
    <td width="50%" align="center">
      <b>状态监控（免 Agent）</b><br/>
      <a href="docs/screenshots/status.png"><img src="docs/screenshots/status.png" alt="状态监控" width="100%"/></a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <b>SFTP 文件管理</b><br/>
      <a href="docs/screenshots/sftp.png"><img src="docs/screenshots/sftp.png" alt="SFTP 文件管理" width="100%"/></a>
    </td>
    <td width="50%" align="center">
      <b>外观与主题（9 套配色）</b><br/>
      <a href="docs/screenshots/appearance.png"><img src="docs/screenshots/appearance.png" alt="外观与主题" width="100%"/></a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <b>多端加密同步（E2EE）</b><br/>
      <a href="docs/screenshots/sync.png"><img src="docs/screenshots/sync.png" alt="多端加密同步" width="100%"/></a>
    </td>
    <td width="50%" align="center">
      <b>配置导入（预览后写入）</b><br/>
      <a href="docs/screenshots/import.png"><img src="docs/screenshots/import.png" alt="配置导入预览" width="100%"/></a>
    </td>
  </tr>
</table>

## 核心功能

- **主机与分组管理**：支持分组/平铺视图切换、分组折叠与展开、行内重命名分组、拖拽主机跨组移动、一键打开整组终端、实时搜索（别名 / IP / 分组 / 标签），以及侧边栏宽度拖拽调整与折叠。
- **存密码自动登录**：密码与私钥口令保存在系统原生凭据库（macOS Keychain / Windows Credential Manager / Linux Secret Service），不落明文配置，双击主机直接自动登录；凭据与主机地址、端口、用户名、跳板机及认证身份摘要绑定，连接身份变化后旧凭据自动失效；支持 **`ProxyJump` 跳板机** 与 **SSH 私钥**。
- **高性能交互终端**：`xterm.js` + WebGL GPU 加速，多标签页会话管理；Rust 后端通过 Tauri v2 二进制 `Channel` 做 **6ms / 32KB 微批缓冲**，兼顾低延迟与高速日志吞吐，并支持失败后按任意键快速重连。
- **SFTP 文件管理**：内置目录浏览、上传、下载、新建目录、删除（三端原生文件选择器）；下载先写入临时文件（Unix 下权限 `0600`）再原子替换，避免跟随本地符号链接。
- **批量并发执行**：按分组或单台勾选多台主机并发执行同一条命令，支持常用命令片段（Snippets），汇总每台 stdout / stderr / 退出码与耗时。
- **轻量状态监控**：无需在服务器安装任何 Agent，按需通过 SSH 采集 CPU、内存、磁盘（`/`）、Load Average、运行时间与延迟。
- **外观与主题**：内置 **9 套配色方案**（Midnight、Tokyo Night、Catppuccin Mocha、Dracula、Nord、Gruvbox Dark、Monokai、Solarized Dark、One Light），支持跟随系统浅色自动切换 `One Light`、终端独立配色、**单主机专属终端配色**（随多端同步保存），以及字体、字号、光标样式与闪烁设置。
- **配置导入 / 导出（预览后写入）**：
  - **`~/.ssh/config`**：支持 `Include` 与 `# group:` / `# tags:` / `# desc:` 注释元数据导入及安全导出（自动过滤控制字符防止指令注入）；
  - **Tabby 只读导入**：支持本地 `config.yaml` 与 **Gitee 代码片段**（`tabby-sync-config`），仅做只读解析，绝不修改原配置；自动映射分组、私钥与跳板机，跳过模板与非 SSH 项；
  - 所有导入均采用**预览与确认**流程，可选「追加（跳过重复）/ 覆盖重复主机 / 清空现有并覆盖导入」。
- **零知识多端加密同步（E2EE）**：
  - 本地使用 **`Argon2id + AES-256-GCM`** 加密为 `sshys-vault.enc`（当前信封 v3：Argon2id 64 MiB / 3 次迭代；兼容解密旧 v2 密文）；
  - 支持 **记录级 Last-Write-Wins + 软删除（Tombstone）** 合并，避免多设备覆盖丢数据；
  - 提供 4 种同步操作：**智能合并同步**、**上传覆盖远端**、**下载合并本地**、**下载覆盖本地**（高风险操作需二次确认，覆盖前自动备份本地配置）；
  - 支持 4 种可插拔通道：
    - **本地同步目录**（iCloud Drive / OneDrive / Dropbox / Syncthing）
    - **WebDAV**（坚果云 / Nextcloud / 群晖 NAS / AList）
    - **GitHub 私有仓库**（自带历史版本；同步前会校验仓库确为私有，且旧提交会保留历史密文）
    - **Gitee 代码片段**（留空片段 ID 时自动新建独立私密片段，并拦截含 Tabby 配置的片段）
  - 可自主勾选是否同时加密同步主机密码与私钥口令。

## 本地数据目录

配置与运行时数据存放于系统标准配置目录下的 `sshys/`（Unix 下目录权限 `0700`，敏感文件权限 `0600`）：

- **macOS**：`~/Library/Application Support/sshys/`
- **Windows**：`%APPDATA%\sshys\`
- **Linux**：`$XDG_CONFIG_HOME/sshys/`（默认 `~/.config/sshys/`）

目录内容：

| 文件 / 目录 | 说明 |
| --- | --- |
| `vault.json` | 主机清单、分组、命令片段与软删除记录（不含明文密码/口令） |
| `sync.json` | 同步通道非敏感配置（Token 与密码存于系统凭据库） |
| `known_hosts.json` | 已确认的 SSH 主机 SHA-256 指纹（TOFU 固定） |
| `backups/` | 覆盖导入、下载覆盖本地等高风险操作前自动生成的本地备份 |

> 界面主题、字体、侧边栏宽度与分组折叠等 UI 偏好保存在前端 `localStorage` 中；主机专属终端配色保存在 `vault.json` 并参与多端同步。

## 本地开发

环境要求：Node.js 20+（CI 使用 22）、pnpm 10+、Rust stable。

Linux 本地构建/运行需额外安装系统依赖（Ubuntu/Debian 示例）：

```bash
sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  libappindicator3-dev \
  librsvg2-dev \
  patchelf \
  libsecret-1-dev \
  pkg-config
```

常用命令：

```bash
# 安装前端依赖
pnpm install

# 启动桌面端开发模式
pnpm tauri:dev

# 类型检查并构建前端
pnpm build

# 运行 Rust 单元测试（加密 / 合并 / 凭据绑定 / 主机密钥等）
cargo test --manifest-path src-tauri/Cargo.toml

# 构建桌面端安装包
pnpm tauri:build

# 依赖安全审计
pnpm audit
(cd src-tauri && cargo audit)
```

## 项目结构

```text
.
├── .github/workflows/
│   ├── ci.yml            # push / PR 自动化检查（前端审计与构建、Rust 测试与审计）
│   └── release.yml       # tag 触发的三端打包与草稿 Release 发布
├── src/                  # Vue 3 + TypeScript 前端
│   ├── api/sshys.ts      # Tauri IPC 调用封装
│   ├── components/       # 终端、SFTP、批量执行、监控、同步、导入/导出、外观等组件
│   ├── theme/themes.ts   # 内置 9 套配色与外观偏好
│   └── types/index.ts    # 前后端数据模型类型
├── src-tauri/            # Rust + Tauri v2 后端
│   ├── src/
│   │   ├── commands.rs   # Tauri 命令入口
│   │   ├── crypto.rs     # Argon2id + AES-256-GCM 加密信封 v3（兼容 v2）
│   │   ├── ssh.rs        # russh 会话、ProxyJump、TOFU 指纹校验与微批缓冲
│   │   ├── sftp.rs       # russh-sftp 目录操作与原子下载
│   │   ├── sync.rs       # 本地目录 / WebDAV / GitHub / Gitee 同步通道
│   │   ├── ssh_config.rs # ~/.ssh/config 解析、导入与安全导出
│   │   ├── tabby.rs      # Tabby 本地与 Gitee 只读解析导入
│   │   └── vault.rs      # 本地存储、系统凭据库与身份摘要绑定
│   ├── Cargo.toml
│   └── tauri.conf.json
├── docs/
│   └── screenshots/      # README 界面预览截图
├── CHANGELOG.md
├── LICENSE
├── README.md
└── SECURITY.md
```

## CI 与三端打包（GitHub Actions）

- **持续集成**：[`.github/workflows/ci.yml`](.github/workflows/ci.yml) 在推送至 `main` / `master` 及 PR 时自动运行 `pnpm audit`、`pnpm build`、`cargo test` 与 `cargo audit`。
- **三端发布**：推送版本标签（例如 `git tag v0.1.0 && git push --tags`）后，[`.github/workflows/release.yml`](.github/workflows/release.yml) 会先执行构建、测试与依赖审计，再打包三端安装包、上传校验和并创建**草稿** Release（需维护者核验后手动发布）：
  - macOS Apple Silicon (`.dmg`)
  - macOS Intel (`.dmg`)
  - Windows (`.exe` / `.msi`)
  - Linux (`.AppImage` / `.deb`)

> 发布工作流会生成 `SHA256SUMS.txt` 并创建草稿 Release，但仓库未内置 Apple/Windows 代码签名证书。面向公众发布前，请配置平台代码签名/公证密钥并验证产物。

## 安全说明

- **本地凭据隔离与身份绑定**：`vault.json` 与 `backups/` 不含明文密码；主机密码、私钥口令与同步凭据存放在操作系统原生凭据库。凭据条目内绑定主机连接身份摘要；修改地址/端口/用户名/跳板机/认证方式/密钥，或通过篡改 `vault.json` 更换目标时，旧密码不会用于新目标，并会被清除。导入或同步覆盖时连接身份发生变化同样适用。
- **SSH 主机指纹校验（TOFU）**：交互式终端首次连接会弹窗展示服务器算法与 SHA-256 指纹，只有用户确认后才会写入 `known_hosts.json`（Unix 下权限 `0600`）；后续若指纹发生变化将立即中断连接并提示新旧指纹。批量执行、状态采集和 SFTP 在指纹未固定时不会自动信任新主机，需先通过终端确认。当前版本拒绝未经配置 CA 信任的 SSH 主机证书。
- **E2EE 多端同步（信封 v3）**：使用 `Argon2id + AES-256-GCM` 加密，信封版本与头部通过 AAD 绑定防篡改；解密后擦除内存密钥；合并时自动清理已删除主机的密码。新上传要求至少 8 个字符、非纯数字且不过度重复的主密码；旧 v2 密文仍可解密。GitHub/Gitee 同步前校验目标为私有；注意 Git 历史提交会保留旧密文，删除主机或更换主密码不会清除历史版本。
- **传输、文件与配置安全**：WebDAV 强制 `https://`（仅 `localhost` 允许 `http://`）；同步 HTTP 客户端禁用重定向且不关闭 TLS 校验；导出 `~/.ssh/config` 自动过滤控制字符防止指令注入；启用严格 Tauri CSP。SFTP 下载先写临时文件（Unix 下权限 `0600`）再原子替换，避免跟随本地符号链接；`russh` 仅启用现代加密与密钥算法。
- **发布供应链**：GitHub Actions 全部固定到完整 commit SHA；构建 job 无写入 Token，仅发布 job 拥有 `contents: write`；发布前运行测试和依赖审计，并生成 `SHA256SUMS.txt`。
- 安全漏洞报告请参阅 [SECURITY.md](SECURITY.md)。

## 开源协议

基于 [MIT License](LICENSE) 开源。
