# Changelog

All notable changes to **sshys** are documented in this file.

## [0.1.0] - 2026-12-29

### Added
- Cross-platform desktop SSH client built with Tauri v2, Vue 3, TypeScript, and Rust (`russh` / `russh-sftp`).
- Host & group management with grouped/flat view toggle, collapsible groups, inline rename, drag-and-drop move between groups, connect-all-in-group, search, and resizable/collapsible sidebar.
- OS native credential storage (macOS Keychain / Windows Credential Manager / Linux Secret Service) with `ProxyJump` and SSH private key support.
- WebGL-accelerated `xterm.js` terminal with multi-tab sessions and 6ms / 32KB micro-batched binary Tauri `Channel` streaming.
- Built-in SFTP browser supporting list, upload, download, mkdir, and delete using native OS file dialogs.
- Concurrent batch command execution with group selection and reusable snippets.
- Agentless on-demand server status monitoring (CPU, memory, disk `/`, load average, uptime, latency).
- Nine built-in themes with system light-mode auto-switch (`One Light`), independent terminal theme, per-host synced terminal theme, font, size, and cursor customization.
- Preview-and-confirm import/export for `~/.ssh/config` (`Include` + metadata comments) and read-only import from Tabby (`config.yaml` and Gitee snippets).
- End-to-end encrypted multi-device sync (`sshys-vault.enc`) with LWW + tombstone merge, four actions (merge, upload overwrite, download merge, download overwrite), and four providers: local sync folder, WebDAV, GitHub private repository, and Gitee private snippet.
- CI workflow (`.github/workflows/ci.yml`) running frontend audit/build and Rust tests/audit on push and pull requests.

### Security
- Bound stored host credentials to a connection identity digest (hostname, port, username, jump host, auth method, and effective key path); identity changes retire and clear old secrets.
- Upgraded E2EE sync envelope to v3 (`Argon2id` 64 MiB, `t=3`, `p=1` + `AES-256-GCM`) with AAD-authenticated headers, downgrade rejection, and backward decryption compatibility for legacy v2 envelopes.
- Enforced minimum master password requirements for encryption/upload/merge (12+ chars, non-all-digits, sufficient character variety).
- Added interactive SSH host key confirmation prompt (`ssh:host-key-request` / `respond_host_key`) for first-time terminal connections; batch, status, and SFTP refuse to auto-pin unknown hosts.
- Removed legacy direct-import IPC commands in favor of the preview-and-confirm import flow.
- Hardened release workflow: pinned all GitHub Actions to full commit SHAs, isolated build jobs with read-only permissions, added tests and dependency audits before packaging, generated `SHA256SUMS.txt`, and created draft releases.
- Updated `vue-tsc` to `^3.4.5`.
- Updated `.gitignore` to ignore `dist-release`, `.env*`, and private key/certificate files.
