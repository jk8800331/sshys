<script setup lang="ts">
import { computed, ref } from 'vue'
import { CheckCircle2, ChevronRight, ChevronsDownUp, ChevronsUpDown, Play, XCircle } from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { DEFAULT_GROUP_NAME, displayGroupName, t } from '@/i18n'
import type { BatchHostResult, HostView, Snippet } from '@/types'

const props = defineProps<{
  hosts: HostView[]
  snippets: Snippet[]
}>()

const selectedIds = ref<string[]>([])
const collapsedGroups = ref<Set<string>>(new Set())
const command = ref('df -h / && uptime')
const running = ref(false)
const results = ref<BatchHostResult[]>([])
const errorMsg = ref('')

const groupedHosts = computed(() => {
  const map = new Map<string, HostView[]>()
  for (const h of props.hosts) {
    const g = h.group?.trim() || DEFAULT_GROUP_NAME
    if (!map.has(g)) map.set(g, [])
    map.get(g)!.push(h)
  }
  return Array.from(map.entries())
})

const allGroupsCollapsed = computed(
  () => groupedHosts.value.length > 0 && groupedHosts.value.every(([g]) => collapsedGroups.value.has(g))
)

const allSelected = computed(
  () => props.hosts.length > 0 && selectedIds.value.length === props.hosts.length
)

function toggleGroupCollapse(group: string) {
  const next = new Set(collapsedGroups.value)
  if (next.has(group)) next.delete(group)
  else next.add(group)
  collapsedGroups.value = next
}

function toggleAllGroups() {
  if (allGroupsCollapsed.value) {
    collapsedGroups.value = new Set()
  } else {
    collapsedGroups.value = new Set(groupedHosts.value.map(([g]) => g))
  }
}

function selectedInGroupCount(list: HostView[]): number {
  return list.filter((h) => selectedIds.value.includes(h.id)).length
}

function isGroupAllSelected(list: HostView[]): boolean {
  return list.length > 0 && selectedInGroupCount(list) === list.length
}

function isGroupPartialSelected(list: HostView[]): boolean {
  const count = selectedInGroupCount(list)
  return count > 0 && count < list.length
}

function toggleGroupSelect(list: HostView[]) {
  const ids = list.map((h) => h.id)
  if (isGroupAllSelected(list)) {
    const set = new Set(ids)
    selectedIds.value = selectedIds.value.filter((x) => !set.has(x))
  } else {
    const set = new Set(selectedIds.value)
    for (const id of ids) set.add(id)
    selectedIds.value = Array.from(set)
  }
}

function toggleAll() {
  selectedIds.value = allSelected.value ? [] : props.hosts.map((h) => h.id)
}

function toggleHost(id: string) {
  if (selectedIds.value.includes(id)) {
    selectedIds.value = selectedIds.value.filter((x) => x !== id)
  } else {
    selectedIds.value.push(id)
  }
}

async function runBatch() {
  if (!selectedIds.value.length || !command.value.trim()) return
  running.value = true
  errorMsg.value = ''
  try {
    results.value = await api.batchExec(selectedIds.value, command.value)
  } catch (err) {
    errorMsg.value = String(err)
  } finally {
    running.value = false
  }
}
</script>

<template>
  <div class="batch">
    <div class="left">
      <div class="left-head">
        <span>{{ t('batch.targetHosts', { selected: selectedIds.length, total: hosts.length }) }}</span>
        <div class="head-actions">
          <button
            v-if="groupedHosts.length"
            class="btn-icon"
            style="padding: 3px"
            :title="allGroupsCollapsed ? t('batch.expandAllGroups') : t('batch.collapseAllGroups')"
            @click="toggleAllGroups"
          >
            <ChevronsUpDown v-if="allGroupsCollapsed" :size="13" />
            <ChevronsDownUp v-else :size="13" />
          </button>
          <button class="btn" style="padding: 3px 8px; font-size: 11px" @click="toggleAll">
            {{ allSelected ? t('batch.deselectAll') : t('batch.selectAll') }}
          </button>
        </div>
      </div>
      <div class="host-list">
        <div v-for="[group, list] in groupedHosts" :key="group" class="b-group">
          <div class="b-group-head" @click="toggleGroupCollapse(group)">
            <ChevronRight
              :size="13"
              class="b-chevron"
              :class="{ expanded: !collapsedGroups.has(group) }"
            />
            <input
              type="checkbox"
              :checked="isGroupAllSelected(list)"
              :indeterminate="isGroupPartialSelected(list)"
              :title="t('batch.toggleGroupSelect')"
              @click.stop
              @change="toggleGroupSelect(list)"
            />
            <span class="b-group-name">{{ displayGroupName(group) }}</span>
            <span class="b-group-count">{{ selectedInGroupCount(list) }}/{{ list.length }}</span>
          </div>
          <div v-show="!collapsedGroups.has(group)" class="b-group-items">
            <label v-for="h in list" :key="h.id" class="check-item">
              <input
                type="checkbox"
                :checked="selectedIds.includes(h.id)"
                @change="toggleHost(h.id)"
              />
              <div style="min-width: 0">
                <div class="h-name">{{ h.name }}</div>
                <div class="h-sub mono">{{ h.username }}@{{ h.hostname }}</div>
              </div>
            </label>
          </div>
        </div>
        <div v-if="!hosts.length" class="hint" style="padding: 16px">{{ t('batch.noHosts') }}</div>
      </div>
    </div>

    <div class="right">
      <div class="cmd-box">
        <div class="snippets-bar">
          <button
            v-for="s in snippets"
            :key="s.id"
            class="snip-chip"
            @click="command = s.command"
          >
            {{ s.name }}
          </button>
        </div>
        <div class="cmd-row">
          <textarea
            v-model="command"
            class="mono cmd-input"
            rows="2"
            :placeholder="t('batch.commandPlaceholder')"
            @keydown.meta.enter="runBatch"
            @keydown.ctrl.enter="runBatch"
          ></textarea>
          <button
            class="btn btn-primary run-btn"
            :disabled="running || !selectedIds.length || !command.trim()"
            @click="runBatch"
          >
            <Play :size="14" /> {{ running ? t('batch.running') : t('batch.run') }}
          </button>
        </div>
        <div v-if="errorMsg" class="err">{{ errorMsg }}</div>
      </div>

      <div class="results">
        <div v-if="!results.length && !running" class="empty">
          {{ t('batch.emptyHint') }}
        </div>
        <div v-for="r in results" :key="r.hostId" class="res-card" :class="r.ok ? 'is-ok' : 'is-fail'">
          <div class="res-head">
            <div class="res-title">
              <CheckCircle2 v-if="r.ok" :size="15" style="color: var(--accent)" />
              <XCircle v-else :size="15" style="color: var(--danger)" />
              <strong>{{ r.hostName }}</strong>
              <span class="mono muted">{{ r.hostname }}</span>
            </div>
            <div class="res-meta">
              <span class="badge" :class="r.ok ? 'badge-ok' : 'badge-err'">
                {{ r.error ? t('common.connectionFailed') : `exit ${r.exitCode}` }}
              </span>
              <span class="mono muted">{{ r.durationMs }} ms</span>
            </div>
          </div>
          <pre v-if="r.error" class="out err-out">{{ r.error }}</pre>
          <pre v-if="r.stdout" class="out">{{ r.stdout }}</pre>
          <pre v-if="r.stderr" class="out err-out">{{ r.stderr }}</pre>
          <pre v-if="!r.error && !r.stdout && !r.stderr" class="out muted">{{ t('batch.noOutput') }}</pre>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.batch {
  height: 100%;
  display: grid;
  grid-template-columns: 250px 1fr;
  gap: 12px;
  padding: 14px;
  min-height: 0;
}

.left {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-sidebar);
  box-shadow: inset 0 1px 0 color-mix(in srgb, var(--text-primary) 5%, transparent);
  min-height: 0;
}

.left-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 12px;
  border-bottom: 1px solid var(--border);
  font-weight: 500;
  font-size: 12.5px;
  letter-spacing: 0.01em;
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.host-list {
  flex: 1;
  overflow-y: auto;
  padding: 6px;
}

.b-group {
  margin-bottom: 4px;
}

.b-group-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 6px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  font-size: 12px;
  color: var(--text-secondary);
}

.b-group-head:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.b-chevron {
  flex-shrink: 0;
  color: var(--text-muted);
  transition: transform 0.15s ease;
}
.b-chevron.expanded {
  transform: rotate(90deg);
}

.b-group-name {
  flex: 1;
  min-width: 0;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.b-group-count {
  font-size: 10.5px;
  color: var(--text-muted);
  font-family: var(--font-mono);
}

.b-group-items {
  padding-left: 16px;
}

.check-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: 6px;
  cursor: pointer;
}

.check-item:hover {
  background: var(--bg-surface-hover);
}

.h-name {
  font-size: 13px;
}

.h-sub {
  font-size: 11px;
  color: var(--text-muted);
}

.right {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
}

.cmd-box {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background:
    linear-gradient(180deg, color-mix(in srgb, var(--bg-surface) 40%, var(--bg-sidebar)), var(--bg-sidebar) 110px);
  box-shadow: inset 0 1px 0 color-mix(in srgb, var(--text-primary) 5%, transparent);
}

.snippets-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.snip-chip {
  font-size: 11px;
  font-family: var(--font-mono);
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
  color: var(--text-secondary);
  transition: border-color 0.12s ease, color 0.12s ease, background 0.12s ease;
}

.snip-chip:hover {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  background: var(--accent-soft);
  color: var(--accent);
}

.cmd-row {
  display: flex;
  gap: 8px;
}

.cmd-input {
  flex: 1;
  resize: vertical;
}

.run-btn {
  min-width: 110px;
}

.err {
  color: var(--danger);
  font-size: 12px;
}

.results {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.res-card {
  border: 1px solid var(--border);
  border-left: 2px solid var(--border-strong);
  border-radius: var(--radius);
  background: var(--bg-sidebar);
  overflow: hidden;
}

.res-card.is-ok { border-left-color: var(--accent); }
.res-card.is-fail { border-left-color: var(--danger); }

.res-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 12px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border);
}

.res-title, .res-meta {
  display: flex;
  align-items: center;
  gap: 8px;
}

.muted {
  color: var(--text-muted);
  font-size: 12px;
}

.out {
  margin: 0;
  padding: 10px 12px;
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.55;
  white-space: pre-wrap;
  word-break: break-all;
  background: color-mix(in srgb, var(--bg-input) 55%, transparent);
}

.err-out {
  color: var(--danger);
  background: rgba(248, 113, 113, 0.05);
}

.empty {
  text-align: center;
  color: var(--text-muted);
  padding: 60px 12px;
  border: 1px dashed var(--border);
  border-radius: var(--radius);
}
</style>
