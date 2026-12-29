# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in **sshys** (such as credential leakage, SSH host key verification bypass, E2EE vault weakness, or IPC privilege escalation), please **do not open a public GitHub issue** with exploit details.

Instead, report it privately via GitHub Security Advisories (Repository → **Security** → **Report a vulnerability**).

Please include:
- A clear description of the vulnerability and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected version and OS (macOS / Windows / Linux)

## Security Architecture Summary

- **OS Native Credential Storage**: Host passwords, private key passphrases, and sync provider secrets are stored per-provider in the OS keyring (macOS Keychain / Windows Credential Manager / Linux Secret Service). Host credentials are bound to a digest of the connection identity (hostname, port, username, jump host, auth method and effective key path). Editing an endpoint or tampering with `vault.json` cannot reuse an old credential against a new target; identity changes clear the old secrets.
- **E2EE Sync**: New uploads use envelope v3 with **Argon2id (64 MiB, t=3, p=1) + AES-256-GCM** and AAD-authenticated headers. Legacy v2 envelopes remain decryptable. Encrypting/uploading/merging requires a non-empty master password of at least 12 characters, not all digits, with sufficient character variety; decrypt-only operations remain compatible with older passwords. GitHub repositories and Gitee gists are checked to be private before sync. GitHub sync history retains prior ciphertext commits: deleting a host or changing the master password does not erase remote history.
- **Transport & Host Verification**: WebDAV requires `https://` (except `localhost` / `127.0.0.1`); sync HTTP clients reject redirects and never disable TLS verification. SSH connections enforce **TOFU** SHA-256 host key pinning in `known_hosts.json` (`0600` on Unix), abort on key mismatch, and reject host certificates unless a CA trust policy is explicitly implemented. An interactive terminal connection asks the user to confirm the SHA-256 fingerprint before first use; batch/status/SFTP operations refuse to auto-pin an unknown key and require the host to be confirmed through the terminal first. `russh` is configured with modern algorithms only (legacy CBC/SHA-1 and compression disabled).
- **Local File Permissions & Safe Writes**: On Unix, the config directory and `backups/` directory use `0700`, and `vault.json`, `sync.json`, and `known_hosts.json` use `0600`. Sensitive writes and SFTP downloads write to a fresh temp file (`0600` on Unix) before atomic rename to avoid following pre-existing symlinks.
- **Content Security Policy**: Tauri CSP restricts scripts, objects, frames, and external connections.
- **Release Pipeline**: GitHub Actions are pinned to full commit SHAs. Build jobs have read-only repository permissions and no write token; only a separate publish job receives `contents: write`. Tests and dependency audits run before packaging, and the release job creates a draft release with per-artifact SHA-256 checksums. Platform code-signing/notarization certificates are deployment-specific and are not bundled in the repository; configure and verify them before publishing production binaries.
