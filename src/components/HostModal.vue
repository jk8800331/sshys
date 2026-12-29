<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { confirm } from '@tauri-apps/plugin-dialog'
import { X } from 'lucide-vue-next'
import { DEFAULT_GROUP_NAME, displayGroupName, locale, t } from '@/i18n'
import { THEMES } from '@/theme/themes'
import type { AuthMethod, HostUpsertInput, HostView } from '@/types'

const props = defineProps<{
  visible: boolean
  editing: HostView | null
  defaultGroup?: string | null
  allHosts: HostView[]
}>()

const existingGroups = computed(() => {
  const set = new Set<string>()
  for (const h of props.allHosts) {
    const g = h.group?.trim() || DEFAULT_GROUP_NAME
    set.add(g)
  }
  return Array.from(set).sort((a, b) => a.localeCompare(b, locale.value))
})

const emit = defineEmits<{
  close: []
  save: [payload: HostUpsertInput]
}>()

const name = ref('')
const group = ref('')
const hostname = ref('')
const port = ref(22)
const username = ref('root')
const authMethod = ref<AuthMethod>('password')
const password = ref('')
const keyPath = ref('~/.ssh/id_ed25519')
const keyPassphrase = ref('')
const proxyJump = ref('')
const terminalTheme = ref('follow-ui')
const tagsText = ref('')
const description = ref('')

const identityChanged = computed(() => {
  const host = props.editing
  if (!host) return false
  const parsedPort = Number(port.value)
  const validPort =
    Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535 ? parsedPort : 22
  if (host.hostname.trim().toLowerCase() !== hostname.value.trim().toLowerCase()) return true
  if (host.port !== validPort) return true
  if (host.username !== username.value.trim()) return true
  if (host.authMethod !== authMethod.value) return true
  if (authMethod.value === 'key') {
    const nextKey = keyPath.value.trim() || '~/.ssh/id_ed25519'
    const oldKey = host.keyPath?.trim() || '~/.ssh/id_ed25519'
    if (nextKey !== oldKey) return true
  }
  if ((host.proxyJump?.trim() || '') !== (proxyJump.value.trim() || '')) return true
  return false
})

watch(
  () => [props.visible, props.editing, props.defaultGroup] as const,
  ([vis, host, defGroup]) => {
    if (!vis) {
      password.value = ''
      keyPassphrase.value = ''
      return
    }
    if (host) {
      name.value = host.name
      group.value = host.group
      hostname.value = host.hostname
      port.value = host.port
      username.value = host.username
      authMethod.value = host.authMethod
      password.value = ''
      keyPath.value = host.keyPath ?? '~/.ssh/id_ed25519'
      keyPassphrase.value = ''
      proxyJump.value = host.proxyJump ?? ''
      terminalTheme.value = host.terminalTheme ?? 'follow-ui'
      tagsText.value = host.tags.join(', ')
      description.value = host.description
    } else {
      name.value = ''
      group.value = defGroup?.trim() || t('common.defaultGroupSeed')
      hostname.value = ''
      port.value = 22
      username.value = 'root'
      authMethod.value = 'password'
      password.value = ''
      keyPath.value = '~/.ssh/id_ed25519'
      keyPassphrase.value = ''
      proxyJump.value = ''
      terminalTheme.value = 'follow-ui'
      tagsText.value = ''
      description.value = ''
    }
  },
  { immediate: true }
)

async function handleSubmit() {
  if (!name.value.trim() || !hostname.value.trim() || !username.value.trim()) return
  if (
    identityChanged.value &&
    !(await confirm(t('hostModal.identityConfirm')))
  ) {
    return
  }
  const parsedPort = Number(port.value)
  const validPort =
    Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535 ? parsedPort : 22
  emit('save', {
    id: props.editing?.id ?? null,
    name: name.value.trim(),
    group: group.value.trim() || DEFAULT_GROUP_NAME,
    hostname: hostname.value.trim(),
    port: validPort,
    username: username.value.trim(),
    authMethod: authMethod.value,
    keyPath: authMethod.value === 'key' ? keyPath.value.trim() : null,
    proxyJump: proxyJump.value.trim() || null,
    terminalTheme: terminalTheme.value === 'follow-ui' ? null : terminalTheme.value,
    tags: tagsText.value
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean),
    description: description.value.trim(),
    password: authMethod.value === 'password' && password.value ? password.value : null,
    keyPassphrase: authMethod.value === 'key' && keyPassphrase.value ? keyPassphrase.value : null,
  })
}
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="emit('close')">
    <div class="modal-card">
      <div class="modal-header">
        <h3>{{ editing ? t('hostModal.editTitle', { name: editing.name }) : t('hostModal.addTitle') }}</h3>
        <button class="btn-icon" :title="t('common.close')" @click="emit('close')"><X :size="16" /></button>
      </div>
      <div class="modal-body">
        <div class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.nameLabel') }}</label>
            <input v-model="name" :placeholder="t('hostModal.namePlaceholder')" />
          </div>
          <div class="field">
            <label>{{ t('hostModal.groupLabel') }}</label>
            <input v-model="group" :placeholder="t('hostModal.groupPlaceholder')" />
            <div v-if="existingGroups.length" class="group-chips">
              <button
                v-for="g in existingGroups"
                :key="g"
                type="button"
                class="group-chip"
                :class="{ active: group.trim() === g }"
                @click="group = g"
              >
                {{ displayGroupName(g) }}
              </button>
            </div>
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.hostnameLabel') }}</label>
            <input v-model="hostname" class="mono" placeholder="10.0.1.11" />
          </div>
          <div class="field">
            <label>{{ t('hostModal.portLabel') }}</label>
            <input v-model.number="port" type="number" class="mono" min="1" max="65535" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.usernameLabel') }}</label>
            <input v-model="username" class="mono" placeholder="root / deploy" />
          </div>
          <div class="field">
            <label>{{ t('hostModal.authMethodLabel') }}</label>
            <select v-model="authMethod">
              <option value="password">{{ t('hostModal.authPassword') }}</option>
              <option value="key">{{ t('hostModal.authKey') }}</option>
            </select>
          </div>
        </div>

        <div v-if="authMethod === 'password'" class="field">
          <label>{{ t('hostModal.passwordLabel') }}</label>
          <input
            v-model="password"
            type="password"
            :placeholder="
              editing?.hasPassword
                ? t('hostModal.passwordPlaceholderSaved')
                : t('hostModal.passwordPlaceholderNew')
            "
          />
          <span class="hint">{{ t('hostModal.passwordHint') }}</span>
        </div>

        <div v-else class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.keyPathLabel') }}</label>
            <input v-model="keyPath" class="mono" placeholder="~/.ssh/id_ed25519" />
          </div>
          <div class="field">
            <label>{{ t('hostModal.keyPassphraseLabel') }}</label>
            <input v-model="keyPassphrase" type="password" :placeholder="t('hostModal.keyPassphrasePlaceholder')" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.proxyJumpLabel') }}</label>
            <select v-model="proxyJump">
              <option value="">{{ t('hostModal.proxyDirect') }}</option>
              <option
                v-for="h in allHosts.filter((x) => x.id !== editing?.id)"
                :key="h.id"
                :value="h.name"
              >
                {{ h.name }} ({{ h.hostname }})
              </option>
            </select>
          </div>
          <div class="field">
            <label>{{ t('hostModal.tagsLabel') }}</label>
            <input v-model="tagsText" placeholder="java, tms, mysql" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('hostModal.terminalThemeLabel') }}</label>
            <select v-model="terminalTheme">
              <option value="follow-ui">{{ t('hostModal.followGlobalSettings') }}</option>
              <option v-for="th in THEMES" :key="th.id" :value="th.id">
                {{ th.name }} ({{ th.mode === 'light' ? t('common.light') : t('common.dark') }})
              </option>
            </select>
          </div>
          <div class="field">
            <label>{{ t('hostModal.descriptionLabel') }}</label>
            <input v-model="description" :placeholder="t('hostModal.descriptionPlaceholder')" />
          </div>
        </div>
        <div v-if="identityChanged" class="identity-warning">
          {{ t('hostModal.identityWarning') }}
        </div>
      </div>
      <div class="modal-footer">
        <button class="btn" @click="emit('close')">{{ t('common.cancel') }}</button>
        <button
          class="btn btn-primary"
          :disabled="!name.trim() || !hostname.trim() || !username.trim()"
          @click="handleSubmit"
        >
          {{ t('hostModal.save') }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.group-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-top: 2px;
}

.group-chip {
  font-size: 11px;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
  color: var(--text-secondary);
}

.group-chip:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.group-chip.active {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent);
}

.identity-warning {
  margin-top: 10px;
  padding: 8px 10px;
  border: 1px solid var(--accent);
  border-radius: 6px;
  background: var(--accent-soft);
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.5;
}
</style>
