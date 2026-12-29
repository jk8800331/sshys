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
import { displayGroupName, locale, t } from '@/i18n'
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
  if (p.skippedDupInSource > 0) parts.push(t('import.skipDupInSource', { count: p.skippedDupInSource }))
  if (p.skippedTemplates > 0) parts.push(t('import.skipTemplates', { count: p.skippedTemplates }))
  if (p.skippedNonSsh > 0) parts.push(t('import.skipNonSsh', { count: p.skippedNonSsh }))
  if (p.skippedInvalid > 0) parts.push(t('import.skipInvalid', { count: p.skippedInvalid }))
  return parts
})

const resultSkipParts = computed(() => {
  const r = result.value
  if (!r) return []
  const parts: string[] = []
  if (r.skippedExisting > 0) parts.push(t('import.skipExisting', { count: r.skippedExisting }))
  if (r.skippedDupInSource > 0) parts.push(t('import.skipDupInSource', { count: r.skippedDupInSource }))
  if (r.skippedTemplates > 0) parts.push(t('import.skipTemplates', { count: r.skippedTemplates }))
  if (r.skippedNonSsh > 0) parts.push(t('import.skipNonSsh', { count: r.skippedNonSsh }))
  if (r.skippedInvalid > 0) parts.push(t('import.skipInvalid', { count: r.skippedInvalid }))
  return parts
})

const isTabbyPreview = computed(() => {
  const st = preview.value?.sourceType
  return st === 'tabby_local' || st === 'tabby_gitee'
})

const modeLabel = (m: ImportMode) => {
  if (m === 'append') return t('import.modeAppendTitle')
  if (m === 'overwrite') return t('import.modeOverwriteTitle')
  return t('import.modeReplaceTitle')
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
  if (!p) return t('import.confirmDefault')
  if (busy.value) return t('import.busyImporting')
  if (selectedMode.value === 'append') {
    return p.newCount > 0
      ? t('import.confirmAppend', { count: p.newCount })
      : t('import.confirmAppendNone')
  }
  if (selectedMode.value === 'overwrite') {
    return t('import.confirmOverwrite', { added: p.newCount, updated: p.conflictCount })
  }
  return t('import.confirmReplace', { count: p.totalParsed })
})

function previewItemBadge(item: ImportPreviewItem): { text: string; cls: string } {
  if (selectedMode.value === 'replace') {
    return { text: t('import.badgeReplace'), cls: 'badge-danger' }
  }
  if (item.status === 'new') {
    return { text: t('import.badgeNew'), cls: 'badge-ok' }
  }
  if (selectedMode.value === 'overwrite') {
    return { text: t('import.badgeOverwrite'), cls: 'badge-blue' }
  }
  return { text: t('import.badgeSkipDup'), cls: 'badge-warn' }
}

function showError(prefix: string, e: unknown) {
  const sep = locale.value === 'zh-CN' ? '：' : ': '
  const text = `${prefix}${sep}${String(e)}`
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
      title: t('import.pickSshDialogTitle'),
    })
    if (typeof selected === 'string') {
      sshPath.value = selected
    }
  } catch (e) {
    showError(t('import.errPickFile'), e)
  }
}

async function pickTabbyFile() {
  try {
    const selected = await open({
      multiple: false,
      title: t('import.pickTabbyDialogTitle'),
      filters: [{ name: t('import.pickTabbyFilterName'), extensions: ['yaml', 'yml', 'json'] }],
    })
    if (typeof selected === 'string') {
      tabbyPath.value = selected
    }
  } catch (e) {
    showError(t('import.errPickFile'), e)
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
  busyLabel.value = t('import.busyReadingSsh')
  try {
    await releasePreview()
    const p = await api.previewSshConfigImport(sshPath.value.trim() || null)
    openPreview(p)
  } catch (e) {
    showError(t('import.errReadSsh'), e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handlePreviewTabbyLocal() {
  resetNotices()
  busy.value = true
  busyLabel.value = t('import.busyReadingTabby')
  try {
    await releasePreview()
    const p = await api.previewTabbyConfigImport(tabbyPath.value.trim() || null)
    openPreview(p)
  } catch (e) {
    showError(t('import.errReadTabby'), e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handlePreviewTabbyGitee() {
  if (!giteeRef.value.trim()) {
    const text = t('import.errGiteeRefRequired')
    err.value = text
    emit('notify', text, 'warning')
    return
  }
  resetNotices()
  busy.value = true
  busyLabel.value = t('import.busyReadingGitee')
  try {
    await releasePreview()
    const p = await api.previewTabbyGiteeImport(giteeRef.value.trim(), giteeToken.value)
    openPreview(p)
  } catch (e) {
    showError(t('import.errReadGitee'), e)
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
  busyLabel.value = t('import.busyWriting')
  try {
    const res = await api.commitImport(preview.value.previewId, selectedMode.value)
    preview.value = null
    replaceConfirmed.value = false
    result.value = res
    phase.value = 'done'
    emit('imported', res)
  } catch (e) {
    showError(t('import.errCommit'), e)
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

async function handleExportSsh() {
  resetNotices()
  try {
    exportText.value = await api.exportSshConfig()
    msg.value = t('import.exportGenerated')
    emit('notify', t('import.exportGeneratedToast'), 'success')
  } catch (e) {
    showError(t('import.errExport'), e)
  }
}

async function copyExport() {
  try {
    await navigator.clipboard.writeText(exportText.value)
    msg.value = t('import.exportCopied')
    emit('notify', t('import.exportCopiedToast'), 'success')
  } catch (e) {
    showError(t('import.errCopy'), e)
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
          <h3>{{ t('import.title') }}</h3>
          <span v-if="phase === 'preview'" class="step-pill">{{ t('import.stepPreview') }}</span>
          <span v-else-if="phase === 'done'" class="step-pill done">{{ t('import.stepDone') }}</span>
        </div>
        <button class="btn-icon" :disabled="busy" :title="t('common.close')" @click="handleClose">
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
            {{ t('import.tabSsh') }}
          </button>
          <button
            class="tab-btn"
            :class="{ active: activeTab === 'tabby' }"
            :disabled="busy"
            @click="switchTab('tabby')"
          >
            {{ t('import.tabTabby') }}
          </button>
        </div>

        <template v-if="activeTab === 'ssh'">
          <div class="section-box">
            <div class="section-title">{{ t('import.sshSectionTitle') }}</div>
            <div class="field">
              <label>{{ t('import.sshPathLabel') }}</label>
              <div class="path-row">
                <input
                  v-model="sshPath"
                  class="mono path-input"
                  placeholder="~/.ssh/config"
                />
                <button class="btn" :disabled="busy" @click="pickSshFile">
                  <FolderOpen :size="14" /> {{ t('common.select') }}
                </button>
              </div>
            </div>
            <div class="btn-row">
              <button class="btn btn-primary" :disabled="busy" @click="handlePreviewSsh">
                <Download :size="14" /> {{ busy ? busyLabel || t('import.reading') : t('import.previewSshBtn') }}
              </button>
              <button class="btn" :disabled="busy" @click="handleExportSsh">
                <Upload :size="14" /> {{ t('import.exportSshBtn') }}
              </button>
              <button v-if="exportText" class="btn" @click="copyExport">{{ t('common.copy') }}</button>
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
            <span>
              {{ t('import.tabbyReadonlyLead') }}<strong>{{ t('import.tabbyReadonlyStrong1') }}</strong>{{ t('import.tabbyReadonlyMid') }}<strong>{{ t('import.tabbyReadonlyStrong2') }}</strong>{{ t('import.tabbyReadonlyEnd') }}
            </span>
          </div>

          <div class="section-box">
            <div class="section-title">{{ t('import.tabbyLocalTitle') }}</div>
            <div class="field">
              <label>{{ t('import.tabbyLocalPathLabel') }}</label>
              <div class="path-row">
                <input
                  v-model="tabbyPath"
                  class="mono path-input"
                  placeholder="~/Library/Application Support/tabby/config.yaml"
                />
                <button class="btn" :disabled="busy" @click="pickTabbyFile">
                  <FolderOpen :size="14" /> {{ t('common.select') }}
                </button>
              </div>
            </div>
            <div>
              <button class="btn btn-primary" :disabled="busy" @click="handlePreviewTabbyLocal">
                <Download :size="14" /> {{ busy ? busyLabel || t('import.reading') : t('import.previewTabbyLocalBtn') }}
              </button>
            </div>
          </div>

          <div class="section-box">
            <div class="section-title">{{ t('import.tabbyGiteeTitle') }}</div>
            <div class="field">
              <label>{{ t('import.tabbyGiteeRefLabel') }}</label>
              <input
                v-model="giteeRef"
                class="mono"
                :placeholder="t('import.tabbyGiteeRefPlaceholder')"
              />
            </div>
            <div class="field">
              <label>{{ t('import.tabbyGiteeTokenLabel') }}</label>
              <input
                v-model="giteeToken"
                type="password"
                class="mono"
                :placeholder="t('import.tabbyGiteeTokenPlaceholder')"
              />
            </div>
            <span class="hint">{{ t('import.tabbyGiteeHint') }}</span>
            <div>
              <button
                class="btn btn-primary"
                :disabled="busy || !giteeRef.trim()"
                @click="handlePreviewTabbyGitee"
              >
                <Download :size="14" /> {{ busy ? busyLabel || t('import.reading') : t('import.previewTabbyGiteeBtn') }}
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
              <ArrowLeft :size="13" /> {{ t('import.reselect') }}
            </button>
          </div>

          <div class="stats-grid">
            <div class="stat-pill">
              <span class="stat-num">{{ preview.totalParsed }}</span>
              <span class="stat-lbl">{{ t('import.statTotalParsed') }}</span>
            </div>
            <div class="stat-pill ok">
              <span class="stat-num">{{ preview.newCount }}</span>
              <span class="stat-lbl">{{ t('import.statNew') }}</span>
            </div>
            <div class="stat-pill" :class="{ warn: preview.conflictCount > 0 }">
              <span class="stat-num">{{ preview.conflictCount }}</span>
              <span class="stat-lbl">{{ t('import.statConflict') }}</span>
            </div>
            <div class="stat-pill">
              <span class="stat-num">{{ preview.existingHostCount }}</span>
              <span class="stat-lbl">{{ t('import.statExisting') }}</span>
            </div>
          </div>

          <div v-if="skipParts.length || preview.groups.length || preview.withPassword > 0 || preview.withJumpHost > 0" class="meta-line">
            <span v-if="preview.groups.length">{{ t('import.metaGroups', { count: preview.groups.length }) }}</span>
            <span v-if="preview.withKey > 0">{{ t('import.metaKeys', { count: preview.withKey }) }}</span>
            <span v-if="preview.withPassword > 0">{{ t('import.metaPasswords', { count: preview.withPassword }) }}</span>
            <span v-if="preview.withJumpHost > 0">{{ t('import.metaJumpHosts', { count: preview.withJumpHost }) }}</span>
            <span v-if="skipParts.length">{{ t('import.metaSkipped', { parts: skipParts.join(t('app.enumSep')) }) }}</span>
          </div>

          <!-- Import Mode Selector -->
          <div class="mode-section">
            <div class="section-title">{{ t('import.modeSectionTitle') }}</div>
            <div class="mode-grid">
              <label class="mode-card" :class="{ selected: selectedMode === 'append' }">
                <input v-model="selectedMode" type="radio" value="append" name="importMode" />
                <div class="mode-text">
                  <strong>{{ t('import.modeAppendTitle') }}</strong>
                  <span>{{ t('import.modeAppendDescPre') }}<b>{{ preview.newCount }}</b>{{ t('import.modeAppendDescMid') }}<b>{{ preview.conflictCount }}</b>{{ t('import.modeAppendDescPost') }}</span>
                </div>
              </label>

              <label class="mode-card" :class="{ selected: selectedMode === 'overwrite' }">
                <input v-model="selectedMode" type="radio" value="overwrite" name="importMode" />
                <div class="mode-text">
                  <strong>{{ t('import.modeOverwriteTitle') }}</strong>
                  <span>{{ t('import.modeOverwriteDescPre') }}<b>{{ preview.newCount }}</b>{{ t('import.modeOverwriteDescMid') }}<b>{{ preview.conflictCount }}</b>{{ t('import.modeOverwriteDescPost') }}</span>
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
                  <strong>{{ t('import.modeReplaceTitle') }}</strong>
                  <span>{{ t('import.modeReplaceDescPre') }}<b>{{ preview.existingHostCount }}</b>{{ t('import.modeReplaceDescMid') }}<b>{{ preview.totalParsed }}</b>{{ t('import.modeReplaceDescPost') }}</span>
                </div>
              </label>
            </div>
          </div>

          <div
            v-if="selectedMode === 'overwrite' && preview.conflictCount > 0 && isTabbyPreview"
            class="notice notice-info"
          >
            <Info :size="15" style="flex-shrink: 0" />
            <span>{{ t('import.overwriteIdentityLead') }}<strong>{{ t('import.overwriteIdentityStrong') }}</strong>{{ t('import.overwriteIdentityEnd') }}</span>
          </div>

          <div v-if="preview.totalParsed === 0" class="notice notice-warn">
            <AlertTriangle :size="15" style="flex-shrink: 0" />
            <span>{{ t('import.noValidHosts') }}</span>
          </div>

          <div v-else-if="selectedMode === 'append' && preview.newCount === 0" class="notice notice-warn">
            <Info :size="15" style="flex-shrink: 0" />
            <span>{{ t('import.allHostsExist') }}</span>
          </div>

          <div v-if="selectedMode === 'replace' && preview.existingHostCount > 0" class="danger-confirm">
            <div class="danger-warn-text">
              <AlertTriangle :size="15" style="flex-shrink: 0" />
              <span>{{ t('import.replaceWarnPre') }}<strong>{{ preview.existingHostCount }}</strong>{{ t('import.replaceWarnMid') }}<strong>{{ preview.totalParsed }}</strong>{{ t('import.replaceWarnPost') }}</span>
            </div>
            <label class="confirm-check">
              <input v-model="replaceConfirmed" type="checkbox" />
              <span>{{ t('import.replaceConfirmCheck') }}</span>
            </label>
          </div>

          <div
            v-if="isTabbyPreview && (preview.hasVault || preview.hasAuthFile || preview.missingPassword > 0)"
            class="hint"
          >
            {{
              preview.missingPassword > 0
                ? t('import.tabbyPasswordHintMissing', { count: preview.missingPassword })
                : t('import.tabbyPasswordHintVault')
            }}
          </div>

          <!-- Preview Host List -->
          <div v-if="preview.items.length" class="preview-list-wrap">
            <div class="preview-list-head">
              <span>{{ t('import.previewListTitle', { count: preview.items.length }) }}</span>
              <span v-if="selectedMode === 'replace'" class="hint">{{ t('import.previewListReplaceHint') }}</span>
            </div>
            <div class="preview-list">
              <div v-for="(item, idx) in preview.items" :key="`${item.name}-${idx}`" class="preview-item">
                <div class="pi-main">
                  <div class="pi-top">
                    <span class="pi-name">{{ item.name }}</span>
                    <span class="pi-group">
                      <template v-if="selectedMode === 'overwrite' && item.status === 'conflict' && item.existingGroup && item.existingGroup !== item.group">
                        {{ displayGroupName(item.existingGroup) }} → {{ displayGroupName(item.group) }}
                      </template>
                      <template v-else>{{ displayGroupName(item.group) }}</template>
                    </span>
                    <KeyRound v-if="item.authMethod === 'key'" :size="11" class="pi-icon" :title="t('sidebar.authKey')" />
                    <Lock v-else-if="item.hasPlaintextPassword" :size="11" class="pi-icon ok" :title="t('import.itemHasPasswordTitle')" />
                  </div>
                  <div class="pi-sub mono">
                    {{ item.username }}@{{ item.hostname }}:{{ item.port }}
                    <span v-if="item.proxyJump"> · {{ t('import.itemJumpPrefix', { jump: item.proxyJump }) }}</span>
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
          <button class="btn" :disabled="busy" @click="backToSource">{{ t('common.cancel') }}</button>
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
              <strong>{{ resultStatusType === 'success' ? t('import.resultDone') : t('import.resultNoChanges') }}</strong>
              <span class="hint mono">{{ result.fileName }} · {{ modeLabel(result.mode) }}</span>
            </div>
          </div>

          <div class="stats-grid">
            <div class="stat-pill ok">
              <span class="stat-num">{{ result.imported }}</span>
              <span class="stat-lbl">{{ t('import.resultAdded') }}</span>
            </div>
            <div class="stat-pill blue">
              <span class="stat-num">{{ result.updated }}</span>
              <span class="stat-lbl">{{ t('import.resultUpdated') }}</span>
            </div>
            <div class="stat-pill" :class="{ warn: result.skippedExisting > 0 }">
              <span class="stat-num">{{ result.skippedExisting }}</span>
              <span class="stat-lbl">{{ t('import.resultSkipped') }}</span>
            </div>
            <div class="stat-pill" :class="{ danger: result.removedExisting > 0 }">
              <span class="stat-num">{{ result.removedExisting }}</span>
              <span class="stat-lbl">{{ t('import.resultRemoved') }}</span>
            </div>
          </div>

          <div class="meta-line">
            <span v-if="result.groupsMapped > 0">{{ t('import.metaGroups', { count: result.groupsMapped }) }}</span>
            <span v-if="result.withKey > 0">{{ t('import.metaKeys', { count: result.withKey }) }}</span>
            <span v-if="result.withPassword > 0">{{ t('import.metaPasswordsSaved', { count: result.withPassword }) }}</span>
            <span v-if="result.withJumpHost > 0">{{ t('import.metaJumpHosts', { count: result.withJumpHost }) }}</span>
            <span v-if="resultSkipParts.length">{{ resultSkipParts.join(t('app.enumSep')) }}</span>
          </div>

          <div
            v-if="result.imported + result.updated > 0 && (result.hasVault || result.hasAuthFile || result.missingPassword > 0)"
            class="notice notice-info"
          >
            <Info :size="15" style="flex-shrink: 0" />
            <span>
              {{
                result.missingPassword > 0
                  ? t('import.resultMissingPwd', { count: result.missingPassword })
                  : t('import.resultVaultPwd')
              }}
            </span>
          </div>
        </div>

        <div class="modal-footer">
          <button class="btn" @click="backToSource">{{ t('import.continueImport') }}</button>
          <button class="btn btn-primary" @click="handleClose">{{ t('import.doneAndClose') }}</button>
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
