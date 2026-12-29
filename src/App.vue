<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import {
  Activity,
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Cloud,
  FileCode2,
  FolderSync,
  FolderTree,
  Info,
  KeyRound,
  Layers,
  List,
  Lock,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Plus,
  Search,
  Server,
  TerminalSquare,
  Trash2,
  X,
  XCircle,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { activeTheme, initAppearance, THEMES, type TerminalThemeChoice } from '@/theme/themes'
import type {
  HostUpsertInput,
  HostView,
  ImportResult,
  Snippet,
  SyncSummary,
  TerminalTab,
  ToastType,
  WorkspaceView,
} from '@/types'
import HostModal from './components/HostModal.vue'
import TerminalPane from './components/TerminalPane.vue'
import SftpView from './components/SftpView.vue'
import BatchView from './components/BatchView.vue'
import StatusView from './components/StatusView.vue'
import SyncModal from './components/SyncModal.vue'
import ImportModal from './components/ImportModal.vue'
import AppearanceModal from './components/AppearanceModal.vue'

interface ToastItem {
  id: number
  text: string
  type: ToastType
}

interface HostKeyRequestPayload {
  requestId: string
  hostLabel: string
  targetKey: string
  algorithm: string
  fingerprint: string
}

interface HostListPrefs {
  viewMode: 'grouped' | 'flat'
  collapsedGroups: string[]
  sidebarWidth: number
  sidebarCollapsed: boolean
}

const HOST_PREFS_KEY = 'sshys:hostListPrefs'
const DEFAULT_SIDEBAR_WIDTH = 268
const MIN_SIDEBAR_WIDTH = 200
const MAX_SIDEBAR_WIDTH = 480

function clampSidebarWidth(w: number): number {
  const maxByViewport =
    typeof window !== 'undefined'
      ? Math.max(MIN_SIDEBAR_WIDTH, window.innerWidth - 360)
      : MAX_SIDEBAR_WIDTH
  const numeric = Number.isFinite(w) ? w : DEFAULT_SIDEBAR_WIDTH
  return Math.round(Math.min(MAX_SIDEBAR_WIDTH, maxByViewport, Math.max(MIN_SIDEBAR_WIDTH, numeric)))
}

function loadHostListPrefs(): HostListPrefs {
  try {
    const raw = localStorage.getItem(HOST_PREFS_KEY)
    if (!raw) {
      return {
        viewMode: 'grouped',
        collapsedGroups: [],
        sidebarWidth: DEFAULT_SIDEBAR_WIDTH,
        sidebarCollapsed: false,
      }
    }
    const parsed = JSON.parse(raw) as Partial<HostListPrefs>
    return {
      viewMode: parsed.viewMode === 'flat' ? 'flat' : 'grouped',
      collapsedGroups: Array.isArray(parsed.collapsedGroups)
        ? parsed.collapsedGroups.filter((g): g is string => typeof g === 'string')
        : [],
      sidebarWidth:
        typeof parsed.sidebarWidth === 'number'
          ? Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Math.round(parsed.sidebarWidth)))
          : DEFAULT_SIDEBAR_WIDTH,
      sidebarCollapsed: parsed.sidebarCollapsed === true,
    }
  } catch {
    return {
      viewMode: 'grouped',
      collapsedGroups: [],
      sidebarWidth: DEFAULT_SIDEBAR_WIDTH,
      sidebarCollapsed: false,
    }
  }
}

const initialPrefs = loadHostListPrefs()

const hosts = ref<HostView[]>([])
const snippets = ref<Snippet[]>([])
const search = ref('')
const hostViewMode = ref<'grouped' | 'flat'>(initialPrefs.viewMode)
const collapsedGroups = ref<Set<string>>(new Set(initialPrefs.collapsedGroups))
const sidebarWidth = ref<number>(initialPrefs.sidebarWidth)
const sidebarCollapsed = ref<boolean>(initialPrefs.sidebarCollapsed)
const isResizingSidebar = ref(false)
const viewportWidth = ref(typeof window !== 'undefined' ? window.innerWidth : 1280)

const effectiveSidebarWidth = computed(() => {
  const maxByViewport = Math.max(MIN_SIDEBAR_WIDTH, viewportWidth.value - 360)
  return Math.round(Math.min(MAX_SIDEBAR_WIDTH, maxByViewport, Math.max(MIN_SIDEBAR_WIDTH, sidebarWidth.value)))
})

const activeView = ref<WorkspaceView>('terminal')
const tabs = ref<TerminalTab[]>([])
const activeTabId = ref<string | null>(null)
const selectedHostId = ref<string | null>(null)

const showHostModal = ref(false)
const editingHost = ref<HostView | null>(null)
const hostModalDefaultGroup = ref<string | null>(null)
const showSyncModal = ref(false)
const showImportModal = ref(false)
const showAppearanceModal = ref(false)
const dataDir = ref('')

// Inline group rename state
const renamingGroup = ref<string | null>(null)
const renameInput = ref('')
const renameInputEl = ref<HTMLInputElement | null>(null)

// Drag host between groups
const draggingHostId = ref<string | null>(null)
const dragOverGroup = ref<string | null>(null)

// Floating toast notification (always above modals)
const toast = ref<ToastItem | null>(null)
let toastSeq = 0
let toastTimer: ReturnType<typeof setTimeout> | null = null

initAppearance()

function saveHostListPrefs() {
  try {
    const payload: HostListPrefs = {
      viewMode: hostViewMode.value,
      collapsedGroups: Array.from(collapsedGroups.value),
      sidebarWidth: sidebarWidth.value,
      sidebarCollapsed: sidebarCollapsed.value,
    }
    localStorage.setItem(HOST_PREFS_KEY, JSON.stringify(payload))
  } catch {
    // ignore storage errors
  }
}

watch([hostViewMode, sidebarCollapsed], saveHostListPrefs)

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value
}

function resetSidebarWidth() {
  sidebarWidth.value = clampSidebarWidth(DEFAULT_SIDEBAR_WIDTH)
  saveHostListPrefs()
}

let resizeStartX = 0
let resizeStartWidth = DEFAULT_SIDEBAR_WIDTH
let resizePointerId: number | null = null
let resizeTargetEl: HTMLElement | null = null

function startSidebarResize(e: PointerEvent) {
  if (e.button !== 0 || sidebarCollapsed.value) return
  e.preventDefault()
  isResizingSidebar.value = true
  resizeStartX = e.clientX
  resizeStartWidth = effectiveSidebarWidth.value
  resizePointerId = e.pointerId
  resizeTargetEl = e.currentTarget as HTMLElement | null
  resizeTargetEl?.setPointerCapture?.(e.pointerId)
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'
  window.addEventListener('pointermove', onSidebarResizeMove)
  window.addEventListener('pointerup', stopSidebarResize)
  window.addEventListener('pointercancel', stopSidebarResize)
}

function onSidebarResizeMove(e: PointerEvent) {
  if (!isResizingSidebar.value) return
  sidebarWidth.value = clampSidebarWidth(resizeStartWidth + (e.clientX - resizeStartX))
}

function stopSidebarResize() {
  if (!isResizingSidebar.value) return
  isResizingSidebar.value = false
  if (resizePointerId !== null && resizeTargetEl?.hasPointerCapture?.(resizePointerId)) {
    resizeTargetEl.releasePointerCapture(resizePointerId)
  }
  resizePointerId = null
  resizeTargetEl = null
  document.body.style.cursor = ''
  document.body.style.userSelect = ''
  window.removeEventListener('pointermove', onSidebarResizeMove)
  window.removeEventListener('pointerup', stopSidebarResize)
  window.removeEventListener('pointercancel', stopSidebarResize)
  saveHostListPrefs()
}

function onWindowResize() {
  viewportWidth.value = window.innerWidth
}

function notify(text: string, type: ToastType = 'success') {
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
  const id = ++toastSeq
  toast.value = { id, text, type }
  const duration = type === 'error' ? 5500 : type === 'warning' ? 4500 : 3500
  toastTimer = setTimeout(() => {
    if (toast.value?.id === id) toast.value = null
    toastTimer = null
  }, duration)
}

function dismissToast() {
  if (toastTimer) {
    clearTimeout(toastTimer)
    toastTimer = null
  }
  toast.value = null
}

async function reload() {
  try {
    hosts.value = await api.listHosts()
    snippets.value = await api.listSnippets()
    if (selectedHostId.value && !hosts.value.some((h) => h.id === selectedHostId.value)) {
      selectedHostId.value = hosts.value[0]?.id ?? null
    } else if (!selectedHostId.value && hosts.value.length > 0) {
      selectedHostId.value = hosts.value[0].id
    }
  } catch (e) {
    notify(`加载主机列表失败：${String(e)}`, 'error')
  }
}

let unlistenHostKey: UnlistenFn | null = null

onMounted(async () => {
  window.addEventListener('resize', onWindowResize)
  try {
    unlistenHostKey = await listen<HostKeyRequestPayload>('ssh:host-key-request', (event) => {
      const payload = event.payload
      const accepted = window.confirm(
        `首次连接到主机「${payload.hostLabel}」(${payload.targetKey})。\n\n` +
          `服务器 SSH 主机密钥指纹（${payload.algorithm}）：\n${payload.fingerprint}\n\n` +
          '请通过可信渠道核对指纹。仅在确认指纹正确后选择“确定”，否则选择“取消”。\n\n' +
          '是否信任该主机并继续连接？'
      )
      void api.respondHostKey(payload.requestId, accepted).catch((e) => {
        notify(`主机指纹确认失败：${String(e)}`, 'error')
      })
    })
  } catch (e) {
    notify(`监听主机指纹确认请求失败：${String(e)}`, 'error')
  }
  await reload()
  dataDir.value = await api.getDataDir().catch(() => '')
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', onWindowResize)
  stopSidebarResize()
  unlistenHostKey?.()
  unlistenHostKey = null
})

const isSearching = computed(() => search.value.trim().length > 0)

const filteredHosts = computed(() => {
  const q = search.value.trim().toLowerCase()
  if (!q) return hosts.value
  return hosts.value.filter((h) =>
    [h.name, h.hostname, h.username, h.group, h.description, ...h.tags]
      .join(' ')
      .toLowerCase()
      .includes(q)
  )
})

const groupedHosts = computed(() => {
  const map = new Map<string, HostView[]>()
  for (const h of filteredHosts.value) {
    const g = h.group?.trim() || '默认分组'
    if (!map.has(g)) map.set(g, [])
    map.get(g)!.push(h)
  }
  return Array.from(map.entries())
})

const allGroupsCollapsed = computed(() => {
  if (!groupedHosts.value.length) return false
  return groupedHosts.value.every(([g]) => collapsedGroups.value.has(g))
})

function isGroupCollapsed(group: string): boolean {
  if (isSearching.value) return false
  return collapsedGroups.value.has(group)
}

function toggleGroup(group: string) {
  if (renamingGroup.value === group) return
  const next = new Set(collapsedGroups.value)
  if (next.has(group)) {
    next.delete(group)
  } else {
    next.add(group)
  }
  collapsedGroups.value = next
  saveHostListPrefs()
}

function toggleAllGroups() {
  if (isSearching.value || !groupedHosts.value.length) return
  if (allGroupsCollapsed.value) {
    const next = new Set(collapsedGroups.value)
    for (const [g] of groupedHosts.value) next.delete(g)
    collapsedGroups.value = next
  } else {
    const next = new Set(collapsedGroups.value)
    for (const [g] of groupedHosts.value) next.add(g)
    collapsedGroups.value = next
  }
  saveHostListPrefs()
}

function toggleHostViewMode() {
  hostViewMode.value = hostViewMode.value === 'grouped' ? 'flat' : 'grouped'
}

function openAddHost(defaultGroup?: string) {
  editingHost.value = null
  hostModalDefaultGroup.value = defaultGroup ?? null
  showHostModal.value = true
}

function openEditHost(host: HostView) {
  editingHost.value = host
  hostModalDefaultGroup.value = null
  showHostModal.value = true
}

async function handleSaveHost(payload: HostUpsertInput) {
  try {
    await api.upsertHost(payload)
    showHostModal.value = false
    hostModalDefaultGroup.value = null
    // Make sure target group is expanded so user sees the saved host
    const targetGroup = payload.group.trim() || '默认分组'
    if (collapsedGroups.value.has(targetGroup)) {
      const next = new Set(collapsedGroups.value)
      next.delete(targetGroup)
      collapsedGroups.value = next
      saveHostListPrefs()
    }
    await reload()
    notify(`已保存主机「${payload.name}」`, 'success')
  } catch (e) {
    notify(`保存主机失败：${String(e)}`, 'error')
  }
}

async function handleDeleteHost(host: HostView) {
  if (!window.confirm(`确认删除主机「${host.name}」？`)) return
  try {
    await api.deleteHost(host.id)
    if (selectedHostId.value === host.id) selectedHostId.value = null
    await reload()
    notify(`已删除主机「${host.name}」`, 'success')
  } catch (e) {
    notify(`删除主机失败：${String(e)}`, 'error')
  }
}

async function startRenameGroup(group: string) {
  renamingGroup.value = group
  renameInput.value = group
  await nextTick()
  renameInputEl.value?.focus()
  renameInputEl.value?.select()
}

function cancelRenameGroup() {
  renamingGroup.value = null
  renameInput.value = ''
}

async function commitRenameGroup(oldGroup: string) {
  if (renamingGroup.value !== oldGroup) return
  const nextName = renameInput.value.trim()
  cancelRenameGroup()
  if (!nextName) {
    notify('分组名称不能为空', 'warning')
    return
  }
  if (nextName === oldGroup) return
  try {
    const count = await api.renameGroup(oldGroup, nextName)
    if (collapsedGroups.value.has(oldGroup)) {
      const next = new Set(collapsedGroups.value)
      next.delete(oldGroup)
      next.add(nextName)
      collapsedGroups.value = next
      saveHostListPrefs()
    }
    await reload()
    notify(`已将分组「${oldGroup}」重命名为「${nextName}」（更新 ${count} 台主机）`, 'success')
  } catch (e) {
    notify(`重命名分组失败：${String(e)}`, 'error')
  }
}

function onHostDragStart(e: DragEvent, host: HostView) {
  draggingHostId.value = host.id
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', host.id)
  }
}

function onHostDragEnd() {
  draggingHostId.value = null
  dragOverGroup.value = null
}

function onGroupDragOver(e: DragEvent, group: string) {
  if (!draggingHostId.value) return
  const h = hosts.value.find((x) => x.id === draggingHostId.value)
  const srcGroup = h ? (h.group?.trim() || '默认分组') : ''
  if (srcGroup === group) return
  e.preventDefault()
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
  dragOverGroup.value = group
}

function onGroupDragLeave(e: DragEvent, group: string) {
  const current = e.currentTarget as HTMLElement | null
  const related = e.relatedTarget as Node | null
  if (current && related && current.contains(related)) return
  if (dragOverGroup.value === group) dragOverGroup.value = null
}

async function onGroupDrop(e: DragEvent, targetGroup: string) {
  e.preventDefault()
  const hostId = draggingHostId.value || e.dataTransfer?.getData('text/plain') || ''
  draggingHostId.value = null
  dragOverGroup.value = null
  if (!hostId) return
  const host = hosts.value.find((x) => x.id === hostId)
  if (!host) return
  const srcGroup = host.group?.trim() || '默认分组'
  if (srcGroup === targetGroup) return
  try {
    await api.moveHostToGroup(host.id, targetGroup)
    if (collapsedGroups.value.has(targetGroup)) {
      const next = new Set(collapsedGroups.value)
      next.delete(targetGroup)
      collapsedGroups.value = next
      saveHostListPrefs()
    }
    await reload()
    notify(`已将「${host.name}」移至分组「${targetGroup}」`, 'success')
  } catch (e) {
    notify(`移动分组失败：${String(e)}`, 'error')
  }
}

function connectHost(host: HostView) {
  selectedHostId.value = host.id
  const tabId = `${host.id}-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
  tabs.value.push({
    tabId,
    hostId: host.id,
    title: host.name,
    subtitle: `${host.username}@${host.hostname}:${host.port}`,
    sessionId: null,
    terminalTheme: host.terminalTheme ?? null,
    status: 'connecting',
  })
  activeTabId.value = tabId
  activeView.value = 'terminal'
}

function connectGroup(group: string, list: HostView[]) {
  if (!list.length) return
  if (list.length > 3 && !window.confirm(`确认同时打开分组「${group}」中的 ${list.length} 台主机终端？`)) {
    return
  }
  for (const h of list) {
    connectHost(h)
  }
  notify(`已打开分组「${group}」的 ${list.length} 个终端会话`, 'info')
}

async function handleSynced(summary: SyncSummary) {
  await reload()
  notify(summary.message, 'success')
}

async function handleImported(res: ImportResult) {
  await reload()
  const parts: string[] = []
  if (res.imported > 0) parts.push(`新增 ${res.imported} 台`)
  if (res.updated > 0) parts.push(`覆盖更新 ${res.updated} 台`)
  if (res.removedExisting > 0) parts.push(`移除现有 ${res.removedExisting} 台`)
  if (res.skippedExisting > 0) parts.push(`跳过重复 ${res.skippedExisting} 台`)

  const totalChanged = res.imported + res.updated + res.removedExisting
  if (totalChanged > 0) {
    notify(`导入成功：${parts.join('，')}`, 'success')
  } else {
    notify(`导入完成：未写入新变更${parts.length ? `（${parts.join('，')}）` : ''}`, 'warning')
  }
}

async function handleSaveHostTheme(hostId: string, themeId: TerminalThemeChoice) {
  try {
    const next = themeId === 'follow-ui' ? null : themeId
    const updated = await api.setHostTheme(hostId, next)
    const h = hosts.value.find((x) => x.id === hostId)
    if (h) h.terminalTheme = updated.terminalTheme ?? null
    for (const t of tabs.value) {
      if (t.hostId === hostId) t.terminalTheme = updated.terminalTheme ?? null
    }
    const label = next ? THEMES.find((x) => x.id === next)?.name ?? next : '跟随全局'
    notify(`已保存 [${updated.name}] 专属配色：${label}`, 'success')
  } catch (e) {
    notify(`保存终端配色失败：${String(e)}`, 'error')
  }
}

function closeTab(tabId: string) {
  const idx = tabs.value.findIndex((t) => t.tabId === tabId)
  if (idx === -1) return
  tabs.value.splice(idx, 1)
  if (activeTabId.value === tabId) {
    activeTabId.value = tabs.value[Math.max(0, idx - 1)]?.tabId ?? null
  }
}

function patchTab(tabId: string, patch: Partial<TerminalTab>) {
  const tab = tabs.value.find((t) => t.tabId === tabId)
  if (tab) Object.assign(tab, patch)
}
</script>

<template>
  <div class="app-shell">
    <!-- Floating global toast (renders above modals) -->
    <Transition name="toast-fade">
      <div v-if="toast" class="toast-float" :class="`toast-${toast.type}`" role="status">
        <CheckCircle2 v-if="toast.type === 'success'" :size="16" class="toast-ico" />
        <XCircle v-else-if="toast.type === 'error'" :size="16" class="toast-ico" />
        <AlertTriangle v-else-if="toast.type === 'warning'" :size="16" class="toast-ico" />
        <Info v-else :size="16" class="toast-ico" />
        <span class="toast-text">{{ toast.text }}</span>
        <button class="toast-close" title="关闭提示" @click="dismissToast">
          <X :size="13" />
        </button>
      </div>
    </Transition>

    <!-- Sidebar -->
    <aside
      v-show="!sidebarCollapsed"
      class="sidebar"
      :style="{ width: `${effectiveSidebarWidth}px` }"
    >
      <div class="brand">
        <div class="brand-mark">
          <span class="chev">&gt;</span><span class="under">_</span>
        </div>
        <div class="brand-text">
          <strong>sshys</strong>
          <span>{{ hosts.length }} 台主机 · {{ groupedHosts.length }} 组</span>
        </div>
        <button class="btn-icon" title="新增主机" @click="openAddHost()">
          <Plus :size="16" />
        </button>
      </div>

      <div class="search-box">
        <Search :size="14" class="search-icon" />
        <input v-model="search" placeholder="搜索别名 / IP / 分组 / 标签" />
        <button v-if="search" class="search-clear" title="清除搜索" @click="search = ''">
          <X :size="13" />
        </button>
      </div>

      <div v-if="hosts.length" class="host-toolbar">
        <span class="toolbar-info">
          <template v-if="isSearching">匹配 {{ filteredHosts.length }} 台</template>
          <template v-else-if="hostViewMode === 'grouped'">{{ groupedHosts.length }} 个分组</template>
          <template v-else>平铺视图</template>
        </span>
        <div class="toolbar-actions">
          <button
            v-if="hostViewMode === 'grouped' && groupedHosts.length"
            class="btn-icon tool-btn"
            :disabled="isSearching"
            :title="
              isSearching
                ? '搜索时自动展开匹配分组'
                : allGroupsCollapsed
                  ? '全部展开分组'
                  : '全部折叠分组'
            "
            @click="toggleAllGroups"
          >
            <ChevronsUpDown v-if="allGroupsCollapsed" :size="14" />
            <ChevronsDownUp v-else :size="14" />
          </button>
          <button
            class="btn-icon tool-btn"
            :title="hostViewMode === 'grouped' ? '切换为平铺列表' : '切换为分组视图'"
            @click="toggleHostViewMode"
          >
            <List v-if="hostViewMode === 'grouped'" :size="14" />
            <FolderTree v-else :size="14" />
          </button>
        </div>
      </div>

      <div class="host-scroll">
        <!-- Grouped host list -->
        <template v-if="hostViewMode === 'grouped'">
          <div
            v-for="[group, list] in groupedHosts"
            :key="group"
            class="group"
            :class="{ 'drop-target': dragOverGroup === group }"
            @dragover="onGroupDragOver($event, group)"
            @dragleave="onGroupDragLeave($event, group)"
            @drop="onGroupDrop($event, group)"
          >
            <div v-if="renamingGroup === group" class="group-rename">
              <input
                :ref="(el) => { if (renamingGroup === group) renameInputEl = el as HTMLInputElement | null }"
                v-model="renameInput"
                class="group-rename-input"
                placeholder="输入新分组名"
                @keydown.enter.prevent="commitRenameGroup(group)"
                @keydown.esc.prevent="cancelRenameGroup"
              />
              <button
                class="btn-icon mini-btn ok"
                title="保存分组名"
                @click="commitRenameGroup(group)"
              >
                <Check :size="13" />
              </button>
              <button class="btn-icon mini-btn" title="取消" @click="cancelRenameGroup">
                <X :size="13" />
              </button>
            </div>

            <div
              v-else
              class="group-header"
              :title="isSearching ? '搜索时自动展开' : '点击折叠 / 展开（可拖拽主机到此移组）'"
              @click="toggleGroup(group)"
            >
              <ChevronRight
                :size="13"
                class="group-chevron"
                :class="{ expanded: !isGroupCollapsed(group) }"
              />
              <span class="group-name">{{ group }}</span>
              <span class="group-count">{{ list.length }}</span>
              <div class="group-actions" @click.stop>
                <button
                  class="btn-icon mini-btn"
                  title="在此分组新增主机"
                  @click="openAddHost(group)"
                >
                  <Plus :size="12" />
                </button>
                <button
                  class="btn-icon mini-btn"
                  title="重命名分组"
                  @click="startRenameGroup(group)"
                >
                  <Pencil :size="11" />
                </button>
                <button
                  class="btn-icon mini-btn"
                  title="打开此分组全部主机"
                  @click="connectGroup(group, list)"
                >
                  <TerminalSquare :size="11" />
                </button>
              </div>
            </div>

            <div v-show="!isGroupCollapsed(group)" class="group-items">
              <div
                v-for="h in list"
                :key="h.id"
                class="host-item"
                :class="{
                  selected: selectedHostId === h.id,
                  dragging: draggingHostId === h.id,
                }"
                draggable="true"
                @dragstart="onHostDragStart($event, h)"
                @dragend="onHostDragEnd"
                @click="selectedHostId = h.id"
                @dblclick="connectHost(h)"
              >
                <div class="host-main">
                  <div class="host-name">
                    <Server :size="13" class="host-icon" />
                    <span class="host-label">{{ h.name }}</span>
                    <KeyRound v-if="h.authMethod === 'key'" :size="11" class="auth-icon" title="私钥认证" />
                    <Lock v-else-if="h.hasPassword" :size="11" class="auth-icon ok" title="已保存密码" />
                  </div>
                  <div class="host-meta mono">{{ h.username }}@{{ h.hostname }}</div>
                </div>
                <div class="host-actions">
                  <button class="btn-icon" title="连接" @click.stop="connectHost(h)">
                    <TerminalSquare :size="13" />
                  </button>
                  <button class="btn-icon" title="编辑" @click.stop="openEditHost(h)">
                    <Pencil :size="12" />
                  </button>
                  <button class="btn-icon danger" title="删除" @click.stop="handleDeleteHost(h)">
                    <Trash2 :size="12" />
                  </button>
                </div>
              </div>
            </div>
          </div>
        </template>

        <!-- Flat host list -->
        <template v-else>
          <div
            v-for="h in filteredHosts"
            :key="h.id"
            class="host-item"
            :class="{ selected: selectedHostId === h.id }"
            @click="selectedHostId = h.id"
            @dblclick="connectHost(h)"
          >
            <div class="host-main">
              <div class="host-name">
                <Server :size="13" class="host-icon" />
                <span class="host-label">{{ h.name }}</span>
                <KeyRound v-if="h.authMethod === 'key'" :size="11" class="auth-icon" title="私钥认证" />
                <Lock v-else-if="h.hasPassword" :size="11" class="auth-icon ok" title="已保存密码" />
              </div>
              <div class="host-meta mono">
                {{ h.username }}@{{ h.hostname }} · {{ h.group || '默认分组' }}
              </div>
            </div>
            <div class="host-actions">
              <button class="btn-icon" title="连接" @click.stop="connectHost(h)">
                <TerminalSquare :size="13" />
              </button>
              <button class="btn-icon" title="编辑" @click.stop="openEditHost(h)">
                <Pencil :size="12" />
              </button>
              <button class="btn-icon danger" title="删除" @click.stop="handleDeleteHost(h)">
                <Trash2 :size="12" />
              </button>
            </div>
          </div>
        </template>

        <div v-if="hosts.length && !filteredHosts.length" class="empty-side">
          <p>未找到匹配的主机</p>
          <button class="btn" @click="search = ''">清除搜索条件</button>
        </div>

        <div v-if="!hosts.length" class="empty-side">
          <p>还没有主机</p>
          <button class="btn btn-primary" @click="openAddHost()">
            <Plus :size="14" /> 添加第一台主机
          </button>
          <button class="btn" @click="showImportModal = true">
            <FileCode2 :size="14" /> 导入 SSH / Tabby
          </button>
        </div>
      </div>

      <div class="side-footer">
        <button class="foot-btn" @click="showImportModal = true">
          <FileCode2 :size="14" /> 导入/导出
        </button>
        <button class="foot-btn" @click="showSyncModal = true">
          <Cloud :size="14" /> 多端同步
        </button>
      </div>
    </aside>

    <div
      v-show="!sidebarCollapsed"
      class="sidebar-resizer"
      :class="{ resizing: isResizingSidebar }"
      title="拖动调整宽度，双击恢复默认宽度"
      @pointerdown="startSidebarResize"
      @dblclick="resetSidebarWidth"
    ></div>

    <!-- Main area -->
    <main class="main">
      <header class="topbar">
        <div class="topbar-left">
          <button
            class="btn-icon sidebar-toggle"
            :title="sidebarCollapsed ? '展开左侧主机列表' : '收起左侧主机列表'"
            @click="toggleSidebar"
          >
            <PanelLeftOpen v-if="sidebarCollapsed" :size="16" />
            <PanelLeftClose v-else :size="16" />
          </button>
          <nav class="mode-tabs">
          <button
            class="mode-btn"
            :class="{ active: activeView === 'terminal' }"
            @click="activeView = 'terminal'"
          >
            <TerminalSquare :size="14" /> 终端
            <span v-if="tabs.length" class="count">{{ tabs.length }}</span>
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'sftp' }"
            @click="activeView = 'sftp'"
          >
            <FolderSync :size="14" /> SFTP
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'batch' }"
            @click="activeView = 'batch'"
          >
            <Layers :size="14" /> 批量执行
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'status' }"
            @click="activeView = 'status'"
          >
            <Activity :size="14" /> 状态监控
          </button>
          </nav>
        </div>

        <div class="topbar-right">
          <button
            class="btn-icon"
            :title="`外观与主题（当前：${activeTheme.name}）`"
            @click="showAppearanceModal = true"
          >
            <Palette :size="16" />
          </button>
        </div>
      </header>

      <!-- Terminal session tab bar -->
      <div v-if="activeView === 'terminal' && tabs.length" class="session-bar">
        <div
          v-for="t in tabs"
          :key="t.tabId"
          class="s-tab"
          :class="{ active: activeTabId === t.tabId }"
          @click="activeTabId = t.tabId"
        >
          <span class="s-dot" :class="`s-${t.status}`"></span>
          <span>{{ t.title }}</span>
          <button class="s-close" @click.stop="closeTab(t.tabId)"><X :size="12" /></button>
        </div>
      </div>

      <!-- Workspace content -->
      <section class="workspace">
        <!-- Keep terminal panes alive across view switches -->
        <div v-show="activeView === 'terminal'" class="term-stack">
          <div v-if="!tabs.length" class="welcome">
            <div class="welcome-logo"><span class="chev">&gt;</span><span class="under">_</span></div>
            <h2>sshys</h2>
            <p>跨平台 · 存密码自动登录 · SFTP · 批量执行 · 状态监控 · E2EE 多端同步</p>
            <div class="welcome-actions">
              <button class="btn btn-primary" @click="openAddHost()">
                <Plus :size="14" /> 新增主机
              </button>
              <button class="btn" @click="showImportModal = true">
                <FileCode2 :size="14" /> 导入 SSH / Tabby
              </button>
              <button class="btn" @click="showSyncModal = true">
                <Cloud :size="14" /> 配置多端同步
              </button>
            </div>
            <p v-if="hosts.length" class="hint" style="margin-top: 14px">
              双击左侧任意主机即可一键自动登录；可点击分组折叠或拖拽主机跨组移动
            </p>
            <p v-if="dataDir" class="hint mono" style="margin-top: 6px">数据目录: {{ dataDir }}</p>
          </div>
          <TerminalPane
            v-for="t in tabs"
            :key="t.tabId"
            :tab="t"
            :active="activeView === 'terminal' && activeTabId === t.tabId"
            @status="(patch) => patchTab(t.tabId, patch)"
            @save-theme="handleSaveHostTheme"
          />
        </div>

        <SftpView
          v-if="activeView === 'sftp'"
          :hosts="hosts"
          :selected-host-id="selectedHostId"
        />
        <BatchView v-if="activeView === 'batch'" :hosts="hosts" :snippets="snippets" />
        <StatusView v-if="activeView === 'status'" :hosts="hosts" @connect="connectHost" />
      </section>
    </main>

    <!-- Modals -->
    <HostModal
      :visible="showHostModal"
      :editing="editingHost"
      :default-group="hostModalDefaultGroup"
      :all-hosts="hosts"
      @close="showHostModal = false; hostModalDefaultGroup = null"
      @save="handleSaveHost"
    />
    <SyncModal
      :visible="showSyncModal"
      :host-count="hosts.length"
      @close="showSyncModal = false"
      @synced="handleSynced"
      @notify="notify"
    />
    <ImportModal
      :visible="showImportModal"
      @close="showImportModal = false"
      @imported="handleImported"
      @notify="notify"
    />
    <AppearanceModal
      :visible="showAppearanceModal"
      @close="showAppearanceModal = false"
    />
  </div>
</template>

<style scoped>
.app-shell {
  width: 100%;
  height: 100%;
  display: flex;
  background: var(--bg-app);
}

/* Floating Toast Notification */
.toast-float {
  position: fixed;
  top: 14px;
  right: 16px;
  z-index: 300;
  max-width: 420px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  border-radius: 9px;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.38);
  font-size: 12.5px;
  line-height: 1.4;
  color: var(--text-primary);
}

.toast-success { border-color: var(--accent); }
.toast-success .toast-ico { color: var(--accent); flex-shrink: 0; }

.toast-error { border-color: var(--danger); }
.toast-error .toast-ico { color: var(--danger); flex-shrink: 0; }

.toast-warning { border-color: var(--warn); }
.toast-warning .toast-ico { color: var(--warn); flex-shrink: 0; }

.toast-info { border-color: var(--accent-blue); }
.toast-info .toast-ico { color: var(--accent-blue); flex-shrink: 0; }

.toast-text {
  flex: 1;
  min-width: 0;
  word-break: break-word;
}

.toast-close {
  color: var(--text-muted);
  display: inline-flex;
  padding: 2px;
  border-radius: 4px;
  flex-shrink: 0;
}
.toast-close:hover {
  color: var(--text-primary);
  background: var(--bg-surface-hover);
}

.toast-fade-enter-active,
.toast-fade-leave-active {
  transition: opacity 0.18s ease, transform 0.18s ease;
}
.toast-fade-enter-from,
.toast-fade-leave-to {
  opacity: 0;
  transform: translateY(-8px);
}

.sidebar {
  width: 268px;
  min-width: 200px;
  max-width: 480px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border);
  overflow: hidden;
}

.sidebar-resizer {
  width: 6px;
  margin-left: -3px;
  margin-right: -3px;
  flex-shrink: 0;
  cursor: col-resize;
  position: relative;
  z-index: 20;
  touch-action: none;
}

.sidebar-resizer::after {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: 2px;
  width: 2px;
  background: transparent;
  transition: background 0.12s ease;
}

.sidebar-resizer:hover::after,
.sidebar-resizer.resizing::after {
  background: var(--accent);
}

.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 12px 10px;
}

.brand-mark {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-weight: 700;
  font-size: 13px;
}

.chev { color: var(--accent); }
.under { color: var(--accent-blue); }

.brand-text {
  flex: 1;
  display: flex;
  flex-direction: column;
  line-height: 1.2;
}

.brand-text strong { font-size: 14px; letter-spacing: 0.3px; }
.brand-text span { font-size: 11px; color: var(--text-muted); }

.search-box {
  position: relative;
  padding: 0 10px 6px;
}

.search-box input {
  width: 100%;
  padding-left: 28px;
  padding-right: 26px;
  font-size: 12px;
}

.search-icon {
  position: absolute;
  left: 19px;
  top: 8px;
  color: var(--text-muted);
  pointer-events: none;
}

.search-clear {
  position: absolute;
  right: 16px;
  top: 6px;
  padding: 2px;
  border-radius: 4px;
  color: var(--text-muted);
  display: inline-flex;
}
.search-clear:hover {
  color: var(--text-primary);
  background: var(--bg-surface-hover);
}

.host-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 2px 10px 6px 12px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 4px;
}

.toolbar-info {
  font-size: 11px;
  color: var(--text-muted);
}

.toolbar-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}

.tool-btn {
  padding: 4px;
}

.tool-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.host-scroll {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
  padding: 2px 6px 8px 8px;
}

.group {
  margin-bottom: 6px;
  border-radius: 7px;
  border: 1px solid transparent;
  transition: border-color 0.12s ease;
}

.group.drop-target {
  border-color: var(--accent);
  background: color-mix(in srgb, var(--accent) 10%, var(--bg-sidebar));
}

.group-header {
  --row-bg: var(--bg-sidebar);
  position: relative;
  height: 28px;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 0 6px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  color: var(--text-secondary);
  overflow: hidden;
}

.group-header:hover {
  --row-bg: var(--bg-surface-hover);
  background: var(--row-bg);
  color: var(--text-primary);
}

.group.drop-target .group-header {
  --row-bg: color-mix(in srgb, var(--accent) 14%, var(--bg-sidebar));
}

.group-chevron {
  flex-shrink: 0;
  color: var(--text-muted);
  transition: transform 0.15s ease;
}
.group-chevron.expanded {
  transform: rotate(90deg);
}

.group-name {
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.group-count {
  font-size: 10.5px;
  line-height: 1;
  color: var(--text-muted);
  font-family: var(--font-mono);
  flex-shrink: 0;
  margin-right: 4px;
}

.group-actions {
  position: absolute;
  right: 4px;
  top: 0;
  bottom: 0;
  display: flex;
  align-items: center;
  gap: 1px;
  padding-left: 18px;
  background: linear-gradient(90deg, transparent 0%, var(--row-bg) 16px, var(--row-bg) 100%);
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.12s ease;
}

.group-header:hover .group-actions,
.group-header:focus-within .group-actions {
  opacity: 1;
  pointer-events: auto;
}

.group-actions .mini-btn:hover {
  background: color-mix(in srgb, var(--text-primary) 10%, transparent);
}

.mini-btn {
  padding: 3px;
  border-radius: 4px;
}
.mini-btn.ok {
  color: var(--accent);
}

.group-rename {
  height: 28px;
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 0 4px;
}

.group-rename-input {
  flex: 1;
  min-width: 0;
  height: 22px;
  padding: 0 7px;
  font-size: 12px;
}

.group-items {
  padding-top: 2px;
}

.host-item {
  --row-bg: var(--bg-sidebar);
  position: relative;
  height: 44px;
  display: flex;
  align-items: center;
  padding: 0 8px;
  border-radius: 7px;
  cursor: pointer;
  overflow: hidden;
}

.host-item:hover {
  --row-bg: var(--bg-surface-hover);
  background: var(--row-bg);
}

.host-item.selected {
  --row-bg: color-mix(in srgb, var(--accent) 14%, var(--bg-sidebar));
  background: var(--row-bg);
}

.host-item.selected:hover {
  --row-bg: color-mix(in srgb, var(--accent) 20%, var(--bg-sidebar));
  background: var(--row-bg);
}

.host-item.dragging { opacity: 0.45; }

.host-main {
  min-width: 0;
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 2px;
}

.host-name {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 500;
  font-size: 12.5px;
  line-height: 1.25;
}

.host-label {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.host-icon { color: var(--text-muted); flex-shrink: 0; }
.auth-icon { color: var(--text-muted); flex-shrink: 0; }
.auth-icon.ok { color: var(--accent); }

.host-meta {
  font-size: 11px;
  line-height: 1.25;
  color: var(--text-muted);
  padding-left: 19px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.host-actions {
  position: absolute;
  right: 6px;
  top: 0;
  bottom: 0;
  display: flex;
  align-items: center;
  gap: 2px;
  padding-left: 20px;
  background: linear-gradient(90deg, transparent 0%, var(--row-bg) 18px, var(--row-bg) 100%);
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.12s ease;
}

.host-item:hover .host-actions,
.host-item:focus-within .host-actions {
  opacity: 1;
  pointer-events: auto;
}

.host-actions .btn-icon:hover {
  background: color-mix(in srgb, var(--text-primary) 10%, transparent);
}
.host-actions .danger:hover { color: var(--danger); }

.empty-side {
  display: flex;
  flex-direction: column;
  gap: 8px;
  align-items: center;
  padding: 32px 12px;
  color: var(--text-muted);
}

.side-footer {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
  padding: 8px;
  border-top: 1px solid var(--border);
}

.foot-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 7px 6px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border);
}

.foot-btn:hover {
  color: var(--text-primary);
  border-color: var(--border-strong);
}

.main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.topbar {
  height: 44px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--border);
}

.topbar-left {
  display: flex;
  align-items: center;
  gap: 6px;
}

.sidebar-toggle {
  flex-shrink: 0;
}

.mode-tabs {
  display: flex;
  gap: 4px;
}

.mode-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 12px;
  border-radius: 6px;
  font-size: 12.5px;
  color: var(--text-secondary);
}

.mode-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.mode-btn.active {
  background: var(--bg-surface);
  color: var(--accent);
  border: 1px solid var(--border);
}

.count {
  font-size: 10px;
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
}

.topbar-right {
  display: flex;
  align-items: center;
  gap: 8px;
}

.session-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  background: var(--bg-bar);
  border-bottom: 1px solid var(--border);
  overflow-x: auto;
}

.s-tab {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 9px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
  white-space: nowrap;
}

.s-tab.active {
  background: var(--bg-surface);
  color: var(--text-primary);
}

.s-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.s-connecting { background: var(--warn); }
.s-connected { background: var(--accent); }
.s-error, .s-closed { background: var(--danger); }

.s-close {
  color: var(--text-muted);
  display: inline-flex;
  padding: 1px;
  border-radius: 3px;
}
.s-close:hover { color: var(--text-primary); background: var(--bg-surface-hover); }

.workspace {
  flex: 1;
  min-height: 0;
  position: relative;
}

.term-stack {
  width: 100%;
  height: 100%;
}

.welcome {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--text-secondary);
  padding: 20px;
  text-align: center;
}

.welcome-logo {
  width: 64px;
  height: 64px;
  border-radius: 16px;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-size: 28px;
  font-weight: 700;
}

.welcome h2 {
  margin: 4px 0 0;
  font-size: 24px;
  color: var(--text-primary);
}

.welcome p {
  margin: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.welcome-actions {
  display: flex;
  gap: 10px;
  margin-top: 10px;
}
</style>
