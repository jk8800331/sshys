<script setup lang="ts">
import { ref } from 'vue'
import { Activity, RefreshCw, TerminalSquare } from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { displayGroupName, t } from '@/i18n'
import type { HostStatus, HostView } from '@/types'

const props = defineProps<{
  hosts: HostView[]
}>()

const emit = defineEmits<{
  connect: [host: HostView]
}>()

const statuses = ref<Record<string, HostStatus>>({})
const loading = ref(false)

async function refreshAll() {
  if (!props.hosts.length) return
  loading.value = true
  try {
    const list = await api.fetchStatuses(props.hosts.map((h) => h.id))
    const map: Record<string, HostStatus> = {}
    for (const s of list) map[s.hostId] = s
    statuses.value = map
  } finally {
    loading.value = false
  }
}

function pctColor(val?: number | null): string {
  if (val == null) return 'var(--border-strong)'
  if (val >= 85) return 'var(--danger)'
  if (val >= 65) return 'var(--warn)'
  return 'var(--accent)'
}
</script>

<template>
  <div class="status-view">
    <div class="head">
      <div class="title">
        <Activity :size="16" style="color: var(--accent)" />
        <span>{{ t('status.title') }}</span>
      </div>
      <button class="btn btn-primary" :disabled="loading || !hosts.length" @click="refreshAll">
        <RefreshCw :size="14" :class="{ spin: loading }" />
        {{ loading ? t('status.loading') : t('status.probeAll') }}
      </button>
    </div>

    <div v-if="!hosts.length" class="empty">{{ t('status.noHosts') }}</div>

    <div v-else class="grid">
      <div v-for="h in hosts" :key="h.id" class="card">
        <div class="card-top">
          <div>
            <div class="card-name">
              <span
                class="dot"
                :class="
                  !statuses[h.id]
                    ? 'dot-idle'
                    : statuses[h.id].online
                      ? 'dot-on'
                      : 'dot-off'
                "
              ></span>
              <strong>{{ h.name }}</strong>
              <span class="badge">{{ displayGroupName(h.group) }}</span>
            </div>
            <div class="card-sub mono">{{ h.username }}@{{ h.hostname }}:{{ h.port }}</div>
          </div>
          <button class="btn-icon" :title="t('status.openTerminal')" @click="emit('connect', h)">
            <TerminalSquare :size="15" />
          </button>
        </div>

        <template v-if="statuses[h.id]?.online">
          <div class="metrics">
            <div class="metric">
              <div class="m-label">
                <span>CPU</span>
                <span class="mono">{{ statuses[h.id].cpuPercent?.toFixed(1) ?? '-' }}%</span>
              </div>
              <div class="bar">
                <div
                  class="fill"
                  :style="{
                    width: `${Math.min(100, statuses[h.id].cpuPercent ?? 0)}%`,
                    background: pctColor(statuses[h.id].cpuPercent),
                  }"
                ></div>
              </div>
            </div>

            <div class="metric">
              <div class="m-label">
                <span>{{ t('status.memory') }}</span>
                <span class="mono">
                  {{ statuses[h.id].memUsedMb ?? '-' }}/{{ statuses[h.id].memTotalMb ?? '-' }} MB
                </span>
              </div>
              <div class="bar">
                <div
                  class="fill"
                  :style="{
                    width: `${Math.min(100, statuses[h.id].memPercent ?? 0)}%`,
                    background: pctColor(statuses[h.id].memPercent),
                  }"
                ></div>
              </div>
            </div>

            <div class="metric">
              <div class="m-label">
                <span>{{ t('status.disk') }}</span>
                <span class="mono">
                  {{ statuses[h.id].diskUsed ?? '-' }} / {{ statuses[h.id].diskTotal ?? '-' }}
                </span>
              </div>
              <div class="bar">
                <div
                  class="fill"
                  :style="{
                    width: `${Math.min(100, statuses[h.id].diskPercent ?? 0)}%`,
                    background: pctColor(statuses[h.id].diskPercent),
                  }"
                ></div>
              </div>
            </div>
          </div>

          <div class="card-foot mono">
            <span>{{ statuses[h.id].latencyMs }} ms</span>
            <span>load {{ statuses[h.id].loadAvg || '-' }}</span>
            <span class="up">{{ statuses[h.id].uptime || '-' }}</span>
          </div>
        </template>

        <div v-else-if="statuses[h.id] && !statuses[h.id].online" class="err-box">
          {{ statuses[h.id].error || t('common.connectionFailed') }}
        </div>

        <div v-else class="idle-box">
          {{ t('status.idleHint') }}
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.status-view {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 14px;
  gap: 14px;
  overflow-y: auto;
}

.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 600;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  gap: 14px;
}

.card {
  --card-highlight: color-mix(in srgb, var(--text-primary) 6%, transparent);
  border: 1px solid var(--border);
  border-radius: 12px;
  background: linear-gradient(180deg, color-mix(in srgb, var(--bg-surface) 42%, var(--bg-sidebar)), var(--bg-sidebar) 90px);
  box-shadow: inset 0 1px 0 var(--card-highlight), 0 1px 3px rgba(0, 0, 0, 0.18);
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  transition: border-color 0.16s ease, transform 0.16s ease, box-shadow 0.16s ease;
}

.card:hover {
  border-color: var(--border-strong);
  transform: translateY(-1px);
  box-shadow: inset 0 1px 0 var(--card-highlight), 0 6px 18px rgba(0, 0, 0, 0.24);
}

.card-top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
}

.card-name {
  display: flex;
  align-items: center;
  gap: 7px;
}

.card-name strong {
  letter-spacing: 0.01em;
}

.card-sub {
  margin-top: 3px;
  font-size: 11px;
  color: var(--text-muted);
  letter-spacing: 0.01em;
}

.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
}

.dot-on { background: var(--accent); box-shadow: 0 0 8px color-mix(in srgb, var(--accent) 70%, transparent); }
.dot-off { background: var(--danger); box-shadow: 0 0 8px color-mix(in srgb, var(--danger) 60%, transparent); }
.dot-idle { background: var(--text-muted); }

.metrics {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.m-label {
  display: flex;
  justify-content: space-between;
  font-size: 11px;
  color: var(--text-secondary);
  margin-bottom: 4px;
}

.bar {
  height: 5px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--bg-input) 65%, var(--border));
  box-shadow: inset 0 1px 1px rgba(0, 0, 0, 0.22);
  overflow: hidden;
}

.fill {
  height: 100%;
  border-radius: 999px;
  transition: width 0.35s ease;
}

.card-foot {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--text-muted);
  border-top: 1px solid var(--border);
  padding-top: 9px;
  letter-spacing: 0.01em;
}

.up {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.err-box {
  font-size: 12px;
  color: var(--danger);
  background: var(--danger-soft);
  border: 1px solid color-mix(in srgb, var(--danger) 22%, transparent);
  padding: 8px 10px;
  border-radius: 7px;
}

.idle-box {
  font-size: 12px;
  color: var(--text-muted);
  padding: 12px 0;
  border: 1px dashed var(--border);
  border-radius: 7px;
  text-align: center;
}

.empty {
  text-align: center;
  color: var(--text-muted);
  padding: 60px;
  border: 1px dashed var(--border);
  border-radius: 12px;
}

.spin {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}
</style>
