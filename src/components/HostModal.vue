<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { X } from 'lucide-vue-next'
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
    const g = h.group?.trim() || '默认分组'
    set.add(g)
  }
  return Array.from(set).sort((a, b) => a.localeCompare(b, 'zh-CN'))
})

const emit = defineEmits<{
  close: []
  save: [payload: HostUpsertInput]
}>()

const name = ref('')
const group = ref('生产环境')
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
      group.value = defGroup?.trim() || '生产环境'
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

function handleSubmit() {
  if (!name.value.trim() || !hostname.value.trim() || !username.value.trim()) return
  if (
    identityChanged.value &&
    !window.confirm(
      '已修改主机的连接身份（地址/端口/用户名/跳板机/认证方式/密钥）。保存后会清除原来保存的密码或私钥口令，且需要重新填写才能自动登录。是否继续？'
    )
  ) {
    return
  }
  const parsedPort = Number(port.value)
  const validPort =
    Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535 ? parsedPort : 22
  emit('save', {
    id: props.editing?.id ?? null,
    name: name.value.trim(),
    group: group.value.trim() || '默认分组',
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
        <h3>{{ editing ? `编辑主机 · ${editing.name}` : '新增 SSH 主机' }}</h3>
        <button class="btn-icon" @click="emit('close')"><X :size="16" /></button>
      </div>
      <div class="modal-body">
        <div class="field-grid">
          <div class="field">
            <label>别名 *</label>
            <input v-model="name" placeholder="例如 prod-tms-01" />
          </div>
          <div class="field">
            <label>分组（可输入新分组或点选已有分组）</label>
            <input v-model="group" placeholder="生产环境 / 测试环境" />
            <div v-if="existingGroups.length" class="group-chips">
              <button
                v-for="g in existingGroups"
                :key="g"
                type="button"
                class="group-chip"
                :class="{ active: group.trim() === g }"
                @click="group = g"
              >
                {{ g }}
              </button>
            </div>
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>主机地址 (IP / 域名) *</label>
            <input v-model="hostname" class="mono" placeholder="10.0.1.11" />
          </div>
          <div class="field">
            <label>端口</label>
            <input v-model.number="port" type="number" class="mono" min="1" max="65535" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>用户名 *</label>
            <input v-model="username" class="mono" placeholder="root / deploy" />
          </div>
          <div class="field">
            <label>认证方式</label>
            <select v-model="authMethod">
              <option value="password">密码（存系统凭据库自动登录）</option>
              <option value="key">SSH 私钥</option>
            </select>
          </div>
        </div>

        <div v-if="authMethod === 'password'" class="field">
          <label>登录密码</label>
          <input
            v-model="password"
            type="password"
            :placeholder="
              editing?.hasPassword
                ? '已保存（仅改备注/分组时可留空；连接身份变更会清除）'
                : '将加密保存到系统钥匙串 / 凭据管理器'
            "
          />
          <span class="hint">绝不写入明文配置；开启多端同步后会使用主密码 E2EE 加密同步。</span>
        </div>

        <div v-else class="field-grid">
          <div class="field">
            <label>私钥路径</label>
            <input v-model="keyPath" class="mono" placeholder="~/.ssh/id_ed25519" />
          </div>
          <div class="field">
            <label>私钥口令（可选）</label>
            <input v-model="keyPassphrase" type="password" placeholder="无口令可留空" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>跳板机 ProxyJump（可选）</label>
            <select v-model="proxyJump">
              <option value="">直连（不使用跳板）</option>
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
            <label>标签（逗号分隔）</label>
            <input v-model="tagsText" placeholder="java, tms, mysql" />
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>专属终端配色（随多端同步）</label>
            <select v-model="terminalTheme">
              <option value="follow-ui">跟随全局设置</option>
              <option v-for="t in THEMES" :key="t.id" :value="t.id">
                {{ t.name }} ({{ t.mode === 'light' ? '浅色' : '深色' }})
              </option>
            </select>
          </div>
          <div class="field">
            <label>备注</label>
            <input v-model="description" placeholder="例如：生产主 TMS 后端节点 01" />
          </div>
        </div>
        <div v-if="identityChanged" class="identity-warning">
          修改了连接身份（地址、端口、用户名、跳板机、认证方式或密钥）。保存后会清除该主机原来保存的密码/私钥口令，避免旧凭据被发送到新目标。
        </div>
      </div>
      <div class="modal-footer">
        <button class="btn" @click="emit('close')">取消</button>
        <button
          class="btn btn-primary"
          :disabled="!name.trim() || !hostname.trim() || !username.trim()"
          @click="handleSubmit"
        >
          保存主机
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
