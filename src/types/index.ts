export type AuthMethod = 'password' | 'key'

export interface HostView {
  id: string
  name: string
  group: string
  hostname: string
  port: number
  username: string
  authMethod: AuthMethod
  keyPath?: string | null
  proxyJump?: string | null
  terminalTheme?: string | null
  tags: string[]
  description: string
  hasPassword: boolean
  updatedAt: string
}

export interface HostUpsertInput {
  id?: string | null
  name: string
  group: string
  hostname: string
  port: number
  username: string
  authMethod: AuthMethod
  keyPath?: string | null
  proxyJump?: string | null
  terminalTheme?: string | null
  tags: string[]
  description: string
  password?: string | null
  keyPassphrase?: string | null
}

export interface HostTestInput {
  id?: string | null
  name: string
  hostname: string
  port: number
  username: string
  authMethod: AuthMethod
  keyPath?: string | null
  proxyJump?: string | null
  password?: string | null
  keyPassphrase?: string | null
}

export interface TestConnectionResult {
  latencyMs: number
}

export interface Snippet {
  id: string
  name: string
  command: string
  description: string
  updatedAt: string
  deleted: boolean
}

export type PortForwardType = 'local' | 'remote' | 'socks5'

export interface PortForwardRule {
  id: string
  name: string
  hostId: string
  forwardType: PortForwardType
  localPort: number
  remoteHost: string
  remotePort: number
  updatedAt: string
}

export interface PortForwardStatus {
  ruleId: string
  hostId: string
  running: boolean
  activeConns: number
  error?: string | null
}

export interface BatchHostResult {
  hostId: string
  hostName: string
  hostname: string
  ok: boolean
  exitCode?: number | null
  stdout: string
  stderr: string
  durationMs: number
  error?: string | null
}

export interface HostStatus {
  hostId: string
  hostName: string
  hostname: string
  online: boolean
  latencyMs?: number | null
  cpuPercent?: number | null
  memUsedMb?: number | null
  memTotalMb?: number | null
  memPercent?: number | null
  diskUsed?: string | null
  diskTotal?: string | null
  diskPercent?: number | null
  loadAvg?: string | null
  uptime?: string | null
  error?: string | null
  checkedAt: string
}

export interface SftpEntry {
  name: string
  path: string
  isDir: boolean
  size: number
  modified?: number | null
  permissions?: number | null
}

export type ImportMode = 'append' | 'overwrite' | 'replace'

export type ImportHostStatus = 'new' | 'conflict'

export interface ImportPreviewItem {
  name: string
  group: string
  hostname: string
  port: number
  username: string
  authMethod: AuthMethod
  keyPath?: string | null
  proxyJump?: string | null
  hasPlaintextPassword: boolean
  status: ImportHostStatus
  existingHostName?: string | null
  existingGroup?: string | null
}

export interface ImportPreview {
  previewId: string
  sourceType: 'ssh_config' | 'tabby_local' | 'tabby_gitee' | string
  source: string
  fileName: string
  existingHostCount: number
  totalParsed: number
  newCount: number
  conflictCount: number
  skippedNonSsh: number
  skippedTemplates: number
  skippedInvalid: number
  skippedDupInSource: number
  withPassword: number
  withKey: number
  withJumpHost: number
  missingPassword: number
  groups: string[]
  hasVault: boolean
  hasAuthFile: boolean
  items: ImportPreviewItem[]
}

export interface ImportResult {
  source: string
  fileName: string
  mode: ImportMode
  imported: number
  updated: number
  skippedExisting: number
  removedExisting: number
  skippedNonSsh: number
  skippedTemplates: number
  skippedInvalid: number
  skippedDupInSource: number
  withPassword: number
  withKey: number
  withJumpHost: number
  missingPassword: number
  groupsMapped: number
  hasVault: boolean
  hasAuthFile: boolean
}

export type ToastType = 'success' | 'error' | 'warning' | 'info'

export type SyncProviderConfig =
  | { type: 'none' }
  | { type: 'local'; folder_path: string }
  | { type: 'webdav'; url: string; username: string; password: string; remote_file: string }
  | { type: 'github'; owner: string; repo: string; branch: string; path: string; token: string }
  | { type: 'gitee'; gist_id: string; file_name: string; token: string }

export interface SyncSettings {
  provider: SyncProviderConfig
  syncSecrets: boolean
  saveMasterPassword?: boolean
  masterPassword?: string
  lastSyncedAt?: string | null
}

export type SyncAction = 'merge' | 'upload' | 'download_merge' | 'download_overwrite'

export interface SyncSummary {
  pulled: boolean
  pushed: boolean
  hostsTotal: number
  mergedHosts: number
  syncedAt: string
  message: string
}

export interface TerminalTab {
  tabId: string
  hostId: string
  title: string
  subtitle: string
  sessionId: string | null
  terminalTheme?: string | null
  status: 'connecting' | 'connected' | 'closed' | 'error'
  error?: string
  lazyConnect?: boolean
  pinned?: boolean
}

export interface TrayMenuLabels {
  show: string
  recent: string
  empty: string
  quit: string
}

export interface TrayRecentHost {
  id: string
  label: string
}

export type WorkspaceView = 'terminal' | 'sftp' | 'batch' | 'status'
