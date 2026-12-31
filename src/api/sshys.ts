import { Channel, invoke } from '@tauri-apps/api/core'
import type {
  BatchHostResult,
  HostStatus,
  HostTestInput,
  HostUpsertInput,
  HostView,
  ImportMode,
  ImportPreview,
  ImportResult,
  PortForwardRule,
  PortForwardStatus,
  PortForwardType,
  SftpEntry,
  Snippet,
  SyncAction,
  SyncSettings,
  SyncSummary,
  TestConnectionResult,
  TrayMenuLabels,
  TrayRecentHost,
} from '@/types'

export const api = {
  // Hosts
  listHosts: () => invoke<HostView[]>('list_hosts'),
  upsertHost: (input: HostUpsertInput) => invoke<HostView>('upsert_host', { input }),
  setHostTheme: (hostId: string, terminalTheme: string | null) =>
    invoke<HostView>('set_host_theme', { hostId, terminalTheme }),
  deleteHost: (id: string) => invoke<void>('delete_host', { id }),
  renameGroup: (oldGroup: string, newGroup: string) =>
    invoke<number>('rename_group', { oldGroup, newGroup }),
  moveHostToGroup: (hostId: string, newGroup: string) =>
    invoke<HostView>('move_host_to_group', { hostId, newGroup }),

  // Snippets
  listSnippets: () => invoke<Snippet[]>('list_snippets'),
  upsertSnippet: (payload: { id?: string | null; name: string; command: string; description: string }) =>
    invoke<Snippet>('upsert_snippet', payload),
  deleteSnippet: (id: string) => invoke<void>('delete_snippet', { id }),
  saveTerminalLog: (path: string, content: string) =>
    invoke<number>('save_terminal_log', { path, content }),

  // Port Forwarding
  listPortForwards: () => invoke<PortForwardRule[]>('list_port_forwards'),
  upsertPortForward: (payload: {
    id?: string | null
    name: string
    hostId: string
    forwardType: PortForwardType
    localPort: number
    remoteHost: string
    remotePort: number
  }) => invoke<PortForwardRule>('upsert_port_forward', payload),
  deletePortForward: (id: string) => invoke<void>('delete_port_forward', { id }),
  listPortForwardStatuses: () => invoke<PortForwardStatus[]>('list_port_forward_statuses'),
  startPortForward: (id: string) => invoke<void>('start_port_forward', { id }),
  stopPortForward: (id: string) => invoke<void>('stop_port_forward', { id }),

  // SSH config & Tabby import/export
  getDefaultSshConfigPath: () => invoke<string>('get_default_ssh_config_path'),
  previewSshConfigImport: (path?: string | null) =>
    invoke<ImportPreview>('preview_ssh_config_import', { path: path ?? null }),
  previewTabbyConfigImport: (path?: string | null) =>
    invoke<ImportPreview>('preview_tabby_config_import', { path: path ?? null }),
  previewTabbyGiteeImport: (gistUrlOrId: string, token?: string | null) =>
    invoke<ImportPreview>('preview_tabby_gitee_import', {
      gistUrlOrId,
      token: token?.trim() ? token.trim() : null,
    }),
  commitImport: (previewId: string, mode: ImportMode) =>
    invoke<ImportResult>('commit_import', { previewId, mode }),
  cancelImport: (previewId?: string | null) =>
    invoke<void>('cancel_import', { previewId: previewId ?? null }),
  exportSshConfig: () => invoke<string>('export_ssh_config'),
  getDefaultTabbyConfigPath: () => invoke<string>('get_default_tabby_config_path'),
  getDataDir: () => invoke<string>('get_data_dir'),

  // Terminal streaming (raw binary Channel)
  testHostConnection: (input: HostTestInput) =>
    invoke<TestConnectionResult>('test_host_connection', { input }),
  sshConnect: (hostId: string, cols: number, rows: number, onChunk: (chunk: Uint8Array) => void) => {
    const channel = new Channel<ArrayBuffer>()
    channel.onmessage = (msg) => {
      if (msg instanceof ArrayBuffer) {
        onChunk(new Uint8Array(msg))
      } else if (Array.isArray(msg)) {
        onChunk(new Uint8Array(msg as unknown as number[]))
      }
    }
    return invoke<string>('ssh_connect', { hostId, cols, rows, onOutput: channel })
  },
  sshWrite: (sessionId: string, data: Uint8Array) =>
    invoke<void>('ssh_write', { sessionId, data: Array.from(data) }),
  sshResize: (sessionId: string, cols: number, rows: number) =>
    invoke<void>('ssh_resize', { sessionId, cols, rows }),
  sshDisconnect: (sessionId: string) => invoke<void>('ssh_disconnect', { sessionId }),
  respondHostKey: (requestId: string, accept: boolean) =>
    invoke<void>('respond_host_key', { requestId, accept }),

  // Batch & Status
  batchExec: (hostIds: string[], command: string) =>
    invoke<BatchHostResult[]>('batch_exec', { hostIds, command }),
  fetchStatuses: (hostIds: string[]) => invoke<HostStatus[]>('fetch_statuses', { hostIds }),

  // SFTP
  sftpList: (hostId: string, remoteDir: string) =>
    invoke<{ path: string; entries: SftpEntry[] }>('sftp_list', { hostId, remoteDir }),
  sftpUpload: (hostId: string, localPath: string, remoteDir: string) =>
    invoke<string>('sftp_upload', { hostId, localPath, remoteDir }),
  sftpDownload: (hostId: string, remotePath: string, localPath: string) =>
    invoke<number>('sftp_download', { hostId, remotePath, localPath }),
  sftpRemove: (hostId: string, remotePath: string, isDir: boolean) =>
    invoke<void>('sftp_remove', { hostId, remotePath, isDir }),
  sftpMkdir: (hostId: string, remotePath: string) =>
    invoke<void>('sftp_mkdir', { hostId, remotePath }),

  // E2EE Multi-device Sync
  getSyncSettings: () => invoke<SyncSettings>('get_sync_settings'),
  saveSyncSettings: (settings: SyncSettings) => invoke<void>('save_sync_settings', { settings }),
  syncNow: (masterPassword: string) => invoke<SyncSummary>('sync_now', { masterPassword }),
  runSyncAction: (masterPassword: string, action: SyncAction) =>
    invoke<SyncSummary>('run_sync_action', { masterPassword, action }),

  // Window / System Tray
  setCloseToTray: (enabled: boolean) => invoke<void>('set_close_to_tray', { enabled }),
  updateTrayRecent: (labels: TrayMenuLabels, items: TrayRecentHost[]) =>
    invoke<void>('update_tray_recent', { labels, items }),
}
