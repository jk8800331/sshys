<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { confirm } from '@tauri-apps/plugin-dialog'
import { Copy, Pencil, Plus, Send, Trash2, X } from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { t } from '@/i18n'
import type { Snippet } from '@/types'

const props = defineProps<{
  visible: boolean
  snippets: Snippet[]
  hasActiveTerminal: boolean
}>()

const emit = defineEmits<{
  close: []
  changed: []
  send: [command: string, pressEnter: boolean]
  notify: [text: string, type: 'success' | 'error' | 'warning' | 'info']
}>()

const search = ref('')
const editing = ref<Snippet | null>(null)
const formOpen = ref(false)
const formName = ref('')
const formCommand = ref('')
const formDesc = ref('')

const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  if (!q) return props.snippets
  return props.snippets.filter(
    (s) =>
      s.name.toLowerCase().includes(q) ||
      s.command.toLowerCase().includes(q) ||
      s.description.toLowerCase().includes(q)
  )
})

watch(
  () => props.visible,
  (vis) => {
    if (!vis) {
      formOpen.value = false
      editing.value = null
    }
  }
)

function openCreate() {
  editing.value = null
  formName.value = ''
  formCommand.value = ''
  formDesc.value = ''
  formOpen.value = true
}

function openEdit(s: Snippet) {
  editing.value = s
  formName.value = s.name
  formCommand.value = s.command
  formDesc.value = s.description
  formOpen.value = true
}

async function save() {
  if (!formName.value.trim() || !formCommand.value.trim()) return
  try {
    await api.upsertSnippet({
      id: editing.value?.id ?? null,
      name: formName.value.trim(),
      command: formCommand.value.trim(),
      description: formDesc.value.trim(),
    })
    emit('notify', t('snippets.saved', { name: formName.value.trim() }), 'success')
    formOpen.value = false
    editing.value = null
    emit('changed')
  } catch (e) {
    emit('notify', String(e), 'error')
  }
}

async function remove(s: Snippet) {
  if (!(await confirm(t('snippets.deleteConfirm', { name: s.name })))) return
  try {
    await api.deleteSnippet(s.id)
    emit('notify', t('snippets.deleted', { name: s.name }), 'success')
    emit('changed')
  } catch (e) {
    emit('notify', String(e), 'error')
  }
}

async function copyCmd(s: Snippet) {
  try {
    await navigator.clipboard.writeText(s.command)
    emit('notify', t('snippets.copied'), 'info')
  } catch {
    // ignore
  }
}

function sendCmd(s: Snippet, pressEnter: boolean) {
  if (!props.hasActiveTerminal) {
    emit('notify', t('snippets.noActiveTerm'), 'warning')
    return
  }
  emit('send', s.command, pressEnter)
  emit('close')
}
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="emit('close')">
    <div class="modal-card snippets-card">
      <div class="modal-header">
        <h3>{{ t('snippets.title') }}</h3>
        <button class="btn-icon" :title="t('common.close')" @click="emit('close')">
          <X :size="16" />
        </button>
      </div>
      <div class="modal-body">
        <div class="snip-top">
          <input
            v-model="search"
            class="snip-search"
            :placeholder="t('snippets.searchPlaceholder')"
          />
          <button class="btn btn-primary" @click="openCreate">
            <Plus :size="14" /> {{ t('snippets.add') }}
          </button>
        </div>

        <div v-if="formOpen" class="snip-form">
          <div class="field-grid">
            <div class="field">
              <label>{{ t('snippets.nameLabel') }}</label>
              <input v-model="formName" :placeholder="t('snippets.namePlaceholder')" />
            </div>
            <div class="field">
              <label>{{ t('snippets.descLabel') }}</label>
              <input v-model="formDesc" :placeholder="t('snippets.descPlaceholder')" />
            </div>
          </div>
          <div class="field">
            <label>{{ t('snippets.commandLabel') }}</label>
            <textarea
              v-model="formCommand"
              class="mono"
              rows="2"
              :placeholder="t('snippets.commandPlaceholder')"
            ></textarea>
          </div>
          <div class="snip-form-actions">
            <button class="btn" @click="formOpen = false">{{ t('common.cancel') }}</button>
            <button
              class="btn btn-primary"
              :disabled="!formName.trim() || !formCommand.trim()"
              @click="save"
            >
              {{ t('snippets.save') }}
            </button>
          </div>
        </div>

        <div v-if="!filtered.length" class="snip-empty">{{ t('snippets.empty') }}</div>
        <div v-else class="snip-list">
          <div v-for="s in filtered" :key="s.id" class="snip-item">
            <div class="snip-meta">
              <div class="snip-name">{{ s.name }}</div>
              <div class="snip-cmd mono">{{ s.command }}</div>
              <div v-if="s.description" class="hint">{{ s.description }}</div>
            </div>
            <div class="snip-actions">
              <button
                class="btn"
                :title="t('snippets.sendEnter')"
                @click="sendCmd(s, true)"
              >
                <Send :size="12" /> {{ t('snippets.sendEnter') }}
              </button>
              <button class="btn-icon" :title="t('common.copy')" @click="copyCmd(s)">
                <Copy :size="13" />
              </button>
              <button class="btn-icon" :title="t('common.edit')" @click="openEdit(s)">
                <Pencil :size="13" />
              </button>
              <button class="btn-icon danger" :title="t('common.delete')" @click="remove(s)">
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
.snippets-card {
  width: 680px;
}

.snip-top {
  display: flex;
  gap: 8px;
}

.snip-search {
  flex: 1;
}

.snip-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface);
}

.snip-form-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.snip-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 46vh;
  overflow-y: auto;
}

.snip-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
}

.snip-meta {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.snip-name {
  font-weight: 600;
  font-size: 13px;
}

.snip-cmd {
  font-size: 11.5px;
  color: var(--accent);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.snip-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.snip-empty {
  text-align: center;
  padding: 28px 12px;
  color: var(--text-muted);
}

.danger:hover {
  color: var(--danger);
}
</style>
