<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { confirm } from '@tauri-apps/plugin-dialog'
import {
  Activity,
  AlertTriangle,
  Cable,
  Check,
  CheckCircle2,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Clock,
  Cloud,
  Code2,
  Columns2,
  Command,
  Copy,
  FileCode2,
  FolderOpen,
  FolderSync,
  FolderTree,
  Info,
  KeyRound,
  Languages,
  Layers,
  List,
  Lock,
  Minus,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  PanelRight,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Search,
  Server,
  Square,
  TerminalSquare,
  Trash2,
  X,
  XCircle,
} from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { DEFAULT_GROUP_NAME, displayGroupName, locale, t, toggleLocale } from '@/i18n'
import {
  activeTheme,
  appearance,
  initAppearance,
  THEMES,
  type TerminalThemeChoice,
  type ThemeId,
} from '@/theme/themes'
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
import CommandPalette from './components/CommandPalette.vue'
import SnippetsModal from './components/SnippetsModal.vue'
import PortForwardModal from './components/PortForwardModal.vue'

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
const SAVED_TABS_KEY = 'sshys:sessionTabs'
const RECENT_HOSTS_KEY = 'sshys:recentHosts'
const MAX_RECENT_HOSTS = 10
const DEFAULT_SIDEBAR_WIDTH = 268
const MIN_SIDEBAR_WIDTH = 200
const MAX_SIDEBAR_WIDTH = 480
const SFTP_PREFS_KEY = 'sshys:sftpDrawerWidth'
const DEFAULT_SFTP_DRAWER_WIDTH = 380
const MIN_SFTP_DRAWER_WIDTH = 260
const MAX_SFTP_DRAWER_WIDTH = 720

interface SavedTabItem {
  hostId: string
  title: string
  terminalTheme?: string | null
  pinned?: boolean
}

interface SavedTabsState {
  tabs: SavedTabItem[]
  activeIndex: number
}

interface RecentHostItem {
  hostId: string
  lastUsedAt: number
}

function loadRecentHosts(): RecentHostItem[] {
  try {
    const raw = localStorage.getItem(RECENT_HOSTS_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return parsed
      .filter((x): x is RecentHostItem => x && typeof x.hostId === 'string' && typeof x.lastUsedAt === 'number')
      .slice(0, MAX_RECENT_HOSTS)
  } catch {
    return []
  }
}

function loadSavedTabsState(): SavedTabsState | null {
  try {
    const raw = localStorage.getItem(SAVED_TABS_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<SavedTabsState>
    if (!Array.isArray(parsed.tabs)) return null
    const valid = parsed.tabs.filter(
      (x): x is SavedTabItem => x && typeof x.hostId === 'string' && typeof x.title === 'string'
    )
    const activeIndex =
      typeof parsed.activeIndex === 'number' && Number.isInteger(parsed.activeIndex)
        ? parsed.activeIndex
        : 0
    return { tabs: valid, activeIndex }
  } catch {
    return null
  }
}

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

function loadSftpDrawerWidth(): number {
  try {
    const raw = localStorage.getItem(SFTP_PREFS_KEY)
    const num = raw ? Number(raw) : NaN
    if (Number.isFinite(num)) {
      return Math.min(MAX_SFTP_DRAWER_WIDTH, Math.max(MIN_SFTP_DRAWER_WIDTH, Math.round(num)))
    }
  } catch {
    // ignore
  }
  return DEFAULT_SFTP_DRAWER_WIDTH
}

const sftpDrawerWidth = ref<number>(loadSftpDrawerWidth())
const isResizingSftpDrawer = ref(false)

function clampSftpDrawerWidth(w: number): number {
  const maxByViewport =
    typeof window !== 'undefined'
      ? Math.max(MIN_SFTP_DRAWER_WIDTH, window.innerWidth - (sidebarCollapsed.value ? 300 : effectiveSidebarWidth.value + 300))
      : MAX_SFTP_DRAWER_WIDTH
  const numeric = Number.isFinite(w) ? w : DEFAULT_SFTP_DRAWER_WIDTH
  return Math.round(Math.min(MAX_SFTP_DRAWER_WIDTH, maxByViewport, Math.max(MIN_SFTP_DRAWER_WIDTH, numeric)))
}

const effectiveSftpDrawerWidth = computed(() => {
  const reserveLeft = sidebarCollapsed.value ? 300 : effectiveSidebarWidth.value + 300
  const maxByViewport = Math.max(MIN_SFTP_DRAWER_WIDTH, viewportWidth.value - reserveLeft)
  return Math.round(
    Math.min(MAX_SFTP_DRAWER_WIDTH, maxByViewport, Math.max(MIN_SFTP_DRAWER_WIDTH, sftpDrawerWidth.value))
  )
})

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
const showCommandPalette = ref(false)
const showSnippetsModal = ref(false)
const showPortForwardModal = ref(false)
const showSftpSidePanel = ref(false)
const splitEnabled = ref(false)
const splitTabId = ref<string | null>(null)
const terminalPaneRefs = new Map<string, InstanceType<typeof TerminalPane>>()

function setTerminalPaneRef(tabId: string, el: unknown) {
  if (el) {
    terminalPaneRefs.set(tabId, el as InstanceType<typeof TerminalPane>)
  } else {
    terminalPaneRefs.delete(tabId)
  }
}

const activeTabHostId = computed(() => {
  const tab = tabs.value.find((x) => x.tabId === activeTabId.value)
  return tab?.hostId ?? selectedHostId.value
})

const effectiveSplitTabId = computed(() => {
  if (!splitEnabled.value || tabs.value.length < 2) return null
  if (
    splitTabId.value &&
    splitTabId.value !== activeTabId.value &&
    tabs.value.some((x) => x.tabId === splitTabId.value)
  ) {
    return splitTabId.value
  }
  const other = tabs.value.find((x) => x.tabId !== activeTabId.value)
  return other?.tabId ?? null
})

function sendSnippetToActiveTerminal(command: string, pressEnter = true) {
  if (!activeTabId.value) {
    notify(t('snippets.noActiveTerm'), 'warning')
    return
  }
  const pane = terminalPaneRefs.get(activeTabId.value)
  if (!pane) {
    notify(t('snippets.noActiveTerm'), 'warning')
    return
  }
  activeView.value = 'terminal'
  pane.sendCommand(command, pressEnter)
}

function toggleSplitView() {
  if (!splitEnabled.value && tabs.value.length < 2) {
    notify(t('terminal.splitEmpty'), 'info')
    return
  }
  splitEnabled.value = !splitEnabled.value
  if (splitEnabled.value) {
    activeView.value = 'terminal'
    splitTabId.value = tabs.value.find((x) => x.tabId !== activeTabId.value)?.tabId ?? null
  }
}

const paletteActions = computed(() => [
  { id: 'add-host', label: t('palette.actionAddHost'), run: () => openAddHost() },
  { id: 'snippets', label: t('palette.actionSnippets'), run: () => (showSnippetsModal.value = true) },
  {
    id: 'forwards',
    label: t('palette.actionPortForwards'),
    run: () => (showPortForwardModal.value = true),
  },
  { id: 'split', label: t('palette.actionSplitToggle'), run: () => toggleSplitView() },
  {
    id: 'sftp-panel',
    label: t('palette.actionSftpPanelToggle'),
    run: () => toggleSftpSidePanel(),
  },
  { id: 'sidebar', label: t('palette.actionToggleSidebar'), run: () => toggleSidebar() },
  {
    id: 'appearance',
    label: t('palette.actionAppearance'),
    run: () => (showAppearanceModal.value = true),
  },
  { id: 'import', label: t('palette.actionImport'), run: () => (showImportModal.value = true) },
  { id: 'sync', label: t('palette.actionSync'), run: () => (showSyncModal.value = true) },
  { id: 'nav-term', label: t('palette.actionNavTerminal'), run: () => (activeView.value = 'terminal') },
  { id: 'nav-sftp', label: t('palette.actionNavSftp'), run: () => (activeView.value = 'sftp') },
  { id: 'nav-batch', label: t('palette.actionNavBatch'), run: () => (activeView.value = 'batch') },
  { id: 'nav-status', label: t('palette.actionNavStatus'), run: () => (activeView.value = 'status') },
])

function switchGlobalTheme(themeId: string) {
  appearance.themeId = themeId as ThemeId
}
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

let sftpResizeStartX = 0
let sftpResizeStartWidth = DEFAULT_SFTP_DRAWER_WIDTH
let sftpResizePointerId: number | null = null
let sftpResizeTargetEl: HTMLElement | null = null
let sftpResizeRaf = 0
let sftpPendingWidth = DEFAULT_SFTP_DRAWER_WIDTH

function saveSftpDrawerWidth() {
  try {
    localStorage.setItem(SFTP_PREFS_KEY, String(sftpDrawerWidth.value))
  } catch {
    // ignore
  }
}

function resetSftpDrawerWidth() {
  sftpDrawerWidth.value = clampSftpDrawerWidth(DEFAULT_SFTP_DRAWER_WIDTH)
  saveSftpDrawerWidth()
}

function startSftpDrawerResize(e: PointerEvent) {
  if (e.button !== 0 || !showSftpSidePanel.value) return
  e.preventDefault()
  isResizingSftpDrawer.value = true
  sftpResizeStartX = e.clientX
  sftpResizeStartWidth = effectiveSftpDrawerWidth.value
  sftpResizePointerId = e.pointerId
  sftpResizeTargetEl = e.currentTarget as HTMLElement | null
  sftpResizeTargetEl?.setPointerCapture?.(e.pointerId)
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'
  window.addEventListener('pointermove', onSftpDrawerResizeMove)
  window.addEventListener('pointerup', stopSftpDrawerResize)
  window.addEventListener('pointercancel', stopSftpDrawerResize)
}

function onSftpDrawerResizeMove(e: PointerEvent) {
  if (!isResizingSftpDrawer.value) return
  // Dragging left widens the right drawer
  sftpPendingWidth = clampSftpDrawerWidth(sftpResizeStartWidth + (sftpResizeStartX - e.clientX))
  if (!sftpResizeRaf) {
    sftpResizeRaf = requestAnimationFrame(() => {
      sftpResizeRaf = 0
      sftpDrawerWidth.value = sftpPendingWidth
    })
  }
}

function stopSftpDrawerResize() {
  if (!isResizingSftpDrawer.value) return
  isResizingSftpDrawer.value = false
  if (sftpResizeRaf) {
    cancelAnimationFrame(sftpResizeRaf)
    sftpResizeRaf = 0
    sftpDrawerWidth.value = sftpPendingWidth
  }
  if (sftpResizePointerId !== null && sftpResizeTargetEl?.hasPointerCapture?.(sftpResizePointerId)) {
    sftpResizeTargetEl.releasePointerCapture(sftpResizePointerId)
  }
  sftpResizePointerId = null
  sftpResizeTargetEl = null
  document.body.style.cursor = ''
  document.body.style.userSelect = ''
  window.removeEventListener('pointermove', onSftpDrawerResizeMove)
  window.removeEventListener('pointerup', stopSftpDrawerResize)
  window.removeEventListener('pointercancel', stopSftpDrawerResize)
  saveSftpDrawerWidth()
}

function toggleSftpSidePanel() {
  if (!showSftpSidePanel.value && !tabs.value.length) {
    notify(t('sftp.emptyHost'), 'info')
    return
  }
  activeView.value = 'terminal'
  showSftpSidePanel.value = !showSftpSidePanel.value
}

let resizeStartX = 0
let resizeStartWidth = DEFAULT_SIDEBAR_WIDTH
let resizePointerId: number | null = null
let resizeTargetEl: HTMLElement | null = null
let resizeRaf = 0
let pendingSidebarWidth = DEFAULT_SIDEBAR_WIDTH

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
  pendingSidebarWidth = clampSidebarWidth(resizeStartWidth + (e.clientX - resizeStartX))
  if (!resizeRaf) {
    resizeRaf = requestAnimationFrame(() => {
      resizeRaf = 0
      sidebarWidth.value = pendingSidebarWidth
    })
  }
}

function stopSidebarResize() {
  if (!isResizingSidebar.value) return
  isResizingSidebar.value = false
  if (resizeRaf) {
    cancelAnimationFrame(resizeRaf)
    resizeRaf = 0
    sidebarWidth.value = pendingSidebarWidth
  }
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

const dataDirCopied = ref(false)
let dataDirCopiedTimer: ReturnType<typeof setTimeout> | null = null

async function copyDataDir() {
  if (!dataDir.value) return
  try {
    await navigator.clipboard.writeText(dataDir.value)
    dataDirCopied.value = true
    if (dataDirCopiedTimer) clearTimeout(dataDirCopiedTimer)
    dataDirCopiedTimer = setTimeout(() => {
      dataDirCopied.value = false
      dataDirCopiedTimer = null
    }, 1800)
    notify(t('welcome.dataDirCopied'))
  } catch {
    notify(t('import.errCopy'), 'error')
  }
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
    notify(t('app.loadHostsFailed', { error: String(e) }), 'error')
  }
}

let unlistenHostKey: UnlistenFn | null = null
let unlistenTrayConnect: UnlistenFn | null = null
let unlistenWindowResize: UnlistenFn | null = null
const appWindow = getCurrentWindow()
const isWindowMaximized = ref(false)
const isMac = /mac/i.test(navigator.userAgent)
const tabsRestored = ref(false)
const recentHosts = ref<RecentHostItem[]>(loadRecentHosts())
const recentCollapsed = ref(false)

const recentHostEntries = computed(() => {
  const byId = new Map(hosts.value.map((h) => [h.id, h]))
  const out: HostView[] = []
  for (const item of recentHosts.value) {
    const h = byId.get(item.hostId)
    if (h) out.push(h)
  }
  return out
})

function saveRecentHosts() {
  try {
    localStorage.setItem(RECENT_HOSTS_KEY, JSON.stringify(recentHosts.value.slice(0, MAX_RECENT_HOSTS)))
  } catch {
    // ignore storage errors
  }
}

function recordRecentHost(hostId: string) {
  const next = recentHosts.value.filter((x) => x.hostId !== hostId)
  next.unshift({ hostId, lastUsedAt: Date.now() })
  recentHosts.value = next.slice(0, MAX_RECENT_HOSTS)
  saveRecentHosts()
}

async function clearRecentHosts() {
  if (!recentHostEntries.value.length) return
  if (!(await confirm(t('sidebar.recentClearConfirm')))) return
  recentHosts.value = []
  saveRecentHosts()
}

function saveSessionTabs() {
  try {
    const activeIndex = tabs.value.findIndex((x) => x.tabId === activeTabId.value)
    const payload: SavedTabsState = {
      tabs: tabs.value.map((x) => ({
        hostId: x.hostId,
        title: x.title,
        terminalTheme: x.terminalTheme ?? null,
        pinned: Boolean(x.pinned),
      })),
      activeIndex: activeIndex >= 0 ? activeIndex : 0,
    }
    localStorage.setItem(SAVED_TABS_KEY, JSON.stringify(payload))
  } catch {
    // ignore storage errors
  }
}

function restoreSessionTabs() {
  if (tabsRestored.value) return
  const saved = loadSavedTabsState()
  if (saved && saved.tabs.length > 0 && hosts.value.length > 0) {
    const byId = new Map(hosts.value.map((h) => [h.id, h]))
    const restored: TerminalTab[] = []
    let mappedActiveIndex = 0
    saved.tabs.forEach((item, rawIdx) => {
      const host = byId.get(item.hostId)
      if (!host) return
      if (rawIdx === saved.activeIndex) {
        mappedActiveIndex = restored.length
      }
      const tabId = `${host.id}-${Date.now()}-${restored.length}-${Math.random().toString(36).slice(2, 6)}`
      restored.push({
        tabId,
        hostId: host.id,
        title: item.title.trim() || host.name,
        subtitle: `${host.username}@${host.hostname}:${host.port}`,
        sessionId: null,
        terminalTheme: host.terminalTheme ?? item.terminalTheme ?? null,
        status: 'closed',
        lazyConnect: true,
        pinned: Boolean(item.pinned),
      })
    })
    if (restored.length > 0) {
      const activeIdx = Math.min(Math.max(0, mappedActiveIndex), restored.length - 1)
      const activeTab = restored[activeIdx]
      activeTab.lazyConnect = false
      activeTab.status = 'connecting'
      // Keep pinned tabs grouped on the left
      tabs.value = [
        ...restored.filter((x) => x.pinned),
        ...restored.filter((x) => !x.pinned),
      ]
      activeTabId.value = activeTab.tabId
      activeView.value = 'terminal'
    }
  }
  tabsRestored.value = true
}

function syncTrayRecent() {
  const items = recentHostEntries.value.slice(0, 5).map((h) => ({
    id: h.id,
    label: h.name,
  }))
  void api
    .updateTrayRecent(
      {
        show: t('tray.show'),
        recent: t('tray.recent'),
        empty: t('tray.empty'),
        quit: t('tray.quit'),
      },
      items
    )
    .catch(() => {})
}

watch(
  [tabs, activeTabId],
  () => {
    if (!tabsRestored.value) return
    saveSessionTabs()
  },
  { deep: true }
)

watch(
  () => appearance.closeToTray,
  (enabled) => {
    void api.setCloseToTray(enabled).catch(() => {})
  }
)

watch([recentHostEntries, locale], () => {
  syncTrayRecent()
})

async function minimizeWindow() {
  await appWindow.minimize().catch(() => {})
}

async function toggleMaximizeWindow() {
  await appWindow.toggleMaximize().catch(() => {})
  isWindowMaximized.value = await appWindow.isMaximized().catch(() => isWindowMaximized.value)
}

async function closeWindow() {
  await appWindow.close().catch(() => {})
}

function onGlobalContextMenu(e: MouseEvent) {
  const target = e.target as HTMLElement | null
  if (target?.closest('input, textarea, [contenteditable="true"]')) return
  e.preventDefault()
}

function onGlobalPointerDown(e: MouseEvent) {
  if (!tabMenu.value && !groupMenu.value) return
  const target = e.target as HTMLElement | null
  if (!target?.closest('.tab-context-menu')) {
    closeTabMenu()
    closeGroupMenu()
  }
}

function onGlobalKeydown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'p') {
    e.preventDefault()
    showCommandPalette.value = !showCommandPalette.value
    return
  }
  if (e.key === 'Escape') {
    if (showCommandPalette.value) {
      showCommandPalette.value = false
      return
    }
    if (tabMenu.value) closeTabMenu()
    if (groupMenu.value) closeGroupMenu()
  }
}

function onWindowBlur() {
  closeTabMenu()
  closeGroupMenu()
}

onMounted(async () => {
  window.addEventListener('resize', onWindowResize)
  window.addEventListener('resize', closeTabMenu)
  window.addEventListener('resize', closeGroupMenu)
  window.addEventListener('blur', onWindowBlur)
  window.addEventListener('contextmenu', onGlobalContextMenu)
  window.addEventListener('pointerdown', onGlobalPointerDown)
  window.addEventListener('keydown', onGlobalKeydown)
  try {
    isWindowMaximized.value = await appWindow.isMaximized()
    unlistenWindowResize = await appWindow.onResized(async () => {
      isWindowMaximized.value = await appWindow.isMaximized().catch(() => false)
    })
  } catch {
    // Ignore outside Tauri runtime
  }
  try {
    unlistenHostKey = await listen<HostKeyRequestPayload>('ssh:host-key-request', async (event) => {
      const payload = event.payload
      let accepted = false
      try {
        accepted = await confirm(
          t('app.hostKeyConfirm', {
            label: payload.hostLabel,
            target: payload.targetKey,
            algorithm: payload.algorithm,
            fingerprint: payload.fingerprint,
          })
        )
      } catch (e) {
        notify(t('app.hostKeyRespondFailed', { error: String(e) }), 'error')
      }
      void api.respondHostKey(payload.requestId, accepted).catch((e) => {
        notify(t('app.hostKeyRespondFailed', { error: String(e) }), 'error')
      })
    })
  } catch (e) {
    notify(t('app.hostKeyListenFailed', { error: String(e) }), 'error')
  }
  try {
    unlistenTrayConnect = await listen<string>('tray:connect-host', (event) => {
      const host = hosts.value.find((h) => h.id === event.payload)
      if (host) connectHost(host)
    })
  } catch {
    // Ignore outside Tauri runtime
  }
  void api.setCloseToTray(appearance.closeToTray).catch(() => {})
  await reload()
  restoreSessionTabs()
  syncTrayRecent()
  dataDir.value = await api.getDataDir().catch(() => '')
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('resize', closeTabMenu)
  window.removeEventListener('resize', closeGroupMenu)
  window.removeEventListener('blur', onWindowBlur)
  window.removeEventListener('contextmenu', onGlobalContextMenu)
  window.removeEventListener('pointerdown', onGlobalPointerDown)
  window.removeEventListener('keydown', onGlobalKeydown)
  stopSidebarResize()
  stopSftpDrawerResize()
  if (dataDirCopiedTimer) clearTimeout(dataDirCopiedTimer)
  unlistenHostKey?.()
  unlistenHostKey = null
  unlistenTrayConnect?.()
  unlistenTrayConnect = null
  unlistenWindowResize?.()
  unlistenWindowResize = null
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
    const g = h.group?.trim() || DEFAULT_GROUP_NAME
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
    const targetGroup = payload.group.trim() || DEFAULT_GROUP_NAME
    if (collapsedGroups.value.has(targetGroup)) {
      const next = new Set(collapsedGroups.value)
      next.delete(targetGroup)
      collapsedGroups.value = next
      saveHostListPrefs()
    }
    await reload()
    notify(t('app.hostSaved', { name: payload.name }), 'success')
  } catch (e) {
    notify(t('app.hostSaveFailed', { error: String(e) }), 'error')
  }
}

async function handleDeleteHost(host: HostView) {
  if (!(await confirm(t('app.hostDeleteConfirm', { name: host.name })))) return
  try {
    await api.deleteHost(host.id)
    if (selectedHostId.value === host.id) selectedHostId.value = null
    await reload()
    notify(t('app.hostDeleted', { name: host.name }), 'success')
  } catch (e) {
    notify(t('app.hostDeleteFailed', { error: String(e) }), 'error')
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
    notify(t('app.groupNameEmpty'), 'warning')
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
    notify(
      t('app.groupRenamed', {
        oldGroup: displayGroupName(oldGroup),
        newGroup: displayGroupName(nextName),
        count,
      }),
      'success'
    )
  } catch (e) {
    notify(t('app.groupRenameFailed', { error: String(e) }), 'error')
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
  const srcGroup = h ? (h.group?.trim() || DEFAULT_GROUP_NAME) : ''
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
  const srcGroup = host.group?.trim() || DEFAULT_GROUP_NAME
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
    notify(t('app.hostMovedToGroup', { name: host.name, group: displayGroupName(targetGroup) }), 'success')
  } catch (e) {
    notify(t('app.hostMoveFailed', { error: String(e) }), 'error')
  }
}

function connectHost(host: HostView) {
  selectedHostId.value = host.id
  recordRecentHost(host.id)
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

async function connectGroup(group: string, list: HostView[]) {
  if (!list.length) return
  const groupLabel = displayGroupName(group)
  if (list.length > 3 && !(await confirm(t('app.groupConnectConfirm', { group: groupLabel, count: list.length })))) {
    return
  }
  for (const h of list) {
    connectHost(h)
  }
  notify(t('app.groupConnected', { group: groupLabel, count: list.length }), 'info')
}

async function handleSynced(summary: SyncSummary) {
  await reload()
  notify(summary.message, 'success')
}

async function handleImported(res: ImportResult) {
  await reload()
  const parts: string[] = []
  if (res.imported > 0) parts.push(t('app.importPartAdded', { count: res.imported }))
  if (res.updated > 0) parts.push(t('app.importPartUpdated', { count: res.updated }))
  if (res.removedExisting > 0) parts.push(t('app.importPartRemoved', { count: res.removedExisting }))
  if (res.skippedExisting > 0) parts.push(t('app.importPartSkipped', { count: res.skippedExisting }))

  const totalChanged = res.imported + res.updated + res.removedExisting
  const joined = parts.join(t('app.listSep'))
  if (totalChanged > 0) {
    notify(t('app.importSuccess', { parts: joined }), 'success')
  } else {
    notify(
      parts.length ? t('app.importNoChangesWithParts', { parts: joined }) : t('app.importNoChanges'),
      'warning'
    )
  }
}

async function handleSaveHostTheme(hostId: string, themeId: TerminalThemeChoice) {
  try {
    const next = themeId === 'follow-ui' ? null : themeId
    const updated = await api.setHostTheme(hostId, next)
    const h = hosts.value.find((x) => x.id === hostId)
    if (h) h.terminalTheme = updated.terminalTheme ?? null
    for (const tab of tabs.value) {
      if (tab.hostId === hostId) tab.terminalTheme = updated.terminalTheme ?? null
    }
    const label = next ? THEMES.find((x) => x.id === next)?.name ?? next : t('common.followGlobal')
    notify(t('app.hostThemeSaved', { name: updated.name, theme: label }), 'success')
  } catch (e) {
    notify(t('app.hostThemeSaveFailed', { error: String(e) }), 'error')
  }
}

// Keep TerminalPane DOM order stable when user reorders tabs so xterm instances are never reparented
const stablePaneTabs = computed(() =>
  [...tabs.value].sort((a, b) => a.tabId.localeCompare(b.tabId))
)

const tabMenu = ref<{ tabId: string; x: number; y: number } | null>(null)
const renamingTabId = ref<string | null>(null)
const renameTabInput = ref('')
let tabRenameInputEl: HTMLInputElement | null = null

function setTabRenameInput(el: unknown) {
  tabRenameInputEl = el instanceof HTMLInputElement ? el : null
}

const draggingTabId = ref<string | null>(null)
const dragOverTabId = ref<string | null>(null)
const dragDropSide = ref<'left' | 'right'>('left')
// Non-reactive so pressing the close box never mutates parent draggable state mid-gesture.
let closeDownTabId: string | null = null

function onClosePointerDown(tabId: string) {
  closeDownTabId = tabId
}

function onClosePointerUp(tabId: string) {
  if (closeDownTabId === tabId) {
    closeDownTabId = null
    closeTab(tabId)
  }
}

function onClosePointerCancel(tabId: string) {
  if (closeDownTabId === tabId) {
    closeDownTabId = null
  }
}

const tabMenuIndex = computed(() =>
  tabMenu.value ? tabs.value.findIndex((x) => x.tabId === tabMenu.value?.tabId) : -1
)

const tabMenuTab = computed(() =>
  tabMenu.value ? tabs.value.find((x) => x.tabId === tabMenu.value?.tabId) ?? null : null
)

const groupMenu = ref<{ group: string; hosts: HostView[]; x: number; y: number } | null>(null)

function openGroupMenu(e: MouseEvent, group: string, list: HostView[]) {
  closeTabMenu()
  const menuW = 196
  const menuH = 160
  const x = Math.min(Math.max(6, e.clientX), Math.max(6, window.innerWidth - menuW - 6))
  const y = Math.min(Math.max(6, e.clientY), Math.max(6, window.innerHeight - menuH - 6))
  groupMenu.value = { group, hosts: list, x, y }
}

function closeGroupMenu() {
  groupMenu.value = null
}

function openTabMenu(e: MouseEvent, tab: TerminalTab) {
  closeGroupMenu()
  const menuW = 176
  const menuH = 264
  const x = Math.min(Math.max(6, e.clientX), Math.max(6, window.innerWidth - menuW - 6))
  const y = Math.min(Math.max(6, e.clientY), Math.max(6, window.innerHeight - menuH - 6))
  tabMenu.value = { tabId: tab.tabId, x, y }
}

function togglePinTab(tabId: string) {
  const idx = tabs.value.findIndex((x) => x.tabId === tabId)
  if (idx === -1) return
  closeTabMenu()
  const [tab] = tabs.value.splice(idx, 1)
  tab.pinned = !tab.pinned
  const pinnedCount = tabs.value.filter((x) => x.pinned).length
  // Pinning appends to pinned group; unpinning prepends to unpinned group
  tabs.value.splice(pinnedCount, 0, tab)
}

function closeTabMenu() {
  tabMenu.value = null
}

async function startRenameTab(tabId: string) {
  const tab = tabs.value.find((x) => x.tabId === tabId)
  if (!tab) return
  closeTabMenu()
  activeTabId.value = tabId
  renamingTabId.value = tabId
  renameTabInput.value = tab.title
  await nextTick()
  tabRenameInputEl?.focus()
  tabRenameInputEl?.select()
}

function cancelRenameTab() {
  renamingTabId.value = null
  renameTabInput.value = ''
}

function commitRenameTab(tabId: string) {
  if (renamingTabId.value !== tabId) return
  const nextTitle = renameTabInput.value.trim()
  cancelRenameTab()
  if (!nextTitle) return
  const tab = tabs.value.find((x) => x.tabId === tabId)
  if (tab) tab.title = nextTitle
}

function duplicateTab(tabId: string) {
  const idx = tabs.value.findIndex((x) => x.tabId === tabId)
  if (idx === -1) return
  const source = tabs.value[idx]
  closeTabMenu()
  const nextTabId = `${source.hostId}-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
  const host = hosts.value.find((h) => h.id === source.hostId)
  recordRecentHost(source.hostId)
  const insertAt = source.pinned
    ? tabs.value.filter((x) => x.pinned).length
    : idx + 1
  tabs.value.splice(insertAt, 0, {
    tabId: nextTabId,
    hostId: source.hostId,
    title: host?.name ?? source.title,
    subtitle: host ? `${host.username}@${host.hostname}:${host.port}` : source.subtitle,
    sessionId: null,
    terminalTheme: host?.terminalTheme ?? source.terminalTheme ?? null,
    status: 'connecting',
    pinned: false,
  })
  activeTabId.value = nextTabId
  activeView.value = 'terminal'
}

function closeTab(tabId: string) {
  const idx = tabs.value.findIndex((t) => t.tabId === tabId)
  if (idx === -1 || tabs.value[idx].pinned) return
  if (tabMenu.value?.tabId === tabId) closeTabMenu()
  if (renamingTabId.value === tabId) cancelRenameTab()
  tabs.value.splice(idx, 1)
  if (activeTabId.value === tabId) {
    activeTabId.value = tabs.value[Math.max(0, idx - 1)]?.tabId ?? null
  }
}

function closeOtherTabs(tabId: string) {
  closeTabMenu()
  cancelRenameTab()
  const keep = tabs.value.find((x) => x.tabId === tabId)
  if (!keep) return
  tabs.value = tabs.value.filter((x) => x.tabId === tabId || x.pinned)
  if (!tabs.value.some((x) => x.tabId === activeTabId.value)) {
    activeTabId.value = keep.tabId
  }
}

function closeRightTabs(tabId: string) {
  closeTabMenu()
  cancelRenameTab()
  const idx = tabs.value.findIndex((x) => x.tabId === tabId)
  if (idx === -1 || idx >= tabs.value.length - 1) return
  tabs.value = tabs.value.filter((x, i) => i <= idx || x.pinned)
  if (activeTabId.value && !tabs.value.some((x) => x.tabId === activeTabId.value)) {
    activeTabId.value = tabId
  }
}

function closeAllTabs() {
  closeTabMenu()
  cancelRenameTab()
  tabs.value = tabs.value.filter((x) => x.pinned)
  if (activeTabId.value && !tabs.value.some((x) => x.tabId === activeTabId.value)) {
    activeTabId.value = tabs.value[tabs.value.length - 1]?.tabId ?? null
  }
}

function onTabDragStart(e: DragEvent, tab: TerminalTab) {
  if (
    renamingTabId.value === tab.tabId ||
    (e.target as HTMLElement | null)?.closest('.s-close')
  ) {
    e.preventDefault()
    return
  }
  closeTabMenu()
  draggingTabId.value = tab.tabId
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', tab.tabId)
  }
}

function onTabDragOver(e: DragEvent, targetTab: TerminalTab) {
  if (!draggingTabId.value || draggingTabId.value === targetTab.tabId) return
  const srcTab = tabs.value.find((x) => x.tabId === draggingTabId.value)
  if (!srcTab || Boolean(srcTab.pinned) !== Boolean(targetTab.pinned)) return
  e.preventDefault()
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
  const el = e.currentTarget as HTMLElement | null
  if (!el) return
  const rect = el.getBoundingClientRect()
  dragOverTabId.value = targetTab.tabId
  dragDropSide.value = e.clientX < rect.left + rect.width / 2 ? 'left' : 'right'
}

function onTabDragLeave(e: DragEvent, targetTab: TerminalTab) {
  const current = e.currentTarget as HTMLElement | null
  const related = e.relatedTarget as Node | null
  if (current && related && current.contains(related)) return
  if (dragOverTabId.value === targetTab.tabId) {
    dragOverTabId.value = null
  }
}

function onTabDrop(e: DragEvent, targetTab: TerminalTab) {
  const sourceId = draggingTabId.value
  const side = dragDropSide.value
  onTabDragEnd()
  if (!sourceId || sourceId === targetTab.tabId) return
  e.preventDefault()
  const fromIdx = tabs.value.findIndex((x) => x.tabId === sourceId)
  const targetIdx = tabs.value.findIndex((x) => x.tabId === targetTab.tabId)
  if (fromIdx === -1 || targetIdx === -1) return
  if (Boolean(tabs.value[fromIdx].pinned) !== Boolean(tabs.value[targetIdx].pinned)) return
  const [moved] = tabs.value.splice(fromIdx, 1)
  let insertIdx = targetIdx + (side === 'right' ? 1 : 0)
  if (fromIdx < insertIdx) insertIdx -= 1
  tabs.value.splice(insertIdx, 0, moved)
}

function onTabDragEnd() {
  draggingTabId.value = null
  dragOverTabId.value = null
}

function patchTab(tabId: string, patch: Partial<TerminalTab>) {
  const tab = tabs.value.find((t) => t.tabId === tabId)
  if (tab) Object.assign(tab, patch)
}
</script>

<template>
  <div class="app-shell" :class="{ 'is-mac': isMac }">
    <!-- Floating global toast (renders above modals) -->
    <Transition name="toast-fade">
      <div v-if="toast" class="toast-float" :class="`toast-${toast.type}`" role="status">
        <CheckCircle2 v-if="toast.type === 'success'" :size="16" class="toast-ico" />
        <XCircle v-else-if="toast.type === 'error'" :size="16" class="toast-ico" />
        <AlertTriangle v-else-if="toast.type === 'warning'" :size="16" class="toast-ico" />
        <Info v-else :size="16" class="toast-ico" />
        <span class="toast-text">{{ toast.text }}</span>
        <button class="toast-close" :title="t('toast.close')" @click="dismissToast">
          <X :size="13" />
        </button>
      </div>
    </Transition>

    <!-- Unified full-width top title bar (holds macOS traffic lights on the far left) -->
    <header class="topbar" data-tauri-drag-region>
      <div class="topbar-left" data-tauri-drag-region>
        <button
          class="btn-icon sidebar-toggle topbar-icon"
          :title="sidebarCollapsed ? t('sidebar.expandSidebar') : t('sidebar.collapseSidebar')"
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
            <TerminalSquare :size="14" /> {{ t('nav.terminal') }}
            <span v-if="tabs.length" class="count">{{ tabs.length }}</span>
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'sftp' }"
            @click="activeView = 'sftp'"
          >
            <FolderSync :size="14" /> {{ t('nav.sftp') }}
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'batch' }"
            @click="activeView = 'batch'"
          >
            <Layers :size="14" /> {{ t('nav.batch') }}
          </button>
          <button
            class="mode-btn"
            :class="{ active: activeView === 'status' }"
            @click="activeView = 'status'"
          >
            <Activity :size="14" /> {{ t('nav.status') }}
          </button>
        </nav>
      </div>

      <div class="topbar-right" data-tauri-drag-region>
        <div class="topbar-group">
          <button
            class="btn-icon topbar-icon"
            :title="`${t('palette.trigger')} (⌘/Ctrl+Shift+P)`"
            @click="showCommandPalette = true"
          >
            <Command :size="15" />
          </button>
          <button
            class="btn-icon topbar-icon"
            :title="t('terminal.snippetsToggle')"
            @click="showSnippetsModal = true"
          >
            <Code2 :size="15" />
          </button>
          <button
            class="btn-icon topbar-icon"
            :title="t('forward.title')"
            @click="showPortForwardModal = true"
          >
            <Cable :size="15" />
          </button>
        </div>

        <div v-if="activeView === 'terminal'" class="topbar-group has-sep">
          <button
            class="btn-icon topbar-icon"
            :class="{ 'topbar-icon-active': splitEnabled }"
            :title="t('terminal.splitToggle')"
            @click="toggleSplitView"
          >
            <Columns2 :size="15" />
          </button>
          <button
            class="btn-icon topbar-icon"
            :class="{ 'topbar-icon-active': showSftpSidePanel }"
            :title="t('terminal.sftpToggle')"
            @click="toggleSftpSidePanel"
          >
            <PanelRight :size="15" />
          </button>
        </div>

        <div class="topbar-group has-sep">
          <button
            class="btn-icon lang-btn"
            :title="t('lang.switchTitle')"
            @click="toggleLocale"
          >
            <Languages :size="14" />
            <span>{{ locale === 'zh-CN' ? '中文' : 'EN' }}</span>
          </button>
          <button
            class="btn-icon topbar-icon"
            :title="t('topbar.appearanceTitle', { theme: activeTheme.name })"
            @click="showAppearanceModal = true"
          >
            <Palette :size="15" />
          </button>
        </div>

        <div v-if="!isMac" class="win-controls">
          <button
            class="win-btn"
            :title="t('window.minimize')"
            @click="minimizeWindow"
          >
            <Minus :size="14" />
          </button>
          <button
            class="win-btn"
            :title="isWindowMaximized ? t('window.restore') : t('window.maximize')"
            @click="toggleMaximizeWindow"
          >
            <Copy v-if="isWindowMaximized" :size="12" style="transform: scaleX(-1)" />
            <Square v-else :size="12" />
          </button>
          <button
            class="win-btn win-close"
            :title="t('window.close')"
            @click="closeWindow"
          >
            <X :size="15" />
          </button>
        </div>
      </div>
    </header>

    <div class="app-body">
    <!-- Sidebar -->
    <aside
      class="sidebar"
      :class="{ collapsed: sidebarCollapsed, 'is-resizing': isResizingSidebar }"
      :style="{ width: sidebarCollapsed ? '0px' : `${effectiveSidebarWidth}px` }"
    >
      <div class="sidebar-inner" :style="{ width: `${effectiveSidebarWidth}px` }">
      <div class="brand" data-tauri-drag-region>
        <div class="brand-mark" data-tauri-drag-region>
          <span class="chev" data-tauri-drag-region>&gt;</span><span class="under" data-tauri-drag-region>_</span>
        </div>
        <div class="brand-text" data-tauri-drag-region>
          <strong data-tauri-drag-region>sshys</strong>
          <span data-tauri-drag-region>{{ t('sidebar.stats', { hosts: hosts.length, groups: groupedHosts.length }) }}</span>
        </div>
        <button class="btn-icon" :title="t('sidebar.addHost')" @click="openAddHost()">
          <Plus :size="16" />
        </button>
      </div>

      <div class="search-box">
        <Search :size="14" class="search-icon" />
        <input v-model="search" :placeholder="t('sidebar.searchPlaceholder')" />
        <button v-if="search" class="search-clear" :title="t('sidebar.clearSearch')" @click="search = ''">
          <X :size="13" />
        </button>
      </div>

      <div v-if="hosts.length" class="host-toolbar">
        <span class="toolbar-info">
          <template v-if="isSearching">{{ t('sidebar.matchedCount', { count: filteredHosts.length }) }}</template>
          <template v-else-if="hostViewMode === 'grouped'">{{ t('sidebar.groupCount', { count: groupedHosts.length }) }}</template>
          <template v-else>{{ t('sidebar.flatView') }}</template>
        </span>
        <div class="toolbar-actions">
          <button
            v-if="hostViewMode === 'grouped' && groupedHosts.length"
            class="btn-icon tool-btn"
            :disabled="isSearching"
            :title="
              isSearching
                ? t('sidebar.expandAllDisabled')
                : allGroupsCollapsed
                  ? t('sidebar.expandAll')
                  : t('sidebar.collapseAll')
            "
            @click="toggleAllGroups"
          >
            <ChevronsUpDown v-if="allGroupsCollapsed" :size="14" />
            <ChevronsDownUp v-else :size="14" />
          </button>
          <button
            class="btn-icon tool-btn"
            :title="hostViewMode === 'grouped' ? t('sidebar.switchToFlat') : t('sidebar.switchToGrouped')"
            @click="toggleHostViewMode"
          >
            <List v-if="hostViewMode === 'grouped'" :size="14" />
            <FolderTree v-else :size="14" />
          </button>
        </div>
      </div>

      <div class="host-scroll">
        <!-- Recent hosts -->
        <div v-if="!isSearching && recentHostEntries.length" class="recent-section">
          <div class="group-header recent-header" @click="recentCollapsed = !recentCollapsed">
            <ChevronRight
              :size="13"
              class="group-chevron"
              :class="{ expanded: !recentCollapsed }"
            />
            <Clock :size="12" class="recent-ico" />
            <span class="group-name">{{ t('sidebar.recentTitle') }}</span>
            <span class="group-count">{{ recentHostEntries.length }}</span>
            <div class="group-actions" @click.stop>
              <button
                class="btn-icon mini-btn"
                :title="t('sidebar.recentClear')"
                @click="clearRecentHosts"
              >
                <Trash2 :size="11" />
              </button>
            </div>
          </div>
          <div v-show="!recentCollapsed" class="recent-list">
            <button
              v-for="h in recentHostEntries"
              :key="`recent-${h.id}`"
              type="button"
              class="recent-chip"
              :class="{ active: selectedHostId === h.id }"
              :title="`${h.username}@${h.hostname}:${h.port}`"
              @click="connectHost(h)"
            >
              <span class="recent-dot"></span>
              <span class="recent-name">{{ h.name }}</span>
            </button>
          </div>
        </div>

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
                :placeholder="t('sidebar.renamePlaceholder')"
                @keydown.enter.prevent="commitRenameGroup(group)"
                @keydown.esc.prevent="cancelRenameGroup"
              />
              <button
                class="btn-icon mini-btn ok"
                :title="t('sidebar.saveGroupName')"
                @click="commitRenameGroup(group)"
              >
                <Check :size="13" />
              </button>
              <button class="btn-icon mini-btn" :title="t('common.cancel')" @click="cancelRenameGroup">
                <X :size="13" />
              </button>
            </div>

            <div
              v-else
              class="group-header"
              :title="isSearching ? t('sidebar.groupHeaderSearchTitle') : t('sidebar.groupHeaderTitle')"
              @click="toggleGroup(group)"
              @contextmenu.prevent.stop="openGroupMenu($event, group, list)"
            >
              <ChevronRight
                :size="13"
                class="group-chevron"
                :class="{ expanded: !isGroupCollapsed(group) }"
              />
              <span class="group-name">{{ displayGroupName(group) }}</span>
              <span class="group-count">{{ list.length }}</span>
              <div class="group-actions" @click.stop>
                <button
                  class="btn-icon mini-btn"
                  :title="t('sidebar.addHostInGroup')"
                  @click="openAddHost(group)"
                >
                  <Plus :size="12" />
                </button>
                <button
                  class="btn-icon mini-btn"
                  :title="t('sidebar.renameGroup')"
                  @click="startRenameGroup(group)"
                >
                  <Pencil :size="11" />
                </button>
                <button
                  class="btn-icon mini-btn"
                  :title="t('sidebar.openGroupTerminals')"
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
                    <KeyRound v-if="h.authMethod === 'key'" :size="11" class="auth-icon" :title="t('sidebar.authKey')" />
                    <Lock v-else-if="h.hasPassword" :size="11" class="auth-icon ok" :title="t('sidebar.authPasswordSaved')" />
                  </div>
                  <div class="host-meta mono">{{ h.username }}@{{ h.hostname }}</div>
                </div>
                <div class="host-actions">
                  <button class="btn-icon" :title="t('common.connect')" @click.stop="connectHost(h)">
                    <TerminalSquare :size="13" />
                  </button>
                  <button class="btn-icon" :title="t('common.edit')" @click.stop="openEditHost(h)">
                    <Pencil :size="12" />
                  </button>
                  <button class="btn-icon danger" :title="t('common.delete')" @click.stop="handleDeleteHost(h)">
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
                <KeyRound v-if="h.authMethod === 'key'" :size="11" class="auth-icon" :title="t('sidebar.authKey')" />
                <Lock v-else-if="h.hasPassword" :size="11" class="auth-icon ok" :title="t('sidebar.authPasswordSaved')" />
              </div>
              <div class="host-meta mono">
                {{ h.username }}@{{ h.hostname }} · {{ displayGroupName(h.group) }}
              </div>
            </div>
            <div class="host-actions">
              <button class="btn-icon" :title="t('common.connect')" @click.stop="connectHost(h)">
                <TerminalSquare :size="13" />
              </button>
              <button class="btn-icon" :title="t('common.edit')" @click.stop="openEditHost(h)">
                <Pencil :size="12" />
              </button>
              <button class="btn-icon danger" :title="t('common.delete')" @click.stop="handleDeleteHost(h)">
                <Trash2 :size="12" />
              </button>
            </div>
          </div>
        </template>

        <div v-if="hosts.length && !filteredHosts.length" class="empty-side">
          <p>{{ t('sidebar.noMatchingHosts') }}</p>
          <button class="btn" @click="search = ''">{{ t('sidebar.clearSearchFilter') }}</button>
        </div>

        <div v-if="!hosts.length" class="empty-side">
          <p>{{ t('sidebar.noHosts') }}</p>
          <button class="btn btn-primary" @click="openAddHost()">
            <Plus :size="14" /> {{ t('sidebar.addFirstHost') }}
          </button>
          <button class="btn" @click="showImportModal = true">
            <FileCode2 :size="14" /> {{ t('sidebar.importSshTabby') }}
          </button>
        </div>
      </div>

      <div class="side-footer">
        <button class="foot-btn" @click="showImportModal = true">
          <FileCode2 :size="14" /> {{ t('sidebar.importExport') }}
        </button>
        <button class="foot-btn" @click="showSyncModal = true">
          <Cloud :size="14" /> {{ t('sidebar.sync') }}
        </button>
      </div>
      </div>
    </aside>

    <div
      v-show="!sidebarCollapsed"
      class="sidebar-resizer"
      :class="{ resizing: isResizingSidebar }"
      :title="t('sidebar.resizerTitle')"
      @pointerdown="startSidebarResize"
      @dblclick="resetSidebarWidth"
    ></div>

    <!-- Main area -->
    <main class="main">
      <!-- Terminal session tab bar -->
      <div v-if="activeView === 'terminal' && tabs.length" class="session-bar">
        <TransitionGroup name="tab-pill">
          <div
            v-for="tab in tabs"
            :key="tab.tabId"
            class="s-tab"
            :class="{
              active: activeTabId === tab.tabId,
              pinned: tab.pinned,
              dragging: draggingTabId === tab.tabId,
              'drop-left': dragOverTabId === tab.tabId && dragDropSide === 'left',
              'drop-right': dragOverTabId === tab.tabId && dragDropSide === 'right',
            }"
            :draggable="renamingTabId !== tab.tabId"
            :title="t('tab.renameTitle')"
            @click="activeTabId = tab.tabId"
            @auxclick.middle.prevent="closeTab(tab.tabId)"
            @dblclick.stop="startRenameTab(tab.tabId)"
            @contextmenu.prevent.stop="openTabMenu($event, tab)"
            @dragstart="onTabDragStart($event, tab)"
            @dragover="onTabDragOver($event, tab)"
            @dragleave="onTabDragLeave($event, tab)"
            @drop="onTabDrop($event, tab)"
            @dragend="onTabDragEnd"
          >
            <span class="s-dot" :class="`s-${tab.status}`"></span>
            <input
              v-if="renamingTabId === tab.tabId"
              :ref="setTabRenameInput"
              v-model="renameTabInput"
              class="s-tab-input"
              :placeholder="t('tab.renamePlaceholder')"
              @click.stop
              @dblclick.stop
              @keydown.enter.prevent="commitRenameTab(tab.tabId)"
              @keydown.esc.prevent="cancelRenameTab"
              @blur="commitRenameTab(tab.tabId)"
            />
            <span v-else class="s-tab-title">{{ tab.title }}</span>
            <Pin v-if="tab.pinned" :size="11" class="s-pin" />
            <button
              v-else
              type="button"
              class="s-close"
              draggable="false"
              :title="t('tab.close')"
              @pointerdown.left.stop.prevent="onClosePointerDown(tab.tabId)"
              @pointerup.left.stop.prevent="onClosePointerUp(tab.tabId)"
              @pointerleave="onClosePointerCancel(tab.tabId)"
              @pointercancel="onClosePointerCancel(tab.tabId)"
              @mousedown.left.stop.prevent
              @dblclick.stop
              @click.stop.prevent
            >
              <X :size="12" />
            </button>
          </div>
        </TransitionGroup>
      </div>

      <!-- Group context menu -->
      <Transition name="ctx-pop">
        <div
          v-if="groupMenu"
          class="tab-context-menu"
          :style="{ left: `${groupMenu.x}px`, top: `${groupMenu.y}px` }"
          @contextmenu.prevent.stop
        >
          <button
            class="ctx-item"
            @click="() => { const g = groupMenu!.group; closeGroupMenu(); startRenameGroup(g) }"
          >
            <Pencil :size="13" />
            <span>{{ t('sidebar.renameGroup') }}</span>
          </button>
          <button
            class="ctx-item"
            @click="() => { const g = groupMenu!.group; closeGroupMenu(); openAddHost(g) }"
          >
            <Plus :size="13" />
            <span>{{ t('sidebar.addHostInGroup') }}</span>
          </button>
          <button
            class="ctx-item"
            @click="() => { const { group: g, hosts: list } = groupMenu!; closeGroupMenu(); connectGroup(g, list) }"
          >
            <TerminalSquare :size="13" />
            <span>{{ t('sidebar.openGroupTerminals') }}</span>
          </button>
          <div class="ctx-sep"></div>
          <button
            class="ctx-item"
            :disabled="isSearching"
            @click="() => { const g = groupMenu!.group; closeGroupMenu(); toggleGroup(g) }"
          >
            <ChevronsUpDown v-if="isGroupCollapsed(groupMenu.group)" :size="13" />
            <ChevronsDownUp v-else :size="13" />
            <span>
              {{
                isGroupCollapsed(groupMenu.group)
                  ? t('sidebar.expandGroup')
                  : t('sidebar.collapseGroup')
              }}
            </span>
          </button>
        </div>
      </Transition>

      <!-- Tab context menu -->
      <Transition name="ctx-pop">
        <div
          v-if="tabMenu"
          class="tab-context-menu"
          :style="{ left: `${tabMenu.x}px`, top: `${tabMenu.y}px` }"
          @contextmenu.prevent.stop
        >
        <button class="ctx-item" @click="togglePinTab(tabMenu.tabId)">
          <PinOff v-if="tabMenuTab?.pinned" :size="13" />
          <Pin v-else :size="13" />
          <span>{{ tabMenuTab?.pinned ? t('tab.unpin') : t('tab.pin') }}</span>
        </button>
        <button class="ctx-item" @click="startRenameTab(tabMenu.tabId)">
          <Pencil :size="13" />
          <span>{{ t('tab.rename') }}</span>
        </button>
        <button class="ctx-item" @click="duplicateTab(tabMenu.tabId)">
          <Copy :size="13" />
          <span>{{ t('tab.duplicate') }}</span>
        </button>
        <div class="ctx-sep"></div>
        <button
          class="ctx-item"
          :disabled="Boolean(tabMenuTab?.pinned)"
          @click="closeTab(tabMenu.tabId)"
        >
          <X :size="13" />
          <span>{{ t('tab.close') }}</span>
        </button>
        <button
          class="ctx-item"
          :disabled="tabs.filter((x) => x.tabId !== tabMenu?.tabId && !x.pinned).length === 0"
          @click="closeOtherTabs(tabMenu.tabId)"
        >
          <span class="ctx-spacer"></span>
          <span>{{ t('tab.closeOthers') }}</span>
        </button>
        <button
          class="ctx-item"
          :disabled="tabMenuIndex < 0 || tabs.slice(tabMenuIndex + 1).every((x) => x.pinned)"
          @click="closeRightTabs(tabMenu.tabId)"
        >
          <span class="ctx-spacer"></span>
          <span>{{ t('tab.closeRight') }}</span>
        </button>
        <div class="ctx-sep"></div>
        <button
          class="ctx-item ctx-danger"
          :disabled="tabs.every((x) => x.pinned)"
          @click="closeAllTabs"
        >
          <Trash2 :size="13" />
          <span>{{ t('tab.closeAll') }}</span>
        </button>
        </div>
      </Transition>

      <!-- Workspace content -->
      <section class="workspace">
        <!-- Keep terminal panes alive across view switches -->
        <div v-show="activeView === 'terminal'" class="term-layout">
          <div class="term-stack" :class="{ 'split-active': Boolean(effectiveSplitTabId) }">
            <div v-if="!tabs.length" class="welcome">
              <div class="welcome-hero">
                <div class="welcome-logo" aria-hidden="true">
                  <span class="chev">&gt;</span><span class="under">_</span>
                </div>
                <h2 class="welcome-title">sshys</h2>
                <p class="welcome-tagline">{{ t('welcome.tagline') }}</p>

                <div class="welcome-actions">
                  <button class="btn btn-primary" @click="openAddHost()">
                    <Plus :size="14" /> {{ t('welcome.addHost') }}
                  </button>
                  <button class="btn" @click="showImportModal = true">
                    <FileCode2 :size="14" /> {{ t('welcome.importSshTabby') }}
                  </button>
                  <button class="btn" @click="showSyncModal = true">
                    <Cloud :size="14" /> {{ t('welcome.configureSync') }}
                  </button>
                </div>

                <button type="button" class="welcome-palette-hint" @click="showCommandPalette = true">
                  <span class="kbd-group" aria-hidden="true">
                    <template v-if="isMac">
                      <kbd>⌘</kbd><kbd>⇧</kbd><kbd>P</kbd>
                    </template>
                    <template v-else>
                      <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>P</kbd>
                    </template>
                  </span>
                  <span>{{ t('welcome.commandPaletteHint') }}</span>
                </button>

                <div v-if="recentHostEntries.length" class="welcome-recent">
                  <span class="welcome-recent-label">{{ t('sidebar.recentTitle') }}</span>
                  <div class="welcome-recent-list">
                    <button
                      v-for="h in recentHostEntries.slice(0, 5)"
                      :key="`w-recent-${h.id}`"
                      type="button"
                      class="welcome-recent-btn"
                      :title="`${h.username}@${h.hostname}:${h.port}`"
                      @click="connectHost(h)"
                    >
                      <Server :size="12" class="welcome-recent-ico" />
                      <span>{{ h.name }}</span>
                    </button>
                  </div>
                </div>
              </div>

              <div class="welcome-footer">
                <p v-if="hosts.length" class="welcome-tip">{{ t('welcome.hint') }}</p>
                <div v-if="dataDir" class="welcome-datadir" :title="dataDir">
                  <FolderOpen :size="12" class="welcome-datadir-ico" />
                  <span class="welcome-datadir-label">{{ t('welcome.dataDirLabel') }}</span>
                  <span class="welcome-datadir-text mono">{{ dataDir }}</span>
                  <button
                    type="button"
                    class="welcome-copy-btn"
                    :class="{ copied: dataDirCopied }"
                    :title="t('welcome.copyDataDir')"
                    @click="copyDataDir"
                  >
                    <Check v-if="dataDirCopied" :size="12" />
                    <Copy v-else :size="12" />
                  </button>
                </div>
              </div>
            </div>
            <TerminalPane
              v-for="tab in stablePaneTabs"
              :key="tab.tabId"
              :ref="(el) => setTerminalPaneRef(tab.tabId, el)"
              :tab="tab"
              :active="
                activeView === 'terminal' &&
                (activeTabId === tab.tabId || effectiveSplitTabId === tab.tabId)
              "
              @status="(patch) => patchTab(tab.tabId, patch)"
              @save-theme="handleSaveHostTheme"
              @notify="notify"
            />
          </div>
          <div
            v-if="showSftpSidePanel && tabs.length"
            class="drawer-resizer"
            :class="{ resizing: isResizingSftpDrawer }"
            :title="t('sidebar.resizerTitle')"
            @pointerdown="startSftpDrawerResize"
            @dblclick="resetSftpDrawerWidth"
          ></div>
          <aside
            class="term-sftp-drawer"
            :class="{
              collapsed: !showSftpSidePanel || !tabs.length,
              'is-resizing': isResizingSftpDrawer,
            }"
            :style="{
              width: !showSftpSidePanel || !tabs.length ? '0px' : `${effectiveSftpDrawerWidth}px`,
            }"
          >
            <div
              class="term-sftp-drawer-inner"
              :style="{ width: `${effectiveSftpDrawerWidth}px` }"
            >
              <SftpView
                v-if="tabs.length"
                :hosts="hosts"
                :selected-host-id="activeTabHostId"
                compact
                @close="showSftpSidePanel = false"
              />
            </div>
          </aside>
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
    </div>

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
    <CommandPalette
      :visible="showCommandPalette"
      :hosts="hosts"
      :snippets="snippets"
      :actions="paletteActions"
      @close="showCommandPalette = false"
      @connect-host="connectHost"
      @run-snippet="(s) => sendSnippetToActiveTerminal(s.command, true)"
      @switch-theme="switchGlobalTheme"
    />
    <SnippetsModal
      :visible="showSnippetsModal"
      :snippets="snippets"
      :has-active-terminal="Boolean(activeTabId)"
      @close="showSnippetsModal = false"
      @changed="reload"
      @send="sendSnippetToActiveTerminal"
      @notify="notify"
    />
    <PortForwardModal
      :visible="showPortForwardModal"
      :hosts="hosts"
      @close="showPortForwardModal = false"
      @notify="notify"
    />
  </div>
</template>

<style scoped>
.app-shell {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--bg-app);
}

.app-body {
  flex: 1;
  min-height: 0;
  display: flex;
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

.toast-success { border-left: 3px solid var(--accent); }
.toast-success .toast-ico { color: var(--accent); flex-shrink: 0; }

.toast-error { border-left: 3px solid var(--danger); }
.toast-error .toast-ico { color: var(--danger); flex-shrink: 0; }

.toast-warning { border-left: 3px solid var(--warn); }
.toast-warning .toast-ico { color: var(--warn); flex-shrink: 0; }

.toast-info { border-left: 3px solid var(--accent-blue); }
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
  min-width: 0;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border);
  overflow: hidden;
  transition: width 0.22s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.18s ease, border-color 0.18s ease;
  will-change: width;
}

.sidebar.collapsed {
  border-right-color: transparent;
  opacity: 0;
  pointer-events: none;
}

.sidebar.is-resizing {
  transition: none;
}

.sidebar-inner {
  height: 100%;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  overflow: hidden;
}

.sidebar-resizer {
  width: 8px;
  margin-left: -4px;
  margin-right: -4px;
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
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background 0.12s ease;
}

.sidebar-resizer:hover::after,
.sidebar-resizer.resizing::after {
  background: var(--accent);
}

.brand {
  height: 54px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 12px 0 14px;
  user-select: none;
}

.brand-mark {
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  border-radius: 9px;
  background: linear-gradient(145deg, color-mix(in srgb, var(--accent) 16%, var(--bg-surface)), var(--bg-surface) 72%);
  border: 1px solid color-mix(in srgb, var(--accent) 28%, var(--border-strong));
  box-shadow:
    inset 0 1px 0 color-mix(in srgb, var(--text-primary) 8%, transparent),
    0 1px 2px rgba(0, 0, 0, 0.24);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-weight: 700;
  font-size: 13px;
  letter-spacing: -0.5px;
  white-space: nowrap;
  flex-direction: row;
}

.chev { color: var(--accent); }
.under { color: var(--accent-blue); }

.brand-text {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
  line-height: 1.2;
}

.brand-text strong {
  font-size: 14px;
  font-weight: 650;
  letter-spacing: 0.02em;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.brand-text span {
  font-size: 11px;
  color: var(--text-muted);
  font-feature-settings: "tnum" 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.brand > .btn-icon {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border-radius: 7px;
}

.search-box {
  position: relative;
  padding: 2px 12px 8px;
}

.search-box:focus-within .search-icon {
  color: var(--accent);
}

.search-box input {
  width: 100%;
  height: 32px;
  padding: 0 28px 0 30px;
  font-size: 12px;
  border-radius: 7px;
  line-height: 30px;
}

.search-icon {
  position: absolute;
  left: 22px;
  top: 18px;
  margin-top: -7px;
  color: var(--text-muted);
  pointer-events: none;
  transition: color 0.14s ease;
}

.search-clear {
  position: absolute;
  right: 16px;
  top: 18px;
  margin-top: -10px;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 5px;
  color: var(--text-muted);
}
.search-clear:hover {
  color: var(--text-primary);
  background: var(--bg-surface-hover);
}

.host-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 28px;
  padding: 0 10px 6px 14px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 6px;
}

.toolbar-info {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.toolbar-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}

.tool-btn {
  padding: 4px;
  border-radius: 5px;
}

.tool-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.host-scroll {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 0 8px 10px;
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
  height: 30px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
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
  font-size: 12px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.group-count {
  font-size: 11px;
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

.recent-section {
  margin-bottom: 6px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--border);
}

.recent-ico {
  color: var(--accent-blue);
  flex-shrink: 0;
}

.recent-list {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  padding: 5px 4px 3px 6px;
}

.recent-chip {
  max-width: 100%;
  height: 25px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 9px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border);
  transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
}

.recent-chip:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
  border-color: var(--border-strong);
}

.recent-chip.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 24%, transparent);
}

.recent-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--text-muted);
  flex-shrink: 0;
}

.recent-chip:hover .recent-dot,
.recent-chip.active .recent-dot {
  background: var(--accent);
}

.recent-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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

.host-item::before {
  content: '';
  position: absolute;
  left: 0;
  top: 9px;
  bottom: 9px;
  width: 2px;
  border-radius: 2px;
  background: var(--accent);
  opacity: 0;
  transform: scaleY(0.4);
  transition: opacity 0.15s ease, transform 0.18s cubic-bezier(0.22, 1, 0.36, 1);
}

.host-item:hover {
  --row-bg: var(--bg-surface-hover);
  background: var(--row-bg);
}

.host-item.selected {
  --row-bg: color-mix(in srgb, var(--accent) 9%, var(--bg-sidebar));
  background: var(--row-bg);
}

.host-item.selected::before {
  opacity: 1;
  transform: scaleY(1);
}

.host-item.selected:hover {
  --row-bg: color-mix(in srgb, var(--accent) 14%, var(--bg-sidebar));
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
  letter-spacing: 0.01em;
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
  height: 46px;
  flex-shrink: 0;
  position: relative;
  z-index: 25;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 0 0 12px;
  background: var(--bg-bar);
  border-bottom: 1px solid var(--border);
  user-select: none;
}

.topbar button {
  -webkit-app-region: no-drag;
}

.topbar-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.sidebar-toggle {
  flex-shrink: 0;
}

.mode-tabs {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 8px;
  background: var(--bg-input);
  border: 1px solid var(--border);
}

.mode-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 26px;
  padding: 0 11px;
  border-radius: 6px;
  border: 1px solid transparent;
  font-size: 12px;
  white-space: nowrap;
  color: var(--text-secondary);
  transition: background 0.14s ease, color 0.14s ease, box-shadow 0.14s ease, border-color 0.14s ease;
}

.mode-btn:hover:not(.active) {
  background: color-mix(in srgb, var(--bg-surface-hover) 70%, transparent);
  color: var(--text-primary);
}

.mode-btn.active {
  background: var(--bg-surface);
  border-color: color-mix(in srgb, var(--border-strong) 65%, transparent);
  color: var(--accent);
  font-weight: 500;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22);
}

.count {
  font-size: 10px;
  line-height: 15px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
  font-family: var(--font-mono);
}

.topbar-right {
  display: flex;
  align-items: center;
  gap: 0;
  height: 100%;
  flex-shrink: 0;
}

.topbar-group {
  display: flex;
  align-items: center;
  gap: 2px;
}

.topbar-group.has-sep {
  margin-left: 6px;
  padding-left: 8px;
  border-left: 1px solid var(--border);
}

.topbar-icon {
  width: 28px;
  height: 28px;
  padding: 0;
  border-radius: 6px;
}

.topbar-icon:hover {
  background: var(--bg-surface-hover);
}

.topbar-icon.topbar-icon-active {
  color: var(--accent);
  background: var(--accent-soft);
}


.win-controls {
  display: flex;
  align-items: center;
  height: 100%;
  margin-left: 8px;
  border-left: 1px solid var(--border);
}

.win-btn {
  width: 44px;
  height: 100%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-secondary);
  border-radius: 0;
  transition: background 0.12s, color 0.12s;
}

.win-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.win-btn.win-close:hover {
  background: #e81123;
  color: #ffffff;
}

/* macOS: native traffic lights live at the far left of the full-width top bar */
.is-mac .topbar {
  padding-left: 82px;
}

.is-mac .topbar-right {
  padding-right: 12px;
}

.lang-btn {
  height: 28px;
  gap: 5px;
  padding: 0 7px;
  font-size: 11.5px;
  border-radius: 6px;
  color: var(--text-secondary);
}

.lang-btn:hover {
  color: var(--text-primary);
  background: var(--bg-surface-hover);
}

.session-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  background: var(--bg-bar);
  border-bottom: 1px solid var(--border);
  overflow-x: auto;
  overflow-y: hidden;
  user-select: none;
  scroll-behavior: smooth;
}

.s-tab {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 6px 4px 9px;
  border-radius: 6px;
  border: 1px solid transparent;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
  white-space: nowrap;
  flex-shrink: 0;
  max-width: 240px;
  overflow: hidden;
  transition:
    background 0.14s ease,
    color 0.14s ease,
    border-color 0.14s ease,
    opacity 0.16s ease,
    transform 0.18s cubic-bezier(0.22, 1, 0.36, 1);
}

.s-tab:hover:not(.active) {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.s-tab.active {
  background: var(--bg-surface);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.s-tab.active {
  position: relative;
}

.tab-pill-enter-active,
.tab-pill-leave-active {
  transition:
    opacity 0.16s ease,
    transform 0.2s cubic-bezier(0.22, 1, 0.36, 1),
    max-width 0.2s cubic-bezier(0.22, 1, 0.36, 1),
    padding 0.2s cubic-bezier(0.22, 1, 0.36, 1),
    margin 0.2s cubic-bezier(0.22, 1, 0.36, 1);
}

.tab-pill-enter-from,
.tab-pill-leave-to {
  opacity: 0;
  transform: scale(0.92);
  max-width: 0;
  padding-left: 0;
  padding-right: 0;
  margin-right: -4px;
}

.tab-pill-move {
  transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
}

.ctx-pop-enter-active {
  transition: opacity 0.13s ease-out, transform 0.15s cubic-bezier(0.22, 1, 0.36, 1);
  transform-origin: top left;
}

.ctx-pop-leave-active {
  transition: opacity 0.09s ease-in, transform 0.1s ease-in;
  transform-origin: top left;
}

.ctx-pop-enter-from,
.ctx-pop-leave-to {
  opacity: 0;
  transform: scale(0.95) translateY(-4px);
}

.s-tab.pinned {
  border: 1px solid color-mix(in srgb, var(--accent-blue) 35%, var(--border));
}

.s-pin {
  color: var(--accent-blue);
  flex-shrink: 0;
  opacity: 0.85;
}

.s-tab.dragging {
  opacity: 0.45;
}

.s-tab.drop-left::before,
.s-tab.drop-right::after {
  content: '';
  position: absolute;
  top: 3px;
  bottom: 3px;
  width: 2px;
  border-radius: 2px;
  background: var(--accent);
}
.s-tab.drop-left::before { left: -3px; }
.s-tab.drop-right::after { right: -3px; }

.s-tab-input {
  width: 112px;
  padding: 1px 5px;
  font-size: 12px;
  line-height: 1.3;
  border-radius: 4px;
  background: var(--bg-input);
  border: 1px solid var(--accent);
  color: var(--text-primary);
}

.tab-context-menu {
  position: fixed;
  z-index: 300;
  min-width: 168px;
  padding: 5px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.ctx-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 9px;
  border-radius: 5px;
  font-size: 12px;
  color: var(--text-primary);
  text-align: left;
  transition: background 0.1s;
}

.ctx-item:hover:not(:disabled) {
  background: var(--bg-surface-hover);
}

.ctx-item:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.ctx-danger {
  color: var(--danger);
}

.ctx-danger:hover:not(:disabled) {
  background: var(--danger-soft);
}

.ctx-spacer {
  width: 13px;
  flex-shrink: 0;
}

.ctx-sep {
  height: 1px;
  margin: 3px 4px;
  background: var(--border);
}

.s-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}
.s-connecting {
  background: var(--warn);
  box-shadow: 0 0 6px color-mix(in srgb, var(--warn) 65%, transparent);
  animation: dot-pulse 1.2s ease-in-out infinite;
}
.s-connected {
  background: var(--accent);
  box-shadow: 0 0 6px color-mix(in srgb, var(--accent) 65%, transparent);
}
.s-error, .s-closed { background: var(--danger); }

@keyframes dot-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.45; transform: scale(0.82); }
}

.s-close {
  position: relative;
  z-index: 2;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  margin-left: 1px;
  flex-shrink: 0;
  border-radius: 4px;
  background: transparent;
  cursor: pointer;
  pointer-events: auto;
  transition: background 0.12s ease, color 0.12s ease;
}
.s-close:hover {
  color: var(--danger);
  background: var(--danger-soft);
}
.s-close:active {
  filter: brightness(0.88);
}

.workspace {
  flex: 1;
  min-height: 0;
  position: relative;
}

.term-layout {
  width: 100%;
  height: 100%;
  display: flex;
  min-width: 0;
}

.term-stack {
  flex: 1;
  min-width: 0;
  height: 100%;
}

.term-stack.split-active {
  display: flex;
  gap: 1px;
  background: var(--border);
}

.term-stack.split-active :deep(.term-wrap:not(.hidden)) {
  flex: 1;
  min-width: 0;
}

.drawer-resizer {
  width: 8px;
  margin-left: -4px;
  margin-right: -4px;
  flex-shrink: 0;
  cursor: col-resize;
  position: relative;
  z-index: 20;
  touch-action: none;
}

.drawer-resizer::after {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background 0.12s ease;
}

.drawer-resizer:hover::after,
.drawer-resizer.resizing::after {
  background: var(--accent);
}

.term-sftp-drawer {
  width: 380px;
  min-width: 0;
  flex-shrink: 0;
  border-left: 1px solid var(--border);
  background: var(--bg-sidebar);
  overflow: hidden;
  transition: width 0.22s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.18s ease, border-color 0.18s ease;
  will-change: width;
}

.term-sftp-drawer.collapsed {
  border-left-color: transparent;
  opacity: 0;
  pointer-events: none;
}

.term-sftp-drawer.is-resizing {
  transition: none;
}

.term-sftp-drawer-inner {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.welcome {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 32px 24px 104px;
  color: var(--text-secondary);
  text-align: center;
  overflow: hidden auto;
}

.welcome::before {
  content: '';
  position: absolute;
  inset: 0;
  pointer-events: none;
  background:
    radial-gradient(ellipse 46% 38% at 50% 42%, color-mix(in srgb, var(--accent) 5.5%, transparent), transparent 72%);
}

.welcome-hero {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  max-width: 600px;
  animation: welcome-fade-in 0.32s cubic-bezier(0.22, 1, 0.36, 1) both;
}

@keyframes welcome-fade-in {
  from {
    opacity: 0;
    transform: translateY(8px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.welcome-logo {
  width: 64px;
  height: 64px;
  border-radius: 16px;
  background: linear-gradient(150deg, color-mix(in srgb, var(--accent) 14%, var(--bg-surface)), var(--bg-surface) 68%);
  border: 1px solid color-mix(in srgb, var(--accent) 30%, var(--border-strong));
  box-shadow:
    0 0 0 6px color-mix(in srgb, var(--accent) 4%, transparent),
    0 0 0 7px color-mix(in srgb, var(--accent) 10%, transparent),
    0 10px 28px rgba(0, 0, 0, 0.28),
    inset 0 1px 0 color-mix(in srgb, var(--text-primary) 9%, transparent);
  display: flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-size: 26px;
  font-weight: 700;
  letter-spacing: -1px;
  margin-bottom: 18px;
  white-space: nowrap;
  flex-direction: row;
}

.welcome-logo .under {
  animation: welcome-blink 1.2s steps(1) infinite;
}

@keyframes welcome-blink {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.2; }
}

.welcome-title {
  margin: 0;
  font-family: var(--font-mono);
  font-size: 28px;
  font-weight: 700;
  line-height: 1.15;
  letter-spacing: -0.02em;
  color: var(--text-primary);
}

.welcome-tagline {
  margin: 10px 0 0;
  max-width: 560px;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text-secondary);
}

.welcome-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 10px;
  margin-top: 24px;
}

.welcome-actions .btn {
  height: 34px;
  padding: 0 14px;
  border-radius: 8px;
  font-size: 12.5px;
  gap: 6px;
}

.welcome-palette-hint {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-top: 16px;
  padding: 3px 8px 3px 4px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--text-muted);
  transition: color 0.14s ease, background 0.14s ease;
}

.welcome-palette-hint:hover {
  color: var(--text-primary);
  background: color-mix(in srgb, var(--bg-surface) 70%, transparent);
}

.kbd-group {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}

.kbd-group kbd {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 20px;
  padding: 0 5px;
  border-radius: 5px;
  font-family: var(--font-sans);
  font-size: 11px;
  font-weight: 500;
  line-height: 1;
  color: var(--text-secondary);
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  box-shadow: 0 1px 0 var(--border);
}

.welcome-recent {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 9px;
  margin-top: 28px;
  padding-top: 20px;
  border-top: 1px solid color-mix(in srgb, var(--border) 70%, transparent);
  width: min(460px, 100%);
}

.welcome-recent-label {
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.06em;
  color: var(--text-muted);
}

.welcome-recent-list {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 7px;
}

.welcome-recent-btn {
  max-width: 100%;
  height: 30px;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0 11px;
  border-radius: 7px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-primary);
  background: var(--bg-surface);
  border: 1px solid var(--border);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  transition: background 0.14s ease, color 0.14s ease, border-color 0.14s ease, transform 0.14s ease;
}

.welcome-recent-btn span:last-child {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.welcome-recent-ico {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: color 0.14s ease;
}

.welcome-recent-btn:hover {
  color: var(--accent);
  background: var(--bg-surface-hover);
  border-color: color-mix(in srgb, var(--accent) 38%, var(--border));
  transform: translateY(-1px);
}

.welcome-recent-btn:hover .welcome-recent-ico {
  color: var(--accent);
}

.welcome-footer {
  position: absolute;
  left: 20px;
  right: 20px;
  bottom: 20px;
  z-index: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
}

.welcome-tip {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--text-muted);
  opacity: 0.88;
}

.welcome-datadir {
  max-width: min(520px, 100%);
  height: 26px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 4px 0 9px;
  border-radius: 6px;
  font-size: 11px;
  color: var(--text-muted);
  background: color-mix(in srgb, var(--bg-sidebar) 75%, transparent);
  border: 1px solid color-mix(in srgb, var(--border) 75%, transparent);
}

.welcome-datadir-ico {
  flex-shrink: 0;
  opacity: 0.85;
}

.welcome-datadir-label {
  flex-shrink: 0;
  color: var(--text-muted);
}

.welcome-datadir-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 10.5px;
}

.welcome-copy-btn {
  width: 22px;
  height: 20px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 4px;
  color: var(--text-muted);
  transition: background 0.12s ease, color 0.12s ease;
}

.welcome-copy-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.welcome-copy-btn.copied {
  color: var(--accent);
}

@media (prefers-reduced-motion: reduce) {
  .welcome-hero,
  .welcome-logo .under {
    animation: none;
  }
}
</style>
