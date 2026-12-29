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
  if (!password) return '请输入端到端加密主密码'
  if (action === 'upload' || action === 'merge') {
    const chars = Array.from(password)
    if (chars.length < 12) return '用于加密上传/合并的主密码至少需要 12 个字符'
    if (/^\d+$/.test(password)) return '主密码不能是纯数字，请使用更长的随机口令或密码短语'
    if (new Set(chars).size < 6) return '主密码重复字符过多，请增加随机性'
  }
  return null
}

watch(providerType, clearPendingConfirm)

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
      emit('notify', `读取同步配置失败：${text}`, 'error')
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
    lastSyncedAt: lastSyncedAt.value,
  }
}

async function pickFolder() {
  try {
    const dir = await open({
      directory: true,
      multiple: false,
      title: '选择同步文件夹（如 iCloud / OneDrive / Syncthing）',
    })
    if (typeof dir === 'string') folderPath.value = dir
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', `选择文件夹失败：${text}`, 'error')
  }
}

async function refreshGiteeState() {
  if (providerType.value !== 'gitee') return
  const updated = await api.getSyncSettings()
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
    await refreshGiteeState()
    const text = '同步配置已保存（Token/密码已存系统凭据库）'
    msg.value = text
    emit('notify', text, 'success')
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', `保存同步配置失败：${text}`, 'error')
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
  clearPendingConfirm()
  busy.value = true
  busyAction.value = action
  err.value = ''
  msg.value = ''
  try {
    await api.saveSyncSettings(buildSettings())
    if (providerType.value === 'webdav') loadedWebdavUrl.value = webdavUrl.value.trim()
    if (providerType.value === 'github') {
      loadedGhTarget.value = `${ghOwner.value.trim().toLowerCase()}/${ghRepo.value.trim().toLowerCase()}`
    }
    if (providerType.value === 'gitee') {
      loadedGiteeGistId.value = extractGiteeIdForCompare(giteeGistId.value)
    }
    const summary = await api.runSyncAction(mpw, action)
    lastSyncedAt.value = summary.syncedAt
    await refreshGiteeState()
    msg.value = summary.message
    emit('synced', summary)
  } catch (e) {
    const text = String(e)
    err.value = text
    emit('notify', `同步操作失败：${text}`, 'error')
  } finally {
    masterPassword.value = ''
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
          <h3>多端加密同步（E2EE）</h3>
        </div>
        <button class="btn-icon" :disabled="busy" title="关闭" @click="handleClose">
          <X :size="16" />
        </button>
      </div>

      <div class="modal-body">
        <div class="e2ee-note">
          <ShieldCheck :size="16" style="flex-shrink: 0; margin-top: 1px" />
          <span>上传前使用 <strong>Argon2id + AES-256-GCM</strong> 本地加密为 <code>sshys-vault.enc</code>，支持智能合并、上传覆盖远端、下载合并或覆盖本地。</span>
        </div>
        <div class="hint" style="margin: -4px 0 12px">
          GitHub/Gitee 同步前会校验目标为私有；GitHub 历史提交会保留旧密文，删除主机或更换主密码不会清除历史版本。
        </div>

        <div class="field">
          <label>同步通道</label>
          <select v-model="providerType">
            <option value="none">暂不启用</option>
            <option value="local">本地网盘目录（iCloud / OneDrive / Dropbox / Syncthing）</option>
            <option value="webdav">WebDAV（坚果云 / Nextcloud / 群晖 NAS / AList）</option>
            <option value="github">GitHub 私有仓库（自带历史版本）</option>
            <option value="gitee">Gitee 代码片段（自动新建独立私密片段，不碰 Tabby 原文件）</option>
          </select>
        </div>

        <template v-if="providerType === 'local'">
          <div class="field">
            <label>同步文件夹</label>
            <div style="display: flex; gap: 8px">
              <input v-model="folderPath" style="flex: 1" class="mono" placeholder="选择网盘同步目录..." />
              <button class="btn" @click="pickFolder"><FolderOpen :size="14" /> 选择</button>
            </div>
          </div>
        </template>

        <template v-if="providerType === 'webdav'">
          <div class="field">
            <label>WebDAV 目录 URL</label>
            <input v-model="webdavUrl" class="mono" placeholder="https://dav.jianguoyun.com/dav/sshys" />
          </div>
          <div class="field-grid">
            <div class="field">
              <label>账号</label>
              <input v-model="webdavUser" placeholder="邮箱或用户名" />
            </div>
            <div class="field">
              <label>应用密码</label>
              <input v-model="webdavPass" type="password" placeholder="坚果云请使用应用密码" />
            </div>
          </div>
          <div class="field">
            <label>远端文件名</label>
            <input v-model="webdavFile" class="mono" placeholder="sshys-vault.enc" />
          </div>
        </template>

        <template v-if="providerType === 'github'">
          <div class="field-grid">
            <div class="field">
              <label>Owner / 用户名</label>
              <input v-model="ghOwner" class="mono" placeholder="your-name" />
            </div>
            <div class="field">
              <label>私有仓库名</label>
              <input v-model="ghRepo" class="mono" placeholder="sshys-vault" />
            </div>
          </div>
          <div class="field-grid">
            <div class="field">
              <label>分支</label>
              <input v-model="ghBranch" class="mono" placeholder="main" />
            </div>
            <div class="field">
              <label>文件路径</label>
              <input v-model="ghPath" class="mono" placeholder="sshys-vault.enc" />
            </div>
          </div>
          <div class="field">
            <label>Personal Access Token (repo 权限)</label>
            <input v-model="ghToken" type="password" class="mono" placeholder="ghp_..." />
          </div>
        </template>

        <template v-if="providerType === 'gitee'">
          <div class="hint" style="line-height: 1.5">
            首次同步推荐留空「片段 ID」，系统会自动新建一份<strong>私密 Gitee 代码片段</strong>专门保存 sshys 的 E2EE 加密库；也会自动拦截含 Tabby 配置的片段，绝不破坏原有同步文件。
          </div>
          <div class="field-grid">
            <div class="field">
              <label>Gitee 片段 ID 或链接（留空自动新建）</label>
              <input v-model="giteeGistId" class="mono" placeholder="留空自动新建私密片段" />
            </div>
            <div class="field">
              <label>远端文件名</label>
              <input v-model="giteeFile" class="mono" placeholder="sshys-vault.enc" />
            </div>
          </div>
          <div class="field">
            <label>Gitee 私人令牌（需勾选 gists 权限）</label>
            <input v-model="giteeToken" type="password" class="mono" placeholder="粘贴 Gitee Personal Access Token" />
          </div>
        </template>

        <label class="toggle-row">
          <input v-model="syncSecrets" type="checkbox" />
          <span>同时加密同步主机密码与私钥口令（关闭则仅同步主机清单）</span>
        </label>

        <div v-if="providerType !== 'none'" class="field">
          <label>加密主密码（多台设备必须一致，忘记无法恢复）</label>
          <input v-model="masterPassword" type="password" placeholder="输入主密码以加解密 vault" />
          <span class="hint">
            加密上传/合并要求至少 12 个字符、非纯数字且不过度重复；下载解密兼容历史上更短的主密码。
          </span>
        </div>

        <!-- Common Sync Actions Panel -->
        <div v-if="providerType !== 'none'" class="actions-panel">
          <div class="actions-title">
            <span>常用同步操作</span>
            <span v-if="lastSyncedAt" class="hint">
              上次同步：{{ new Date(lastSyncedAt).toLocaleString() }}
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
                <strong>{{ busyAction === 'merge' ? '合并同步中...' : '智能合并同步' }}</strong>
                <small>按时间合并并上传</small>
              </span>
            </button>

            <button
              class="btn action-btn"
              :disabled="busy"
              @click="requestAction('upload')"
            >
              <CloudUpload :size="14" :class="{ spin: busyAction === 'upload' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'upload' ? '上传中...' : '上传覆盖远端' }}</strong>
                <small>仅以本地覆盖远端</small>
              </span>
            </button>

            <button
              class="btn action-btn"
              :disabled="busy"
              @click="requestAction('download_merge')"
            >
              <CloudDownload :size="14" :class="{ spin: busyAction === 'download_merge' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'download_merge' ? '下载中...' : '下载合并本地' }}</strong>
                <small>仅拉取合并，不上传</small>
              </span>
            </button>

            <button
              class="btn btn-danger action-btn"
              :disabled="busy"
              @click="requestAction('download_overwrite')"
            >
              <RotateCcw :size="14" :class="{ spin: busyAction === 'download_overwrite' }" />
              <span class="action-text">
                <strong>{{ busyAction === 'download_overwrite' ? '覆盖中...' : '下载覆盖本地' }}</strong>
                <small>用远端替换本地配置</small>
              </span>
            </button>
          </div>
        </div>

        <!-- Inline Confirmation: Upload overwrite remote -->
        <div v-if="pendingConfirm === 'upload'" class="confirm-box confirm-warn">
          <div class="confirm-head">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>
              确认用本地当前配置（共 <strong>{{ hostCount }}</strong> 台主机）直接覆盖远端同步文件？远端独有的主机将被移除。
              <template v-if="!syncSecrets">当前未勾选「同时加密同步密码」，本次上传不会包含主机密码/口令。</template>
            </span>
          </div>
          <div class="confirm-actions">
            <button class="btn" :disabled="busy" @click="clearPendingConfirm">取消</button>
            <button class="btn btn-primary" :disabled="busy" @click="runAction('upload')">
              确认上传并覆盖远端
            </button>
          </div>
        </div>

        <!-- Inline Confirmation: Download overwrite local -->
        <div v-if="pendingConfirm === 'download_overwrite'" class="confirm-box confirm-danger">
          <div class="confirm-head">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>
              高风险操作：将从远端下载并<strong>完全替换本地全部 {{ hostCount }} 台主机与命令片段</strong>
              <template v-if="syncSecrets">，同时覆盖对应钥匙串密码并清理远端不存在主机的凭据</template>
              （本地原配置会自动备份到 <code>backups/</code> 目录）。
            </span>
          </div>
          <label class="confirm-check">
            <input v-model="overwriteConfirmed" type="checkbox" />
            <span>我已知晓，确认用远端配置覆盖本地</span>
          </label>
          <div class="confirm-actions">
            <button class="btn" :disabled="busy" @click="clearPendingConfirm">取消</button>
            <button
              class="btn btn-danger"
              :disabled="busy || !overwriteConfirmed"
              @click="runAction('download_overwrite')"
            >
              确认覆盖本地
            </button>
          </div>
        </div>

        <div v-if="msg" class="notice notice-ok">{{ msg }}</div>
        <div v-if="err" class="notice notice-err">{{ err }}</div>
      </div>

      <div class="modal-footer">
        <button class="btn" :disabled="busy" @click="saveOnly">
          {{ busyAction === 'save' ? '保存中...' : '仅保存配置' }}
        </button>
        <button class="btn" :disabled="busy" @click="handleClose">关闭</button>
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
