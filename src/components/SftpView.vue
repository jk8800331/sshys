<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { confirm, open, save } from '@tauri-apps/plugin-dialog'
import {
  ArrowUp,
  Download,
  File as FileIcon,
  Folder,
  FolderPlus,
  RefreshCw,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { formatDateTime, t } from '@/i18n'
import type { HostView, SftpEntry } from '@/types'

const props = defineProps<{
  hosts: HostView[]
  selectedHostId: string | null
}>()

const hostId = ref(props.selectedHostId ?? '')
const currentPath = ref('.')
const pathInput = ref('.')
const entries = ref<SftpEntry[]>([])
const loading = ref(false)
const statusMsg = ref('')
const errorMsg = ref('')

watch(
  () => props.selectedHostId,
  (id) => {
    if (id && !hostId.value) {
      hostId.value = id
    }
  }
)

watch(hostId, () => {
  if (hostId.value) loadDir('.')
})

const currentHost = computed(() => props.hosts.find((h) => h.id === hostId.value) ?? null)

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
}

async function loadDir(dir: string) {
  if (!hostId.value) return
  loading.value = true
  errorMsg.value = ''
  statusMsg.value = ''
  try {
    const res = await api.sftpList(hostId.value, dir)
    currentPath.value = res.path
    pathInput.value = res.path
    entries.value = res.entries
  } catch (err) {
    errorMsg.value = String(err)
  } finally {
    loading.value = false
  }
}

function goParent() {
  if (currentPath.value === '/' || !currentPath.value) return
  const parts = currentPath.value.split('/').filter(Boolean)
  parts.pop()
  loadDir('/' + parts.join('/'))
}

async function handleUpload() {
  if (!hostId.value) return
  const picked = await open({ multiple: false, directory: false, title: t('sftp.uploadDialogTitle') })
  if (!picked || typeof picked !== 'string') return
  loading.value = true
  errorMsg.value = ''
  statusMsg.value = t('sftp.uploading')
  try {
    const remotePath = await api.sftpUpload(hostId.value, picked, currentPath.value)
    statusMsg.value = t('sftp.uploaded', { path: remotePath })
    await loadDir(currentPath.value)
  } catch (err) {
    errorMsg.value = String(err)
  } finally {
    loading.value = false
  }
}

async function handleDownload(entry: SftpEntry) {
  if (!hostId.value || entry.isDir) return
  const target = await save({ defaultPath: entry.name, title: t('sftp.downloadDialogTitle') })
  if (!target) return
  loading.value = true
  errorMsg.value = ''
  statusMsg.value = t('sftp.downloading', { name: entry.name })
  try {
    const bytes = await api.sftpDownload(hostId.value, entry.path, target)
    statusMsg.value = t('sftp.downloaded', { name: entry.name, size: formatSize(bytes) })
  } catch (err) {
    errorMsg.value = String(err)
  } finally {
    loading.value = false
  }
}

async function handleMkdir() {
  if (!hostId.value) return
  const dirName = window.prompt(t('sftp.mkdirPrompt'))
  if (!dirName || !dirName.trim()) return
  const remotePath =
    currentPath.value === '/' ? `/${dirName.trim()}` : `${currentPath.value}/${dirName.trim()}`
  try {
    await api.sftpMkdir(hostId.value, remotePath)
    await loadDir(currentPath.value)
  } catch (err) {
    errorMsg.value = String(err)
  }
}

async function handleDelete(entry: SftpEntry) {
  if (!hostId.value) return
  const msg = entry.isDir
    ? t('sftp.deleteConfirmDir', { name: entry.name })
    : t('sftp.deleteConfirmFile', { name: entry.name })
  if (!(await confirm(msg))) return
  try {
    await api.sftpRemove(hostId.value, entry.path, entry.isDir)
    await loadDir(currentPath.value)
  } catch (err) {
    errorMsg.value = String(err)
  }
}
</script>

<template>
  <div class="panel">
    <div class="toolbar">
      <select v-model="hostId" class="host-select">
        <option value="" disabled>{{ t('sftp.selectHostPlaceholder') }}</option>
        <option v-for="h in hosts" :key="h.id" :value="h.id">
          {{ h.name }} ({{ h.hostname }})
        </option>
      </select>

      <button class="btn" :disabled="!hostId || loading" @click="goParent" :title="t('sftp.parentDir')">
        <ArrowUp :size="14" />
      </button>

      <input
        v-model="pathInput"
        class="path-input mono"
        placeholder="/opt/app"
        @keyup.enter="loadDir(pathInput)"
      />

      <button class="btn" :disabled="!hostId || loading" @click="loadDir(pathInput)">
        <RefreshCw :size="14" :class="{ spin: loading }" /> {{ t('common.refresh') }}
      </button>
      <button class="btn" :disabled="!hostId || loading" @click="handleMkdir">
        <FolderPlus :size="14" /> {{ t('sftp.newFolder') }}
      </button>
      <button class="btn btn-primary" :disabled="!hostId || loading" @click="handleUpload">
        <Upload :size="14" /> {{ t('sftp.uploadFile') }}
      </button>
    </div>

    <div v-if="errorMsg" class="notice notice-err">{{ errorMsg }}</div>
    <div v-else-if="statusMsg" class="notice notice-ok">{{ statusMsg }}</div>

    <div v-if="!currentHost" class="empty">
      {{ t('sftp.emptyHost') }}
    </div>

    <div v-else class="table-wrap">
      <table>
        <thead>
          <tr>
            <th>{{ t('sftp.colName') }}</th>
            <th style="width: 110px">{{ t('sftp.colSize') }}</th>
            <th style="width: 180px">{{ t('sftp.colModified') }}</th>
            <th style="width: 110px; text-align: right">{{ t('sftp.colActions') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="e in entries"
            :key="e.path"
            class="row"
            @dblclick="e.isDir ? loadDir(e.path) : handleDownload(e)"
          >
            <td class="name-cell">
              <Folder v-if="e.isDir" :size="15" class="icon-dir" />
              <FileIcon v-else :size="15" class="icon-file" />
              <span class="mono">{{ e.name }}</span>
            </td>
            <td class="mono muted">{{ e.isDir ? '-' : formatSize(e.size) }}</td>
            <td class="mono muted">
              {{ e.modified ? formatDateTime(e.modified * 1000) : '-' }}
            </td>
            <td class="ops">
              <button
                v-if="!e.isDir"
                class="btn-icon"
                :title="t('sftp.download')"
                @click="handleDownload(e)"
              >
                <Download :size="14" />
              </button>
              <button class="btn-icon danger" :title="t('common.delete')" @click="handleDelete(e)">
                <Trash2 :size="14" />
              </button>
            </td>
          </tr>
          <tr v-if="!entries.length && !loading">
            <td colspan="4" class="empty-row">{{ t('sftp.emptyDir') }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
.panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 14px;
  gap: 12px;
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.host-select {
  min-width: 220px;
}

.path-input {
  flex: 1;
  min-width: 180px;
}

.notice {
  padding: 7px 12px;
  border-radius: 6px;
  font-size: 12px;
}

.notice-ok {
  background: var(--accent-soft);
  color: var(--accent);
}

.notice-err {
  background: var(--danger-soft);
  color: var(--danger);
}

.table-wrap {
  flex: 1;
  min-height: 0;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--bg-sidebar);
}

table {
  width: 100%;
  border-collapse: collapse;
}

th {
  position: sticky;
  top: 0;
  background: var(--bg-surface);
  color: var(--text-secondary);
  text-align: left;
  font-weight: 500;
  padding: 9px 12px;
  border-bottom: 1px solid var(--border);
}

td {
  padding: 8px 12px;
  border-bottom: 1px solid rgba(34, 43, 62, 0.55);
}

.row:hover {
  background: var(--bg-surface-hover);
}

.name-cell {
  display: flex;
  align-items: center;
  gap: 8px;
}

.icon-dir {
  color: var(--accent-blue);
}

.icon-file {
  color: var(--text-muted);
}

.muted {
  color: var(--text-secondary);
}

.ops {
  text-align: right;
  white-space: nowrap;
}

.ops .danger:hover {
  color: var(--danger);
}

.empty, .empty-row {
  text-align: center;
  color: var(--text-muted);
  padding: 40px 12px;
}

.spin {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}
</style>
