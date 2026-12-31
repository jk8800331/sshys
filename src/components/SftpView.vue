<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { confirm, open, save } from '@tauri-apps/plugin-dialog'
import {
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Download,
  File as FileIcon,
  Folder,
  FolderPlus,
  RefreshCw,
  Trash2,
  Upload,
  X,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { formatDateTime, t } from '@/i18n'
import type { HostView, SftpEntry } from '@/types'

const props = defineProps<{
  hosts: HostView[]
  selectedHostId: string | null
  compact?: boolean
}>()

const emit = defineEmits<{
  close: []
}>()

const hostId = ref(props.selectedHostId ?? '')
const currentPath = ref('.')
const pathInput = ref('.')
const entries = ref<SftpEntry[]>([])
const loading = ref(false)
const statusMsg = ref('')
const errorMsg = ref('')
const history = ref<string[]>([])
const historyIdx = ref(-1)
const selectedPaths = ref<Set<string>>(new Set())

const canGoBack = computed(() => historyIdx.value > 0)
const canGoForward = computed(() => historyIdx.value >= 0 && historyIdx.value < history.value.length - 1)
const allSelected = computed(
  () => entries.value.length > 0 && selectedPaths.value.size === entries.value.length
)

watch(
  () => props.selectedHostId,
  (id) => {
    if (!id) return
    if (props.compact || !hostId.value) {
      hostId.value = id
    }
  }
)

watch(hostId, () => {
  history.value = []
  historyIdx.value = -1
  selectedPaths.value = new Set()
  if (hostId.value) loadDir('.')
})

const currentHost = computed(() => props.hosts.find((h) => h.id === hostId.value) ?? null)

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
}

async function loadDir(dir: string, pushHistory = true) {
  if (!hostId.value) return
  loading.value = true
  errorMsg.value = ''
  statusMsg.value = ''
  try {
    const res = await api.sftpList(hostId.value, dir)
    currentPath.value = res.path
    pathInput.value = res.path
    entries.value = res.entries
    selectedPaths.value = new Set()
    if (pushHistory) {
      const head = history.value.slice(0, historyIdx.value + 1)
      if (head[head.length - 1] !== res.path) {
        head.push(res.path)
        history.value = head
        historyIdx.value = head.length - 1
      }
    }
  } catch (err) {
    errorMsg.value = String(err)
  } finally {
    loading.value = false
  }
}

function goBack() {
  if (!canGoBack.value) return
  historyIdx.value -= 1
  loadDir(history.value[historyIdx.value], false)
}

function goForward() {
  if (!canGoForward.value) return
  historyIdx.value += 1
  loadDir(history.value[historyIdx.value], false)
}

function toggleSelectAll() {
  if (allSelected.value) {
    selectedPaths.value = new Set()
  } else {
    selectedPaths.value = new Set(entries.value.map((e) => e.path))
  }
}

function toggleSelect(path: string) {
  const next = new Set(selectedPaths.value)
  if (next.has(path)) next.delete(path)
  else next.add(path)
  selectedPaths.value = next
}

async function handleBatchDelete() {
  if (!hostId.value || !selectedPaths.value.size) return
  const targets = entries.value.filter((e) => selectedPaths.value.has(e.path))
  if (!(await confirm(t('sftp.batchDeleteConfirm', { count: targets.length })))) return
  loading.value = true
  errorMsg.value = ''
  try {
    for (const item of targets) {
      await api.sftpRemove(hostId.value, item.path, item.isDir)
    }
    await loadDir(currentPath.value, false)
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
  <div class="panel" :class="{ 'panel-compact': compact }">
    <div v-if="compact" class="compact-header">
      <div class="compact-title">
        <span class="compact-badge">SFTP</span>
        <span class="compact-host mono">{{ currentHost?.name ?? t('sftp.emptyHost') }}</span>
      </div>
      <button class="btn-icon" :title="t('common.close')" @click="emit('close')">
        <X :size="14" />
      </button>
    </div>

    <div class="toolbar">
      <select v-if="!compact" v-model="hostId" class="host-select">
        <option value="" disabled>{{ t('sftp.selectHostPlaceholder') }}</option>
        <option v-for="h in hosts" :key="h.id" :value="h.id">
          {{ h.name }} ({{ h.hostname }})
        </option>
      </select>

      <button class="btn" :disabled="!canGoBack || loading" :title="t('sftp.back')" @click="goBack">
        <ArrowLeft :size="14" />
      </button>
      <button class="btn" :disabled="!canGoForward || loading" :title="t('sftp.forward')" @click="goForward">
        <ArrowRight :size="14" />
      </button>
      <button class="btn" :disabled="!hostId || loading" @click="goParent" :title="t('sftp.parentDir')">
        <ArrowUp :size="14" />
      </button>

      <input
        v-model="pathInput"
        class="path-input mono"
        placeholder="/opt/app"
        @keyup.enter="loadDir(pathInput)"
      />

      <button class="btn" :disabled="!hostId || loading" :title="t('common.refresh')" @click="loadDir(pathInput, false)">
        <RefreshCw :size="14" :class="{ spin: loading }" />
        <span v-if="!compact">{{ t('common.refresh') }}</span>
      </button>
      <button class="btn" :disabled="!hostId || loading" :title="t('sftp.newFolder')" @click="handleMkdir">
        <FolderPlus :size="14" />
        <span v-if="!compact">{{ t('sftp.newFolder') }}</span>
      </button>
      <button
        v-if="selectedPaths.size > 0"
        class="btn btn-danger"
        :disabled="loading"
        @click="handleBatchDelete"
      >
        <Trash2 :size="14" /> {{ t('sftp.batchDelete', { count: selectedPaths.size }) }}
      </button>
      <button class="btn btn-primary" :disabled="!hostId || loading" :title="t('sftp.uploadFile')" @click="handleUpload">
        <Upload :size="14" />
        <span v-if="!compact">{{ t('sftp.uploadFile') }}</span>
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
            <th style="width: 34px">
              <input
                type="checkbox"
                :checked="allSelected"
                :title="t('sftp.selectAll')"
                @change="toggleSelectAll"
              />
            </th>
            <th>{{ t('sftp.colName') }}</th>
            <th v-if="!compact" style="width: 110px">{{ t('sftp.colSize') }}</th>
            <th v-if="!compact" style="width: 180px">{{ t('sftp.colModified') }}</th>
            <th style="width: 84px; text-align: right">{{ t('sftp.colActions') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="e in entries"
            :key="e.path"
            class="row"
            @dblclick="e.isDir ? loadDir(e.path) : handleDownload(e)"
          >
            <td>
              <input
                type="checkbox"
                :checked="selectedPaths.has(e.path)"
                @change="toggleSelect(e.path)"
                @dblclick.stop
              />
            </td>
            <td class="name-cell">
              <Folder v-if="e.isDir" :size="15" class="icon-dir" />
              <FileIcon v-else :size="15" class="icon-file" />
              <span class="mono">{{ e.name }}</span>
            </td>
            <td v-if="!compact" class="mono muted">{{ e.isDir ? '-' : formatSize(e.size) }}</td>
            <td v-if="!compact" class="mono muted">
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
            <td :colspan="compact ? 3 : 5" class="empty-row">{{ t('sftp.emptyDir') }}</td>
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

.panel-compact {
  padding: 10px;
  gap: 8px;
}

.compact-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border);
}

.compact-title {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.compact-badge {
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.06em;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
  flex-shrink: 0;
}

.compact-host {
  font-size: 12px;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.panel-compact .toolbar {
  gap: 5px;
}

.panel-compact .btn {
  padding: 5px 7px;
}

.host-select {
  min-width: 220px;
}

.path-input {
  flex: 1;
  min-width: 180px;
}

.panel-compact .path-input {
  min-width: 80px;
  padding: 5px 7px;
  font-size: 11.5px;
}

.notice {
  padding: 7px 12px;
  border-radius: 7px;
  font-size: 12px;
  border-left: 3px solid transparent;
}

.notice-ok {
  background: var(--accent-soft);
  color: var(--accent);
  border-left-color: var(--accent);
}

.notice-err {
  background: var(--danger-soft);
  color: var(--danger);
  border-left-color: var(--danger);
}

.table-wrap {
  flex: 1;
  min-height: 0;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-sidebar);
  box-shadow: inset 0 1px 0 color-mix(in srgb, var(--text-primary) 5%, transparent);
}

table {
  width: 100%;
  border-collapse: collapse;
}

th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--bg-surface);
  color: var(--text-secondary);
  text-align: left;
  font-weight: 500;
  font-size: 11.5px;
  letter-spacing: 0.02em;
  padding: 9px 12px;
  border-bottom: 1px solid var(--border);
}

td {
  padding: 8px 12px;
  border-bottom: 1px solid var(--border);
}

tr:last-child td {
  border-bottom: none;
}

.row:hover {
  background: color-mix(in srgb, var(--bg-surface-hover) 60%, transparent);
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
