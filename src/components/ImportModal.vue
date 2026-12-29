<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle,
  ArrowLeft,
  CheckCircle2,
  Download,
  FolderOpen,
  Info,
  KeyRound,
  Lock,
  ShieldCheck,
  Upload,
  X,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import type { ImportMode, ImportPreview, ImportPreviewItem, ImportResult, ToastType } from '@/types'

const props = defineProps<{ visible: boolean }>()
const emit = defineEmits<{
  close: []
  imported: [result: ImportResult]
  notify: [text: string, type: ToastType]
}>()

const activeTab = ref<'ssh' | 'tabby'>('ssh')
const phase = ref<'source' | 'preview' | 'done'>('source')

const sshPath = ref('')
const exportText = ref('')
const tabbyPath = ref('')
const giteeRef = ref('')
const giteeToken = ref('')

const msg = ref('')
const err = ref('')
const busy = ref(false)
const busyLabel = ref('')

const preview = ref<ImportPreview | null>(null)
const selectedMode = ref<ImportMode>('append')
const replaceConfirmed = ref(false)
const result = ref<ImportResult | null>(null)

function clearSensitive() {
  giteeToken.value = ''
}

async function releasePreview() {
  const id = preview.value?.previewId
  preview.value = null
  replaceConfirmed.value = false
  if (id) {
    try {
      await api.cancelImport(id)
    } catch {
      // ignore cancel errors on close
    }
  }
}

function resetNotices() {
  msg.value = ''
  err.value = ''
}

async function handleClose() {
  if (busy.value) return
  await releasePreview()
  clearSensitive()
  emit('close')
}

function handleKeydown(e: KeyboardEvent) {
  if (props.visible && e.key === 'Escape' && !busy.value) {
    void handleClose()
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown)
  void releasePreview()
})

watch(selectedMode, (mode) => {
  if (mode !== 'replace') replaceConfirmed.value = false
})

watch(
  () => props.visible,
  async (v) => {
    if (!v) {
      await releasePreview()
      clearSensitive()
      return
    }
    phase.value = 'source'
    result.value = null
    selectedMode.value = 'append'
    replaceConfirmed.value = false
    resetNotices()
    if (!sshPath.value) {
      try {
        sshPath.value = await api.getDefaultSshConfigPath()
      } catch {
        sshPath.value = ''
      }
    }
    if (!tabbyPath.value) {
      try {
        tabbyPath.value = await api.getDefaultTabbyConfigPath()
      } catch {
        tabbyPath.value = ''
      }
    }
  }
)

const skipParts = computed(() => {
  const p = preview.value
  if (!p) return []
  const parts: string[] = []
  if (p.skippedDupInSource > 0) parts.push(`源文件内重复 ${p.skippedDupInSource}`)
  if (p.skippedTemplates > 0) parts.push(`模板/通配符 ${p.skippedTemplates}`)
  if (p.skippedNonSsh > 0) parts.push(`非 SSH ${p.skippedNonSsh}`)
  if (p.skippedInvalid > 0) parts.push(`无效项 ${p.skippedInvalid}`)
  return parts
})

const resultSkipParts = computed(() => {
  const r = result.value
  if (!r) return []
  const parts: string[] = []
  if (r.skippedExisting > 0) parts.push(`重复跳过 ${r.skippedExisting}`)
  if (r.skippedDupInSource > 0) parts.push(`源文件内重复 ${r.skippedDupInSource}`)
  if (r.skippedTemplates > 0) parts.push(`模板/通配符 ${r.skippedTemplates}`)
  if (r.skippedNonSsh > 0) parts.push(`非 SSH ${r.skippedNonSsh}`)
  if (r.skippedInvalid > 0) parts.push(`无效项 ${r.skippedInvalid}`)
  return parts
})

const isTabbyPreview = computed(() => {
  const st = preview.value?.sourceType
  return st === 'tabby_local' || st === 'tabby_gitee'
})

const modeLabel = (m: ImportMode) => {
  if (m === 'append') return '追加（跳过重复）'
  if (m === 'overwrite') return '覆盖重复主机'
  return '清空现有并覆盖导入'
}

const canConfirmImport = computed(() => {
  const p = preview.value
  if (!p || busy.value) return false
  if (p.totalParsed === 0) return false
  if (selectedMode.value === 'append') return p.newCount > 0
  if (selectedMode.value === 'overwrite') return p.newCount > 0 || p.conflictCount > 0
  if (selectedMode.value === 'replace') {
    return p.existingHostCount === 0 || replaceConfirmed.value
  }
  return false
})

const confirmButtonText = computed(() => {
  const p = preview.value
  if (!p) return '确认导入'
  if (busy.value) return '正在导入...'
  if (selectedMode.value === 'append') {
    return p.newCount > 0 ? `确认追加导入（+${p.newCount}）` : '无可追加的新主机'
  }
  if (selectedMode.value === 'overwrite') {
    return `确认覆盖导入（+${p.newCount} / 更新 ${p.conflictCount}）`
  }
  return `确认清空并覆盖（${p.totalParsed}）`
})

function previewItemBadge(item: ImportPreviewItem): { text: string; cls: string } {
  if (selectedMode.value === 'replace') {
    return { text: '替换导入', cls: 'badge-danger' }
  }
  if (item.status === 'new') {
    return { text: '新增', cls: 'badge-ok' }
  }
  if (selectedMode.value === 'overwrite') {
    return { text: '覆盖更新', cls: 'badge-blue' }
  }
  return { text: '重复 · 跳过', cls: 'badge-warn' }
}

function showError(prefix: string, e: unknown) {
  const text = `${prefix}：${String(e)}`
  err.value = text
  emit('notify', text, 'error')
}

async function switchTab(tab: 'ssh' | 'tabby') {
  if (busy.value) return
  activeTab.value = tab
  resetNotices()
}

async function pickSshFile() {
  try {
    const selected = await open({
      multiple: false,
      title: '选择 SSH 配置文件',
    })
    if (typeof selected === 'string') {
      sshPath.value = selected
    }
  } catch (e) {
    showError('选择文件失败', e)
  }
}

async function pickTabbyFile() {
  try {
    const selected = await open({
      multiple: false,
      title: '选择 Tabby 配置文件 (config.yaml)',
      filters: [{ name: 'Tabby 配置', extensions: ['yaml', 'yml', 'json'] }],
    })
    if (typeof selected === 'string') {
      tabbyPath.value = selected
    }
  } catch (e) {
    showError('选择文件失败', e)
  }
}

function openPreview(p: ImportPreview) {
  preview.value = p
  selectedMode.value = 'append'
  replaceConfirmed.value = false
  result.value = null
  resetNotices()
  phase.value = 'preview'
}

async function handlePreviewSsh() {
  resetNotices()
  busy.value = true
  busyLabel.value = '正在读取并解析 SSH 配置...'
  try {
    await releasePreview()
    const p = await api.previewSshConfigImport(sshPath.value.trim() || null)
    openPreview(p)
  } catch (e) {
    showError('读取 SSH 配置失败', e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handlePreviewTabbyLocal() {
  resetNotices()
  busy.value = true
  busyLabel.value = '正在读取并解析 Tabby 配置...'
  try {
    await releasePreview()
    const p = await api.previewTabbyConfigImport(tabbyPath.value.trim() || null)
    openPreview(p)
  } catch (e) {
    showError('读取 Tabby 配置失败', e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handlePreviewTabbyGitee() {
  if (!giteeRef.value.trim()) {
    const text = '请输入 Gitee 代码片段链接或 ID'
    err.value = text
    emit('notify', text, 'warning')
    return
  }
  resetNotices()
  busy.value = true
  busyLabel.value = '正在从 Gitee 只读拉取并解析...'
  try {
    await releasePreview()
    const p = await api.previewTabbyGiteeImport(giteeRef.value.trim(), giteeToken.value)
    openPreview(p)
  } catch (e) {
    showError('从 Gitee 读取失败', e)
  } finally {
    giteeToken.value = ''
    busy.value = false
    busyLabel.value = ''
  }
}

async function backToSource() {
  if (busy.value) return
  await releasePreview()
  result.value = null
  resetNotices()
  phase.value = 'source'
}

async function handleConfirmImport() {
  if (!preview.value || !canConfirmImport.value) return
  resetNotices()
  busy.value = true
  busyLabel.value = '正在写入主机配置...'
  try {
    const res = await api.commitImport(preview.value.previewId, selectedMode.value)
    preview.value = null
    replaceConfirmed.value = false
    result.value = res
    phase.value = 'done'
    emit('imported', res)
  } catch (e) {
    showError('导入失败', e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handleExportSsh() {
  resetNotices()
  try {
    exportText.value = await api.exportSshConfig()
    msg.value = '已生成导出配置，可点击「复制」粘贴到 ~/.ssh/config'
    emit('notify', '已生成 SSH 导出配置', 'success')
  } catch (e) {
    showError('生成导出配置失败', e)
  }
}

async function copyExport() {
  try {
    await navigator.clipboard.writeText(exportText.value)
    msg.value = '已复制到剪贴板，可粘贴到 ~/.ssh/config'
    emit('notify', '已复制导出配置到剪贴板', 'success')
  } catch (e) {
    showError('复制失败', e)
  }
}

const resultStatusType = computed<'success' | 'warning'>(() => {
  const r = result.value
  if (!r) return 'warning'
  return r.imported + r.updated + r.removedExisting > 0 ? 'success' : 'warning'
})
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="handleClose">
    <div class="modal-card" :class="{ 'modal-wide': phase === 'preview' }">
      <div class="modal-header">
        <div class="header-title">
          <h3>主机配置导入 / 导出</h3>
          <span v-if="phase === 'preview'" class="step-pill">第 2 步 · 预览与确认</span>
          <span v-else-if="phase === 'done'" class="step-pill done">已完成</span>
        </div>
        <button class="btn-icon" :disabled="busy" title="关闭" @click="handleClose">
          <X :size="16" />
        </button>
      </div>

      <!-- STEP 1: SOURCE SELECTION -->
      <div v-if="phase === 'source'" class="modal-body">
        <div class="import-tabs">
          <button
            class="tab-btn"
            :class="{ active: activeTab === 'ssh' }"
            :disabled="busy"
            @click="switchTab('ssh')"
          >
            ~/.ssh/config
          </button>
          <button
            class="tab-btn"
            :class="{ active: activeTab === 'tabby' }"
            :disabled="busy"
            @click="switchTab('tabby')"
          >
            Tabby 导入（只读）
          </button>
        </div>

        <template v-if="activeTab === 'ssh'">
          <div class="section-box">
            <div class="section-title">导入 SSH Config（先预览，确认后再写入）</div>
            <div class="field">
              <label>配置文件路径</label>
              <div class="path-row">
                <input
                  v-model="sshPath"
                  class="mono path-input"
                  placeholder="~/.ssh/config"
                />
                <button class="btn" :disabled="busy" @click="pickSshFile">
                  <FolderOpen :size="14" /> 选择
                </button>
              </div>
            </div>
            <div class="btn-row">
              <button class="btn btn-primary" :disabled="busy" @click="handlePreviewSsh">
                <Download :size="14" /> {{ busy ? busyLabel || '读取中...' : '读取并预览导入' }}
              </button>
              <button class="btn" :disabled="busy" @click="handleExportSsh">
                <Upload :size="14" /> 生成导出配置
              </button>
              <button v-if="exportText" class="btn" @click="copyExport">复制</button>
            </div>
          </div>

          <textarea
            v-if="exportText"
            v-model="exportText"
            readonly
            rows="10"
            class="mono"
            style="width: 100%"
          ></textarea>
        </template>

        <template v-else>
          <div class="readonly-note">
            <ShieldCheck :size="16" style="flex-shrink: 0; margin-top: 1px" />
            <span>仅做<strong>只读读取与导入</strong>，绝不会修改或覆盖 Tabby 本地文件或 Gitee 同步片段；读取后会先展示预览并让你选择<strong>追加 / 覆盖 / 清空替换</strong>。</span>
          </div>

          <div class="section-box">
            <div class="section-title">方式一：本地 Tabby 配置文件</div>
            <div class="field">
              <label>config.yaml 路径</label>
              <div class="path-row">
                <input
                  v-model="tabbyPath"
                  class="mono path-input"
                  placeholder="~/Library/Application Support/tabby/config.yaml"
                />
                <button class="btn" :disabled="busy" @click="pickTabbyFile">
                  <FolderOpen :size="14" /> 选择
                </button>
              </div>
            </div>
            <div>
              <button class="btn btn-primary" :disabled="busy" @click="handlePreviewTabbyLocal">
                <Download :size="14" /> {{ busy ? busyLabel || '读取中...' : '读取并预览本地配置' }}
              </button>
            </div>
          </div>

          <div class="section-box">
            <div class="section-title">方式二：Gitee 代码片段（tabby-sync-config）</div>
            <div class="field">
              <label>Gitee 片段链接或 ID</label>
              <input
                v-model="giteeRef"
                class="mono"
                placeholder="https://gitee.com/user/codes/xxxxxxxx 或片段 ID"
              />
            </div>
            <div class="field">
              <label>Gitee 私人令牌（私有片段必填，勾选 gists 权限；用完即清不落盘）</label>
              <input
                v-model="giteeToken"
                type="password"
                class="mono"
                placeholder="公开片段可留空"
              />
            </div>
            <span class="hint">自动识别 config.yaml / config.yml / config.json（YAML 内容），自动映射分组、私钥与跳板机，跳过模板与非 SSH 项。</span>
            <div>
              <button
                class="btn btn-primary"
                :disabled="busy || !giteeRef.trim()"
                @click="handlePreviewTabbyGitee"
              >
                <Download :size="14" /> {{ busy ? busyLabel || '正在读取...' : '读取并预览 Gitee 片段' }}
              </button>
            </div>
          </div>
        </template>

        <div v-if="msg" class="notice notice-ok">
          <CheckCircle2 :size="15" style="flex-shrink: 0" />
          <span>{{ msg }}</span>
        </div>
        <div v-if="err" class="notice notice-err">
          <AlertTriangle :size="15" style="flex-shrink: 0" />
          <span>{{ err }}</span>
        </div>
      </div>

      <!-- STEP 2: PREVIEW & CONFIRM -->
      <template v-else-if="phase === 'preview' && preview">
        <div class="modal-body preview-body">
          <div class="source-meta">
            <div class="source-info">
              <strong class="mono">{{ preview.fileName }}</strong>
              <span class="hint source-path mono" :title="preview.source">{{ preview.source }}</span>
            </div>
            <button class="btn" style="padding: 4px 10px; font-size: 12px" :disabled="busy" @click="backToSource">
              <ArrowLeft :size="13" /> 重新选择
            </button>
          </div>

          <div class="stats-grid">
            <div class="stat-pill">
              <span class="stat-num">{{ preview.totalParsed }}</span>
              <span class="stat-lbl">解析有效主机</span>
            </div>
            <div class="stat-pill ok">
              <span class="stat-num">{{ preview.newCount }}</span>
              <span class="stat-lbl">全新主机</span>
            </div>
            <div class="stat-pill" :class="{ warn: preview.conflictCount > 0 }">
              <span class="stat-num">{{ preview.conflictCount }}</span>
              <span class="stat-lbl">与现有重复</span>
            </div>
            <div class="stat-pill">
              <span class="stat-num">{{ preview.existingHostCount }}</span>
              <span class="stat-lbl">当前已有主机</span>
            </div>
          </div>

          <div v-if="skipParts.length || preview.groups.length || preview.withPassword > 0 || preview.withJumpHost > 0" class="meta-line">
            <span v-if="preview.groups.length">分组 {{ preview.groups.length }} 个</span>
            <span v-if="preview.withKey > 0">私钥 {{ preview.withKey }} 台</span>
            <span v-if="preview.withPassword > 0">含明文密码 {{ preview.withPassword }} 台</span>
            <span v-if="preview.withJumpHost > 0">跳板机 {{ preview.withJumpHost }} 台</span>
            <span v-if="skipParts.length">已忽略：{{ skipParts.join('、') }}</span>
          </div>

          <!-- Import Mode Selector -->
          <div class="mode-section">
            <div class="section-title">选择导入策略</div>
            <div class="mode-grid">
              <label class="mode-card" :class="{ selected: selectedMode === 'append' }">
                <input v-model="selectedMode" type="radio" value="append" name="importMode" />
                <div class="mode-text">
                  <strong>追加（跳过重复）</strong>
                  <span>保留现有主机不变，仅新增 <b>{{ preview.newCount }}</b> 台；跳过 <b>{{ preview.conflictCount }}</b> 台重复项。</span>
                </div>
              </label>

              <label class="mode-card" :class="{ selected: selectedMode === 'overwrite' }">
                <input v-model="selectedMode" type="radio" value="overwrite" name="importMode" />
                <div class="mode-text">
                  <strong>覆盖重复主机</strong>
                  <span>新增 <b>{{ preview.newCount }}</b> 台，并更新 <b>{{ preview.conflictCount }}</b> 台匹配主机；其他现有主机保留不变。</span>
                </div>
              </label>

              <label
                class="mode-card mode-danger"
                :class="{ selected: selectedMode === 'replace', disabled: preview.totalParsed === 0 }"
              >
                <input
                  v-model="selectedMode"
                  type="radio"
                  value="replace"
                  name="importMode"
                  :disabled="preview.totalParsed === 0"
                />
                <div class="mode-text">
                  <strong>清空现有并覆盖导入</strong>
                  <span>删除现有全部 <b>{{ preview.existingHostCount }}</b> 台主机及凭据，替换为本次 <b>{{ preview.totalParsed }}</b> 台主机。</span>
                </div>
              </label>
            </div>
          </div>

          <div
            v-if="selectedMode === 'overwrite' && preview.conflictCount > 0 && isTabbyPreview"
            class="notice notice-info"
          >
            <Info :size="15" style="flex-shrink: 0" />
            <span>覆盖更新时，只有地址、端口、用户名、跳板机、认证方式和密钥路径均未变化，才会保留现有密码。连接身份变化会<strong>清除旧密码/口令</strong>，需重新填写。</span>
          </div>

          <div v-if="preview.totalParsed === 0" class="notice notice-warn">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>未在文件中解析到任何可导入的有效主机，请检查文件格式或重新选择。</span>
          </div>

          <div v-else-if="selectedMode === 'append' && preview.newCount === 0" class="notice notice-warn">
            <Info :size="15" style="flex-shrink: 0" />
            <span>当前所有解析到的主机均已存在，追加模式下不会写入任何变更；如需更新现有配置，请切换为「覆盖重复主机」。</span>
          </div>

          <div v-if="selectedMode === 'replace' && preview.existingHostCount > 0" class="danger-confirm">
            <div class="danger-warn-text">
              <AlertTriangle :size="15" style="flex-shrink: 0" />
              <span>高风险操作：将移除现有全部 <strong>{{ preview.existingHostCount }}</strong> 台主机及其钥匙串密码，仅保留本次导入的 <strong>{{ preview.totalParsed }}</strong> 台主机（会保留软删除记录用于多端同步，本地也会自动生成备份）。</span>
            </div>
            <label class="confirm-check">
              <input v-model="replaceConfirmed" type="checkbox" />
              <span>我已确认，清空现有主机并替换为本次导入结果</span>
            </label>
          </div>

          <div
            v-if="isTabbyPreview && (preview.hasVault || preview.hasAuthFile || preview.missingPassword > 0)"
            class="hint"
          >
            说明：{{
              preview.missingPassword > 0
                ? `本次配置中有 ${preview.missingPassword} 台密码认证主机未包含明文密码`
                : 'Tabby 配置使用了加密 Vault 或 ssh.auth.json'
            }}，导入后首次使用请在对应主机编辑中补填密码或配置私钥。
          </div>

          <!-- Preview Host List -->
          <div v-if="preview.items.length" class="preview-list-wrap">
            <div class="preview-list-head">
              <span>待处理主机明细（{{ preview.items.length }} 台）</span>
              <span v-if="selectedMode === 'replace'" class="hint">替换模式下按全新主机列表重新命名与关联跳板机</span>
            </div>
            <div class="preview-list">
              <div v-for="(item, idx) in preview.items" :key="`${item.name}-${idx}`" class="preview-item">
                <div class="pi-main">
                  <div class="pi-top">
                    <span class="pi-name">{{ item.name }}</span>
                    <span class="pi-group">
                      <template v-if="selectedMode === 'overwrite' && item.status === 'conflict' && item.existingGroup && item.existingGroup !== item.group">
                        {{ item.existingGroup }} → {{ item.group }}
                      </template>
                      <template v-else>{{ item.group }}</template>
                    </span>
                    <KeyRound v-if="item.authMethod === 'key'" :size="11" class="pi-icon" title="私钥认证" />
                    <Lock v-else-if="item.hasPlaintextPassword" :size="11" class="pi-icon ok" title="含明文密码，将转存系统凭据库" />
                  </div>
                  <div class="pi-sub mono">
                    {{ item.username }}@{{ item.hostname }}:{{ item.port }}
                    <span v-if="item.proxyJump"> · 跳板: {{ item.proxyJump }}</span>
                  </div>
                </div>
                <span class="badge" :class="previewItemBadge(item).cls">
                  {{ previewItemBadge(item).text }}
                </span>
              </div>
            </div>
          </div>

          <div v-if="err" class="notice notice-err">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>{{ err }}</span>
          </div>
        </div>

        <div class="modal-footer">
          <button class="btn" :disabled="busy" @click="backToSource">取消</button>
          <button
            class="btn"
            :class="selectedMode === 'replace' ? 'btn-danger' : 'btn-primary'"
            :disabled="!canConfirmImport"
            @click="handleConfirmImport"
          >
            {{ confirmButtonText }}
          </button>
        </div>
      </template>

      <!-- STEP 3: RESULT SUMMARY -->
      <template v-else-if="phase === 'done' && result">
        <div class="modal-body">
          <div class="result-card" :class="resultStatusType">
            <CheckCircle2 v-if="resultStatusType === 'success'" :size="24" class="res-icon ok" />
            <Info v-else :size="24" class="res-icon warn" />
            <div class="res-content">
              <strong>{{ resultStatusType === 'success' ? '导入已完成' : '未写入新变更' }}</strong>
              <span class="hint mono">{{ result.fileName }} · {{ modeLabel(result.mode) }}</span>
            </div>
          </div>

          <div class="stats-grid">
            <div class="stat-pill ok">
              <span class="stat-num">{{ result.imported }}</span>
              <span class="stat-lbl">新增主机</span>
            </div>
            <div class="stat-pill blue">
              <span class="stat-num">{{ result.updated }}</span>
              <span class="stat-lbl">覆盖更新</span>
            </div>
            <div class="stat-pill" :class="{ warn: result.skippedExisting > 0 }">
              <span class="stat-num">{{ result.skippedExisting }}</span>
              <span class="stat-lbl">跳过重复</span>
            </div>
            <div class="stat-pill" :class="{ danger: result.removedExisting > 0 }">
              <span class="stat-num">{{ result.removedExisting }}</span>
              <span class="stat-lbl">移除现有</span>
            </div>
          </div>

          <div class="meta-line">
            <span v-if="result.groupsMapped > 0">涉及分组 {{ result.groupsMapped }} 个</span>
            <span v-if="result.withKey > 0">私钥 {{ result.withKey }} 台</span>
            <span v-if="result.withPassword > 0">明文密码转存 {{ result.withPassword }} 台（系统凭据库）</span>
            <span v-if="result.withJumpHost > 0">跳板机 {{ result.withJumpHost }} 台</span>
            <span v-if="resultSkipParts.length">{{ resultSkipParts.join('、') }}</span>
          </div>

          <div
            v-if="result.imported + result.updated > 0 && (result.hasVault || result.hasAuthFile || result.missingPassword > 0)"
            class="notice notice-info"
          >
            <Info :size="15" style="flex-shrink: 0" />
            <span>
              {{
                result.missingPassword > 0
                  ? `其中 ${result.missingPassword} 台密码认证主机尚未保存密码`
                  : 'Tabby 配置使用了加密 Vault 或 ssh.auth.json'
              }}，首次连接前请在对应主机编辑中补填一次密码或配置私钥。
            </span>
          </div>
        </div>

        <div class="modal-footer">
          <button class="btn" @click="backToSource">继续导入</button>
          <button class="btn btn-primary" @click="handleClose">完成并关闭</button>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.modal-card.modal-wide {
  width: 680px;
}

.header-title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.step-pill {
  font-size: 11px;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--accent-blue-soft);
  color: var(--accent-blue);
  font-weight: 500;
}

.step-pill.done {
  background: var(--accent-soft);
  color: var(--accent);
}

.import-tabs {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
  padding: 4px;
  border-radius: 8px;
  background: var(--bg-bar);
  border: 1px solid var(--border);
}

.tab-btn {
  padding: 6px 10px;
  border-radius: 6px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-secondary);
}

.tab-btn:hover:not(:disabled) {
  color: var(--text-primary);
}

.tab-btn.active {
  background: var(--bg-surface);
  color: var(--accent);
  border: 1px solid var(--border-strong);
}

.readonly-note {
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

.section-box {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border);
}

.section-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-primary);
}

.path-row {
  display: flex;
  gap: 8px;
}

.path-input {
  flex: 1;
  min-width: 0;
}

.btn-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.preview-body {
  gap: 12px;
}

.source-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border);
}

.source-info {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.source-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stats-grid {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 8px;
}

.stat-pill {
  padding: 9px 10px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
}

.stat-pill.ok {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.stat-pill.blue {
  border-color: var(--accent-blue);
  background: var(--accent-blue-soft);
}

.stat-pill.warn {
  border-color: var(--warn);
}

.stat-pill.danger {
  border-color: var(--danger);
  background: var(--danger-soft);
}

.stat-num {
  font-size: 18px;
  font-weight: 700;
  font-family: var(--font-mono);
  line-height: 1.2;
}

.stat-pill.ok .stat-num { color: var(--accent); }
.stat-pill.blue .stat-num { color: var(--accent-blue); }
.stat-pill.warn .stat-num { color: var(--warn); }
.stat-pill.danger .stat-num { color: var(--danger); }

.stat-lbl {
  font-size: 11px;
  color: var(--text-secondary);
}

.meta-line {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  font-size: 11.5px;
  color: var(--text-secondary);
  padding: 0 2px;
}

.mode-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.mode-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}

.mode-card {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s;
}

.mode-card:hover:not(.disabled) {
  border-color: var(--border-strong);
  background: var(--bg-surface-hover);
}

.mode-card.selected {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.mode-card.mode-danger.selected {
  border-color: var(--danger);
  background: var(--danger-soft);
}

.mode-card.disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.mode-card input {
  margin-top: 2px;
  accent-color: var(--accent);
}

.mode-card.mode-danger input {
  accent-color: var(--danger);
}

.mode-text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--text-secondary);
}

.mode-text strong {
  font-size: 12.5px;
  color: var(--text-primary);
}

.danger-confirm {
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--danger);
  background: var(--danger-soft);
  color: var(--danger);
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 12px;
  line-height: 1.5;
}

.danger-warn-text {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.confirm-check {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 500;
  cursor: pointer;
  color: var(--text-primary);
}

.preview-list-wrap {
  border: 1px solid var(--border);
  border-radius: 8px;
  overflow: hidden;
  background: var(--bg-surface);
}

.preview-list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 11px;
  background: var(--bg-bar);
  border-bottom: 1px solid var(--border);
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-secondary);
}

.preview-list {
  max-height: 210px;
  overflow-y: auto;
}

.preview-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 7px 11px;
  border-bottom: 1px solid var(--border);
}

.preview-item:last-child {
  border-bottom: none;
}

.pi-main {
  min-width: 0;
  flex: 1;
}

.pi-top {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}

.pi-name {
  font-weight: 500;
  color: var(--text-primary);
}

.pi-group {
  font-size: 10.5px;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--bg-surface-hover);
  color: var(--text-secondary);
}

.pi-icon {
  color: var(--text-muted);
  flex-shrink: 0;
}
.pi-icon.ok {
  color: var(--accent);
}

.pi-sub {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.badge-warn {
  border: 1px solid var(--warn);
  color: var(--warn);
  background: transparent;
}

.badge-danger {
  background: var(--danger-soft);
  color: var(--danger);
}

.result-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
}

.result-card.success {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.result-card.warning {
  border-color: var(--warn);
}

.res-icon.ok { color: var(--accent); }
.res-icon.warn { color: var(--warn); }

.res-content {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.res-content strong {
  font-size: 14px;
}

.notice {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 6px;
  font-size: 12px;
  line-height: 1.5;
}
.notice-ok { background: var(--accent-soft); color: var(--accent); }
.notice-err { background: var(--danger-soft); color: var(--danger); }
.notice-info { background: var(--accent-blue-soft); color: var(--accent-blue); }
.notice-warn {
  border: 1px solid var(--warn);
  background: var(--bg-surface);
  color: var(--warn);
}
</style>
