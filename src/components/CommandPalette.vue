<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import {
  Command,
  Palette,
  Search,
  Server,
  TerminalSquare,
} from 'lucide-vue-next'
import { displayGroupName, t } from '@/i18n'
import { THEMES } from '@/theme/themes'
import type { HostView, Snippet } from '@/types'

export interface PaletteItem {
  id: string
  group: string
  label: string
  sublabel?: string
  icon: 'action' | 'host' | 'snippet' | 'theme'
  run: () => void
}

const props = defineProps<{
  visible: boolean
  hosts: HostView[]
  snippets: Snippet[]
  actions: Array<{ id: string; label: string; sublabel?: string; run: () => void }>
}>()

const emit = defineEmits<{
  close: []
  connectHost: [host: HostView]
  runSnippet: [snippet: Snippet]
  switchTheme: [themeId: string]
}>()

const query = ref('')
const activeIdx = ref(0)
const inputEl = ref<HTMLInputElement | null>(null)

const allItems = computed<PaletteItem[]>(() => {
  const out: PaletteItem[] = []
  const actionGroup = t('palette.groupActions')
  for (const a of props.actions) {
    out.push({
      id: `act:${a.id}`,
      group: actionGroup,
      label: a.label,
      sublabel: a.sublabel,
      icon: 'action',
      run: a.run,
    })
  }
  const hostGroup = t('palette.groupHosts')
  for (const h of props.hosts) {
    out.push({
      id: `host:${h.id}`,
      group: hostGroup,
      label: h.name,
      sublabel: `${h.username}@${h.hostname}:${h.port} · ${displayGroupName(h.group)}`,
      icon: 'host',
      run: () => emit('connectHost', h),
    })
  }
  const snippetGroup = t('palette.groupSnippets')
  for (const s of props.snippets) {
    out.push({
      id: `snip:${s.id}`,
      group: snippetGroup,
      label: s.name,
      sublabel: s.command,
      icon: 'snippet',
      run: () => emit('runSnippet', s),
    })
  }
  const themeGroup = t('palette.groupThemes')
  for (const th of THEMES) {
    out.push({
      id: `theme:${th.id}`,
      group: themeGroup,
      label: th.name,
      sublabel: th.mode === 'light' ? t('common.light') : t('common.dark'),
      icon: 'theme',
      run: () => emit('switchTheme', th.id),
    })
  }
  return out
})

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return allItems.value
  return allItems.value.filter(
    (item) =>
      item.label.toLowerCase().includes(q) ||
      (item.sublabel ?? '').toLowerCase().includes(q) ||
      item.group.toLowerCase().includes(q)
  )
})

const grouped = computed(() => {
  const map = new Map<string, Array<{ item: PaletteItem; flatIndex: number }>>()
  filtered.value.forEach((item, idx) => {
    const arr = map.get(item.group) ?? []
    arr.push({ item, flatIndex: idx })
    map.set(item.group, arr)
  })
  return Array.from(map.entries())
})

watch(
  () => props.visible,
  (vis) => {
    if (vis) {
      query.value = ''
      activeIdx.value = 0
      nextTick(() => inputEl.value?.focus())
    }
  }
)

watch(filtered, (list) => {
  if (activeIdx.value >= list.length) activeIdx.value = 0
})

function execute(item?: PaletteItem) {
  if (!item) return
  emit('close')
  item.run()
}

function onKeydown(e: KeyboardEvent) {
  const len = filtered.value.length
  if (e.key === 'Escape') {
    e.preventDefault()
    emit('close')
  } else if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (len > 0) activeIdx.value = (activeIdx.value + 1) % len
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    if (len > 0) activeIdx.value = (activeIdx.value - 1 + len) % len
  } else if (e.key === 'Enter') {
    e.preventDefault()
    execute(filtered.value[activeIdx.value])
  }
}
</script>

<template>
  <div v-if="visible" class="palette-backdrop" @click.self="emit('close')">
    <div class="palette-card" @keydown="onKeydown">
      <div class="palette-input-wrap">
        <Search :size="16" class="palette-search-icon" />
        <input
          ref="inputEl"
          v-model="query"
          class="palette-input"
          :placeholder="t('palette.placeholder')"
        />
        <span class="palette-kbd">ESC</span>
      </div>

      <div class="palette-list">
        <div v-if="!filtered.length" class="palette-empty">
          {{ t('palette.empty') }}
        </div>
        <template v-for="[group, rows] in grouped" :key="group">
          <div class="palette-group">{{ group }}</div>
          <button
            v-for="{ item, flatIndex } in rows"
            :key="item.id"
            class="palette-item"
            :class="{ active: flatIndex === activeIdx }"
            @mouseenter="activeIdx = flatIndex"
            @click="execute(item)"
          >
            <span class="palette-item-icon">
              <Server v-if="item.icon === 'host'" :size="14" />
              <TerminalSquare v-else-if="item.icon === 'snippet'" :size="14" />
              <Palette v-else-if="item.icon === 'theme'" :size="14" />
              <Command v-else :size="14" />
            </span>
            <span class="palette-item-label">{{ item.label }}</span>
            <span v-if="item.sublabel" class="palette-item-sub mono">{{ item.sublabel }}</span>
          </button>
        </template>
      </div>

      <div class="palette-foot">
        <span>{{ t('palette.hint') }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.palette-backdrop {
  position: fixed;
  inset: 0;
  z-index: 400;
  background: rgba(5, 8, 14, 0.55);
  backdrop-filter: blur(3px);
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding-top: 12vh;
}

.palette-card {
  width: 580px;
  max-width: 92vw;
  max-height: 70vh;
  display: flex;
  flex-direction: column;
  background: var(--bg-sidebar);
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  box-shadow: 0 24px 64px rgba(0, 0, 0, 0.6);
  overflow: hidden;
}

.palette-input-wrap {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--border);
}

.palette-search-icon {
  color: var(--text-muted);
  flex-shrink: 0;
}

.palette-input {
  flex: 1;
  border: none;
  background: transparent;
  padding: 2px 0;
  font-size: 14px;
  color: var(--text-primary);
}

.palette-input:focus {
  border: none;
  outline: none;
}

.palette-kbd {
  font-size: 10px;
  padding: 2px 6px;
  border-radius: 4px;
  border: 1px solid var(--border);
  color: var(--text-muted);
  background: var(--bg-surface);
}

.palette-list {
  flex: 1;
  overflow-y: auto;
  padding: 6px;
}

.palette-group {
  font-size: 10.5px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--text-muted);
  padding: 8px 10px 4px;
}

.palette-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 10px;
  border-radius: 6px;
  text-align: left;
  color: var(--text-primary);
}

.palette-item.active {
  background: var(--accent-soft);
  color: var(--accent);
}

.palette-item-icon {
  display: inline-flex;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.palette-item.active .palette-item-icon {
  color: var(--accent);
}

.palette-item-label {
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
}

.palette-item-sub {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 55%;
}

.palette-empty {
  padding: 28px 16px;
  text-align: center;
  color: var(--text-muted);
  font-size: 12.5px;
}

.palette-foot {
  padding: 7px 14px;
  border-top: 1px solid var(--border);
  background: var(--bg-bar);
  font-size: 11px;
  color: var(--text-muted);
}
</style>
