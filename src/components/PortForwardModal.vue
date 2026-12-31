<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { confirm } from '@tauri-apps/plugin-dialog'
import { Copy, Pencil, Play, Plus, Square, Trash2, X } from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { t } from '@/i18n'
import type { HostView, PortForwardRule, PortForwardStatus, PortForwardType } from '@/types'

const props = defineProps<{
  visible: boolean
  hosts: HostView[]
}>()

const emit = defineEmits<{
  close: []
  notify: [text: string, type: 'success' | 'error' | 'warning' | 'info']
}>()

const rules = ref<PortForwardRule[]>([])
const statuses = ref<Map<string, PortForwardStatus>>(new Map())
const busyId = ref<string | null>(null)
const formOpen = ref(false)
const editing = ref<PortForwardRule | null>(null)

const formName = ref('')
const formHostId = ref('')
const formType = ref<PortForwardType>('local')
const formLocalPort = ref(13306)
const formRemoteHost = ref('127.0.0.1')
const formRemotePort = ref(3306)

let pollTimer: ReturnType<typeof setInterval> | null = null

const hostNameMap = computed(() => {
  const m = new Map<string, string>()
  for (const h of props.hosts) m.set(h.id, `${h.name} (${h.hostname})`)
  return m
})

async function refresh() {
  try {
    const [list, st] = await Promise.all([
      api.listPortForwards(),
      api.listPortForwardStatuses(),
    ])
    rules.value = list
    const m = new Map<string, PortForwardStatus>()
    for (const s of st) m.set(s.ruleId, s)
    statuses.value = m
  } catch (e) {
    emit('notify', String(e), 'error')
  }
}

watch(
  () => props.visible,
  (vis) => {
    if (vis) {
      refresh()
      pollTimer = setInterval(refresh, 2500)
    } else {
      if (pollTimer) {
        clearInterval(pollTimer)
        pollTimer = null
      }
      formOpen.value = false
    }
  }
)

onBeforeUnmount(() => {
  if (pollTimer) clearInterval(pollTimer)
})

function openCreate() {
  editing.value = null
  formName.value = ''
  formHostId.value = props.hosts[0]?.id ?? ''
  formType.value = 'local'
  formLocalPort.value = 13306
  formRemoteHost.value = '127.0.0.1'
  formRemotePort.value = 3306
  formOpen.value = true
}

function openEdit(r: PortForwardRule) {
  editing.value = r
  formName.value = r.name
  formHostId.value = r.hostId
  formType.value = r.forwardType
  formLocalPort.value = r.localPort
  formRemoteHost.value = r.remoteHost || '127.0.0.1'
  formRemotePort.value = r.remotePort || 3306
  formOpen.value = true
}

function describeRule(r: PortForwardRule): string {
  if (r.forwardType === 'socks5') {
    return `SOCKS5 127.0.0.1:${r.localPort}`
  }
  if (r.forwardType === 'remote') {
    return `Remote 127.0.0.1:${r.remotePort} → Local 127.0.0.1:${r.localPort}`
  }
  return `127.0.0.1:${r.localPort} → ${r.remoteHost}:${r.remotePort}`
}

async function save() {
  if (!formName.value.trim() || !formHostId.value) return
  try {
    await api.upsertPortForward({
      id: editing.value?.id ?? null,
      name: formName.value.trim(),
      hostId: formHostId.value,
      forwardType: formType.value,
      localPort: Number(formLocalPort.value),
      remoteHost: formType.value === 'local' ? formRemoteHost.value.trim() || '127.0.0.1' : '',
      remotePort: formType.value === 'socks5' ? 0 : Number(formRemotePort.value),
    })
    emit('notify', t('forward.saved', { name: formName.value.trim() }), 'success')
    formOpen.value = false
    editing.value = null
    await refresh()
  } catch (e) {
    emit('notify', String(e), 'error')
  }
}

async function toggleRule(r: PortForwardRule) {
  const running = statuses.value.get(r.id)?.running
  busyId.value = r.id
  try {
    if (running) {
      await api.stopPortForward(r.id)
      emit('notify', t('forward.stoppedToast', { name: r.name }), 'info')
    } else {
      await api.startPortForward(r.id)
      emit('notify', t('forward.started', { name: r.name }), 'success')
    }
    await refresh()
  } catch (e) {
    emit('notify', String(e), 'error')
  } finally {
    busyId.value = null
  }
}

async function remove(r: PortForwardRule) {
  if (!(await confirm(t('forward.deleteConfirm', { name: r.name })))) return
  try {
    await api.deletePortForward(r.id)
    emit('notify', t('forward.deleted', { name: r.name }), 'success')
    await refresh()
  } catch (e) {
    emit('notify', String(e), 'error')
  }
}

async function copyEndpoint(r: PortForwardRule) {
  const ep =
    r.forwardType === 'remote' ? `127.0.0.1:${r.remotePort}` : `127.0.0.1:${r.localPort}`
  try {
    await navigator.clipboard.writeText(ep)
    emit('notify', t('forward.copied'), 'info')
  } catch {
    // ignore
  }
}
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="emit('close')">
    <div class="modal-card pf-card">
      <div class="modal-header">
        <h3>{{ t('forward.title') }}</h3>
        <button class="btn-icon" :title="t('common.close')" @click="emit('close')">
          <X :size="16" />
        </button>
      </div>
      <div class="modal-body">
        <div class="pf-top">
          <span class="hint">{{ t('forward.hint') }}</span>
          <button class="btn btn-primary" :disabled="!hosts.length" @click="openCreate">
            <Plus :size="14" /> {{ t('forward.add') }}
          </button>
        </div>

        <div v-if="formOpen" class="pf-form">
          <div class="field-grid">
            <div class="field">
              <label>{{ t('forward.nameLabel') }}</label>
              <input v-model="formName" :placeholder="t('forward.namePlaceholder')" />
            </div>
            <div class="field">
              <label>{{ t('forward.hostLabel') }}</label>
              <select v-model="formHostId">
                <option v-for="h in hosts" :key="h.id" :value="h.id">
                  {{ h.name }} ({{ h.hostname }})
                </option>
              </select>
            </div>
          </div>

          <div class="field-grid">
            <div class="field">
              <label>{{ t('forward.typeLabel') }}</label>
              <select v-model="formType">
                <option value="local">{{ t('forward.typeLocal') }}</option>
                <option value="remote">{{ t('forward.typeRemote') }}</option>
                <option value="socks5">{{ t('forward.typeSocks5') }}</option>
              </select>
            </div>
            <div class="field">
              <label>{{ t('forward.localPortLabel') }}</label>
              <input v-model.number="formLocalPort" type="number" class="mono" min="1" max="65535" />
            </div>
          </div>

          <div v-if="formType !== 'socks5'" class="field-grid">
            <div v-if="formType === 'local'" class="field">
              <label>{{ t('forward.remoteHostLabel') }}</label>
              <input v-model="formRemoteHost" class="mono" placeholder="127.0.0.1" />
            </div>
            <div class="field">
              <label>{{ t('forward.remotePortLabel') }}</label>
              <input v-model.number="formRemotePort" type="number" class="mono" min="1" max="65535" />
            </div>
          </div>

          <div class="pf-form-actions">
            <button class="btn" @click="formOpen = false">{{ t('common.cancel') }}</button>
            <button class="btn btn-primary" :disabled="!formName.trim() || !formHostId" @click="save">
              {{ t('forward.save') }}
            </button>
          </div>
        </div>

        <div v-if="!rules.length" class="pf-empty">{{ t('forward.empty') }}</div>
        <div v-else class="pf-list">
          <div v-for="r in rules" :key="r.id" class="pf-item">
            <div class="pf-meta">
              <div class="pf-head">
                <span class="pf-name">{{ r.name }}</span>
                <span
                  class="badge"
                  :class="statuses.get(r.id)?.running ? 'badge-ok' : ''"
                >
                  {{
                    statuses.get(r.id)?.running ? t('forward.running') : t('forward.stopped')
                  }}
                </span>
                <span v-if="statuses.get(r.id)?.running" class="hint">
                  {{ t('forward.conns', { count: statuses.get(r.id)?.activeConns ?? 0 }) }}
                </span>
              </div>
              <div class="pf-desc mono">{{ describeRule(r) }}</div>
              <div class="hint">{{ hostNameMap.get(r.hostId) ?? r.hostId }}</div>
            </div>
            <div class="pf-actions">
              <button
                class="btn"
                :class="statuses.get(r.id)?.running ? 'btn-danger' : 'btn-primary'"
                :disabled="busyId === r.id"
                @click="toggleRule(r)"
              >
                <Square v-if="statuses.get(r.id)?.running" :size="12" />
                <Play v-else :size="12" />
                <span>
                  {{ statuses.get(r.id)?.running ? t('forward.stop') : t('forward.start') }}
                </span>
              </button>
              <button class="btn-icon" :title="t('common.copy')" @click="copyEndpoint(r)">
                <Copy :size="13" />
              </button>
              <button class="btn-icon" :title="t('common.edit')" @click="openEdit(r)">
                <Pencil :size="13" />
              </button>
              <button class="btn-icon danger" :title="t('common.delete')" @click="remove(r)">
                <Trash2 :size="13" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.pf-card {
  width: 700px;
}

.pf-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.pf-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface);
}

.pf-form-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.pf-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 46vh;
  overflow-y: auto;
}

.pf-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
}

.pf-meta {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.pf-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.pf-name {
  font-weight: 600;
  font-size: 13px;
}

.pf-desc {
  font-size: 11.5px;
  color: var(--accent);
}

.pf-actions {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.pf-empty {
  text-align: center;
  padding: 28px 12px;
  color: var(--text-muted);
}

.danger:hover {
  color: var(--danger);
}
</style>
