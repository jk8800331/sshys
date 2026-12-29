<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle,
  Cloud,
  CloudDownload,
  CloudUpload,
  FolderOpen,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  X,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { formatDateTime, t } from '@/i18n'
import type { SyncAction, SyncProviderConfig, SyncSettings, SyncSummary, ToastType } from '@/types'

const props = defineProps<{
  visible: boolean
  hostCount: number
}>()

const emit = defineEmits<{
  close: []
  synced: [summary: SyncSummary]
  notify: [text: string, type: ToastType]
}>()

const providerType = ref<SyncProviderConfig['type']>('none')
const folderPath = ref('')
const webdavUrl = ref('')
const webdavUser = ref('')
const webdavPass = ref('')
const webdavFile = ref('sshys-vault.enc')
const ghOwner = ref('')
const ghRepo = ref('')
const ghBranch = ref('main')
const ghPath = ref('sshys-vault.enc')
const ghToken = ref('')
const giteeGistId = ref('')
const giteeFile = ref('sshys-vault.enc')
const giteeToken = ref('')
const syncSecrets = ref(true)
const saveMasterPassword = ref(false)
const masterPassword = ref('')
const lastSyncedAt = ref<string | null>(null)

const SECRET_MASK = '••••••••'
const loadedWebdavUrl = ref('')
const loadedGhTarget = ref('')
const loadedGiteeGistId = ref('')

const busy = ref(false)
const busyAction = ref<SyncAction | 'save' | null>(null)
const pendingConfirm = ref<'upload' | 'download_overwrite' | null>(null)
const overwriteConfirmed = ref(false)
const msg = ref('')
const err = ref('')

function clearSecretsFromMemory() {
  masterPassword.value = ''
  webdavPass.value = ''
  ghToken.value = ''
  giteeToken.value = ''
}

function clearPendingConfirm() {
  pendingConfirm.value = null
  overwriteConfirmed.value = false
}

function masterPasswordIssue(action: SyncAction): string | null {
  const password = masterPassword.value
  if (!password) return t('sync.mpwRequired')
  if (password === SECRET_MASK && saveMasterPassword.value) return null
  if (action === 'upload' || action === 'merge') {
    const chars = Array.from(password)
    if (chars.length < 8) return t('sync.mpwTooShort')
    if (/^\d+$/.test(password)) return t('sync.mpwDigitsOnly')
    if (new Set(chars).size < 6) return t('sync.mpwLowEntropy')
  }
  return null
}

watch(providerType, clearPendingConfirm)

watch(saveMasterPassword, (saved) => {
  if (!saved && masterPassword.value === SECRET_MASK) {
    masterPassword.value = ''
  }
})

watch(webdavUrl, (next) => {
  clearPendingConfirm()
  if (loadedWebdavUrl.value && next.trim() !== loadedWebdavUrl.value && webdavPass.value === SECRET_MASK) {
    webdavPass.value = ''
  }
})

watch([ghOwner, ghRepo], ([o, r]) => {
  clearPendingConfirm()
  const cur = `${o.trim().toLowerCase()}/${r.trim().toLowerCase()}`
  if (loadedGhTarget.value && cur !== loadedGhTarget.value && ghToken.value === SECRET_MASK) {
    ghToken.value = ''
  }
})

function extractGiteeIdForCompare(raw: string): string {
  const s = raw.trim()
  if (!s) return ''
  try {
    const u = new URL(s)
    if (u.protocol === 'https:' && u.hostname.toLowerCase() === 'gitee.com') {
      const segs = u.pathname.split('/').filter(Boolean)
      if (segs.length >= 2 && segs[0] === 'codes') return segs[1]
      if (segs.length >= 3 && (segs[1] === 'codes' || segs[1] === 'gists')) return segs[2]
      if (segs.length >= 4 && segs[0] === 'api' && segs[1] === 'v5' && segs[2] === 'gists') return segs[3]
    }
  } catch {
    // Plain ID
  }
  return s
}

watch(giteeGistId, (next) => {
  clearPendingConfirm()
  const cur = extractGiteeIdForCompare(next)
  if (cur && cur !== loadedGiteeGistId.value && giteeToken.value === SECRET_MASK) {
    giteeToken.value = ''
  }
})

function handleClose() {
  if (busy.value) return
  clearPendingConfirm()
  clearSecretsFromMemory()
  emit('close')
}

function handleKeydown(e: KeyboardEvent) {
  if (!props.visible || e.key !== 'Escape' || busy.value) return
  if (pendingConfirm.value) {
    clearPendingConfirm()
  } else {
    handleClose()
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown))

watch(
  () => props.visible,
  async (v) => {
    if (!v) {
      clearPendingConfirm()
      clearSecretsFromMemory()
      return
    }
    clearPendingConfirm()
    msg.value = ''
    err.value = ''
    loadedWebdavUrl.value = ''
    loadedGhTarget.value = ''
    loadedGiteeGistId.value = ''
    try {
      const s = await api.getSyncSettings()
      syncSecrets.value = s.syncSecrets
      saveMasterPassword.value = Boolean(s.saveMasterPassword)
      masterPassword.value = s.masterPassword || ''
      lastSyncedAt.value = s.lastSyncedAt ?? null
      providerType.value = s.provider.type
      if (s.provider.type === 'local') {
        folderPath.value = s.provider.folder_path
      } else if (s.provider.type === 'webdav') {
        webdavUrl.value = s.provider.url
        loadedWebdavUrl.value = s.provider.url.trim()
        webdavUser.value = s.provider.username
        webdavPass.value = s.provider.password
        webdavFile.value = s.provider.remote_file
      } else if (s.provider.type === 'github') {
        ghOwner.value = s.provider.owner
        ghRepo.value = s.provider.repo
        loadedGhTarget.value = `${s.provider.owner.trim().toLowerCase()}/${s.provider.repo.trim().toLowerCase()}`
        ghBranch.value = s.provider.branch
        ghPath.value = s.provider.path
        ghToken.value = s.provider.token
      } else if (s.provider.type === 'gitee') {
        giteeGistId.value = s.provider.gist_id
        loadedGiteeGistId.value = s.provider.gist_id.trim()
        giteeFile.value = s.provider.file_name || 'sshys-vault.enc'
        giteeToken.value = s.provider.token
      }
    } catch (e) {
      const text = String(e)
      err.value = text
      emit('notify', t('sync.errLoad', { error: text }), 'error')
    }
  }
)

function buildSettings(): SyncSettings {
  let provider: SyncProviderConfig = { type: 'none' }
  if (providerType.value === 'local') {
    provider = { type: 'local', folder_path: folderPath.value.trim() }
  } else if (providerType.value === 'webdav') {
    provider = {
      type: 'webdav',
      url: webdavUrl.value.trim(),
      username: webdavUser.value.trim(),
      password: webdavPass.value,
      remote_file: webdavFile.value.trim() || 'sshys-vault.enc',
    }
  } else if (providerType.value === 'github') {
    provider = {
      type: 'github',
      owner: ghOwner.value.trim(),
      repo: ghRepo.value.trim(),
      branch: ghBranch.value.trim() || 'main',
      path: ghPath.value.trim() || 'sshys-vault.enc',
      token: ghToken.value,
    }
  } else if (providerType.value === 'gitee') {
    provider = {
      type: 'gitee',
      gist_id: giteeGistId.value.trim(),
      file_name: giteeFile.value.trim() || 'sshys-vault.enc',
      token: giteeToken.value,
    }
  }
  return {
    provider,
    syncSecrets: syncSecrets.value,
    saveMasterPassword: providerType.value !== 'none' && saveMasterPassword.value,
    masterPassword:
      providerType.value !== 'none' && saveMasterPassword.value ? masterPassword.value : '',
    lastSyncedAt: lastSyncedAt.value,
  }
}

async function pickFolder() {
  try {
    const dir = await open({
      directory: true,
      multiple: false,
      title: t('sync.pickFolderTitle'),
    })
    if (typeof dir === 'string') folderPath.value = dir
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', t('sync.errPickFolder', { error: text }), 'error')
  }
}

async function refreshSyncState() {
  const updated = await api.getSyncSettings()
  saveMasterPassword.value = Boolean(updated.saveMasterPassword)
  masterPassword.value = updated.masterPassword || ''
  if (updated.provider.type === 'gitee') {
    giteeGistId.value = updated.provider.gist_id
    loadedGiteeGistId.value = updated.provider.gist_id.trim()
    giteeFile.value = updated.provider.file_name
    giteeToken.value = updated.provider.token
  }
}

async function saveOnly() {
  busy.value = true
  busyAction.value = 'save'
  err.value = ''
  msg.value = ''
  try {
    await api.saveSyncSettings(buildSettings())
    if (providerType.value === 'webdav') loadedWebdavUrl.value = webdavUrl.value.trim()
    if (providerType.value === 'github') {
      loadedGhTarget.value = `${ghOwner.value.trim().toLowerCase()}/${ghRepo.value.trim().toLowerCase()}`
    }
    await refreshSyncState()
    const text = t('sync.savedToast')
    msg.value = text
    emit('notify', text, 'success')
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', t('sync.errSave', { error: text }), 'error')
  } finally {
    busy.value = false
    busyAction.value = null
  }
}

function requestAction(action: SyncAction) {
  err.value = ''
  msg.value = ''
  const issue = masterPasswordIssue(action)
  if (issue) {
    const text = issue
    err.value = text
    emit('notify', text, 'warning')
    return
  }
  if (action === 'upload' || action === 'download_overwrite') {
    pendingConfirm.value = action
    overwriteConfirmed.value = false
    return
  }
  void runAction(action)
}

async function runAction(action: SyncAction) {
  const issue = masterPasswordIssue(action)
  if (issue) {
    const text = issue
    err.value = text
    emit('notify', text, 'warning')
    return
  }
  const mpw = masterPassword.value
  let savedSettingsOk = false
  let refreshed = false
  clearPendingConfirm()
  busy.value = true
  busyAction.value = action
  err.value = ''
  msg.value = ''
  try {
    await api.saveSyncSettings(buildSettings())
    savedSettingsOk = true
    if (providerType.value === 'webdav') loadedWebdavUrl.value = webdavUrl.value.trim()
    if (providerType.value === 'github') {
      loadedGhTarget.value = `${ghOwner.value.trim().toLowerCase()}/${ghRepo.value.trim().toLowerCase()}`
    }
    if (providerType.value === 'gitee') {
      loadedGiteeGistId.value = extractGiteeIdForCompare(giteeGistId.value)
    }
    const summary = await api.runSyncAction(mpw, action)
    lastSyncedAt.value = summary.syncedAt
    await refreshSyncState()
    refreshed = true
    msg.value = summary.message
    emit('synced', summary)
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', t('sync.errAction', { error: text }), 'error')
  } finally {
    if (saveMasterPassword.value && savedSettingsOk && !refreshed) {
      await refreshSyncState().catch(() => {
        masterPassword.value = ''
      })
    } else if (!saveMasterPassword.value) {
      masterPassword.value = ''
    }
    busy.value = false
    busyAction.value = null
  }
}
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="handleClose">
    <div class="modal-card sync-card">
      <div class="modal-header">
        <div style="display: flex; align-items: center; gap: 8px">
          <Cloud :size="16" style="color: var(--accent-blue)" />
          <h3>{{ t('sync.title') }}</h3>
        </div>
        <button class="btn-icon" :disabled="busy" :title="t('common.close')" @click="handleClose">
          <X :size="16" />
        </button>
      </div>

      <div class="modal-body">
        <div class="e2ee-note">
          <ShieldCheck :size="16" style="flex-shrink: 0; margin-top: 1px" />
          <span>{{ t('sync.e2eeLead') }}<strong>Argon2id + AES-256-GCM</strong>{{ t('sync.e2eeMid') }}<code>sshys-vault.enc</code>{{ t('sync.e2eeEnd') }}</span>
        </div>
        <div class="hint" style="margin: -4px 0 12px">
          {{ t('sync.privacyHint') }}
        </div>

        <div class="field">
          <label>{{ t('sync.providerLabel') }}</label>
          <select v-model="providerType">
            <option value="none">{{ t('sync.providerNone') }}</option>
            <option value="local">{{ t('sync.providerLocal') }}</option>
            <option value="webdav">{{ t('sync.providerWebdav') }}</option>
            <option value="github">{{ t('sync.providerGithub') }}</option>
            <option value="gitee">{{ t('sync.providerGitee') }}</option>
          </select>
        </div>

        <template v-if="providerType === 'local'">
          <div class="field">
            <label>{{ t('sync.localFolderLabel') }}</label>
            <div style="display: flex; gap: 8px">
              <input v-model="folderPath" style="flex: 1" class="mono" :placeholder="t('sync.localFolderPlaceholder')" />
              <button class="btn" @click="pickFolder"><FolderOpen :size="14" /> {{ t('common.select') }}</button>
            </div>
          </div>
        </template>

        <template v-if="providerType === 'webdav'">
          <div class="field">
            <label>{{ t('sync.webdavUrlLabel') }}</label>
            <input v-model="webdavUrl" class="mono" placeholder="https://dav.jianguoyun.com/dav/sshys" />
          </div>
          <div class="field-grid">
            <div class="field">
              <label>{{ t('sync.webdavUserLabel') }}</label>
              <input v-model="webdavUser" :placeholder="t('sync.webdavUserPlaceholder')" />
            </div>
            <div class="field">
              <label>{{ t('sync.webdavPassLabel') }}</label>
              <input v-model="webdavPass" type="password" :placeholder="t('sync.webdavPassPlaceholder')" />
            </div>
          </div>
          <div class="field">
            <label>{{ t('sync.remoteFileLabel') }}</label>
            <input v-model="webdavFile" class="mono" placeholder="sshys-vault.enc" />
          </div>
        </template>

        <template v-if="providerType === 'github'">
          <div class="field-grid">
            <div class="field">
              <label>{{ t('sync.ghOwnerLabel') }}</label>
              <input v-model="ghOwner" class="mono" placeholder="your-name" />
            </div>
            <div class="field">
              <label>{{ t('sync.ghRepoLabel') }}</label>
              <input v-model="ghRepo" class="mono" placeholder="sshys-vault" />
            </div>
          </div>
          <div class="field-grid">
            <div class="field">
              <label>{{ t('sync.ghBranchLabel') }}</label>
              <input v-model="ghBranch" class="mono" placeholder="main" />
            </div>
            <div class="field">
              <label>{{ t('sync.ghPathLabel') }}</label>
              <input v-model="ghPath" class="mono" placeholder="sshys-vault.enc" />
            </div>
          </div>
          <div class="field">
            <label>{{ t('sync.ghTokenLabel') }}</label>
            <input v-model="ghToken" type="password" class="mono" placeholder="ghp_..." />
          </div>
        </template>

        <template v-if="providerType === 'gitee'">
          <div class="hint" style="line-height: 1.5">
            {{ t('sync.giteeHintLead') }}<strong>{{ t('sync.giteeHintStrong') }}</strong>{{ t('sync.giteeHintEnd') }}
          </div>
          <div class="field-grid">
            <div class="field">
              <label>{{ t('sync.giteeGistIdLabel') }}</label>
              <input v-model="giteeGistId" class="mono" :placeholder="t('sync.giteeGistIdPlaceholder')" />
            </div>
            <div class="field">
              <label>{{ t('sync.remoteFileLabel') }}</label>
              <input v-model="giteeFile" class="mono" placeholder="sshys-vault.enc" />
            </div>
          </div>
          <div class="field">
            <label>{{ t('sync.giteeTokenLabel') }}</label>
            <input v-model="giteeToken" type="password" class="mono" :placeholder="t('sync.giteeTokenPlaceholder')" />
          </div>
        </template>

        <label class="toggle-row">
          <input v-model="syncSecrets" type="checkbox" />
          <span>{{ t('sync.syncSecrets') }}</span>
        </label>

        <div v-if="providerType !== 'none'" class="field">
          <label>{{ t('sync.masterPasswordLabel') }}</label>
          <input v-model="masterPassword" type="password" :placeholder="t('sync.masterPasswordPlaceholder')" />
          <label class="toggle-row" style="margin-top: 2px">
            <input v-model="saveMasterPassword" type="checkbox" />
            <span>{{ t('sync.saveMasterPassword') }}</span>
          </label>
          <span class="hint">
            {{ t('sync.masterPasswordHint') }}
          </span>
        </div>

        <!-- Common Sync Actions Panel -->
        <div v-if="providerType !== 'none'" class="actions-panel">
          <div class="actions-title">
            <span>{{ t('sync.actionsTitle') }}</span>
            <span v-if="lastSyncedAt" class="hint">
              {{ t('sync.lastSynced', { time: formatDateTime(lastSyncedAt) }) }}
            </span>
          </div>
          <div class="actions-grid">
            <button
              class="btn btn-primary action-btn"
              :disabled="busy"
              @click="requestAction('merge')"
            >
              <RefreshCw :size="14" :class="{ spin: busyAction === 'merge' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'merge' ? t('sync.actionMergeBusy') : t('sync.actionMerge') }}</strong>
                <small>{{ t('sync.actionMergeDesc') }}</small>
              </span>
            </button>

            <button
              class="btn action-btn"
              :disabled="busy"
              @click="requestAction('upload')"
            >
              <CloudUpload :size="14" :class="{ spin: busyAction === 'upload' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'upload' ? t('sync.actionUploadBusy') : t('sync.actionUpload') }}</strong>
                <small>{{ t('sync.actionUploadDesc') }}</small>
              </span>
            </button>

            <button
              class="btn action-btn"
              :disabled="busy"
              @click="requestAction('download_merge')"
            >
              <CloudDownload :size="14" :class="{ spin: busyAction === 'download_merge' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'download_merge' ? t('sync.actionDownloadMergeBusy') : t('sync.actionDownloadMerge') }}</strong>
                <small>{{ t('sync.actionDownloadMergeDesc') }}</small>
              </span>
            </button>

            <button
              class="btn btn-danger action-btn"
              :disabled="busy"
              @click="requestAction('download_overwrite')"
            >
              <RotateCcw :size="14" :class="{ spin: busyAction === 'download_overwrite' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'download_overwrite' ? t('sync.actionDownloadOverwriteBusy') : t('sync.actionDownloadOverwrite') }}</strong>
                <small>{{ t('sync.actionDownloadOverwriteDesc') }}</small>
              </span>
            </button>
          </div>
        </div>

        <!-- Inline Confirmation: Upload overwrite remote -->
        <div v-if="pendingConfirm === 'upload'" class="confirm-box confirm-warn">
          <div class="confirm-head">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>
              {{ t('sync.confirmUploadPre') }}<strong>{{ hostCount }}</strong>{{ t('sync.confirmUploadPost') }}
              <template v-if="!syncSecrets">{{ t('sync.confirmUploadNoSecrets') }}</template>
            </span>
          </div>
          <div class="confirm-actions">
            <button class="btn" :disabled="busy" @click="clearPendingConfirm">{{ t('common.cancel') }}</button>
            <button class="btn btn-primary" :disabled="busy" @click="runAction('upload')">
              {{ t('sync.confirmUploadBtn') }}
            </button>
          </div>
        </div>

        <!-- Inline Confirmation: Download overwrite local -->
        <div v-if="pendingConfirm === 'download_overwrite'" class="confirm-box confirm-danger">
          <div class="confirm-head">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>
              {{ t('sync.confirmOverwritePre') }}<strong>{{ t('sync.confirmOverwriteStrong', { count: hostCount }) }}</strong><template v-if="syncSecrets">{{ t('sync.confirmOverwriteSecrets') }}</template>{{ t('sync.confirmOverwriteBackupPre') }}<code>backups/</code>{{ t('sync.confirmOverwriteBackupPost') }}
            </span>
          </div>
          <label class="confirm-check">
            <input v-model="overwriteConfirmed" type="checkbox" />
            <span>{{ t('sync.confirmOverwriteCheck') }}</span>
          </label>
          <div class="confirm-actions">
            <button class="btn" :disabled="busy" @click="clearPendingConfirm">{{ t('common.cancel') }}</button>
            <button
              class="btn btn-danger"
              :disabled="busy || !overwriteConfirmed"
              @click="runAction('download_overwrite')"
            >
              {{ t('sync.confirmOverwriteBtn') }}
            </button>
          </div>
        </div>

        <div v-if="msg" class="notice notice-ok">{{ msg }}</div>
        <div v-if="err" class="notice notice-err">{{ err }}</div>
      </div>

      <div class="modal-footer">
        <button class="btn" :disabled="busy" @click="saveOnly">
          {{ busyAction === 'save' ? t('sync.saving') : t('sync.saveOnly') }}
        </button>
        <button class="btn" :disabled="busy" @click="handleClose">{{ t('common.close') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sync-card {
  width: 580px;
}

.e2ee-note {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 11px;
  border-radius: 6px;
  background: var(--accent-soft);
  color: var(--accent);
  font-size: 12px;
  line-height: 1.5;
}

.toggle-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
}

.actions-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border);
}

.actions-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
}

.actions-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.action-btn {
  justify-content: flex-start;
  padding: 8px 10px;
  gap: 9px;
  text-align: left;
}

.action-text {
  display: flex;
  flex-direction: column;
  line-height: 1.3;
}

.action-text strong {
  font-size: 12.5px;
}

.action-text small {
  font-size: 11px;
  font-weight: 400;
  opacity: 0.78;
}

.confirm-box {
  display: flex;
  flex-direction: column;
  gap: 9px;
  padding: 10px 12px;
  border-radius: 8px;
  font-size: 12px;
  line-height: 1.5;
}

.confirm-warn {
  border: 1px solid var(--warn);
  background: var(--bg-surface);
  color: var(--warn);
}

.confirm-danger {
  border: 1px solid var(--danger);
  background: var(--danger-soft);
  color: var(--danger);
}

.confirm-head {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.confirm-check {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  font-weight: 500;
  color: var(--text-primary);
}

.confirm-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.notice {
  padding: 8px 10px;
  border-radius: 6px;
  font-size: 12px;
  line-height: 1.5;
}
.notice-ok { background: var(--accent-soft); color: var(--accent); }
.notice-err { background: var(--danger-soft); color: var(--danger); }

.spin { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
</style>
