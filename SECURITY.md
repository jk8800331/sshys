# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in **sshys** (such as credential leakage, SSH host key verification bypass, E2EE vault weakness, or IPC privilege escalation), please **do not open a public GitHub issue** with exploit details.

Instead, report it privately via GitHub Security Advisories (Repository → **Security** → **Report a vulnerability**).

Please include:
- A clear description of the vulnerability and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected version and OS (macOS / Windows / Linux)

## Security Architecture Summary

- **OS Native Credential Storage**: Host passwords, private key passphrases, and sync provider secrets are stored per-provider in the OS keyring (macOS Keychain / Windows Credential Manager / Linux Secret Service).
- **E2EE Sync**: Before upload, `sshys-vault.enc` is encrypted locally with **Argon2id + AES-256-GCM** (envelope v2 with AAD-authenticated headers). Deleted hosts' secrets are scrubbed during merge.
- **Transport & Host Verification**: WebDAV requires `https://` (except `localhost` / `127.0.0.1`). SSH connections enforce **TOFU** SHA-256 host key pinning in `known_hosts.json` (`0600` on Unix) and abort on key mismatch.
- **Local File Permissions**: On Unix, the config directory and backups directory use `0700`, and `vault.json`, `sync.json`, and `known_hosts.json` use `0600`.
- **Content Security Policy**: Tauri CSP restricts scripts, objects, frames, and external connections.
