<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRaw, watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { save } from '@tauri-apps/plugin-dialog'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { WebglAddon } from '@xterm/addon-webgl'
import { ChevronDown, ChevronUp, CircleDot, Minus, Palette, Plus, RotateCw, Search, Square, X } from 'lucide-vue-next'
import { api } from '@/api/sshys'
import { t } from '@/i18n'
import {
  appearance,
  resolveTerminalTheme,
  stepFontSize,
  THEMES,
  type TerminalThemeChoice,
} from '@/theme/themes'
import type { TerminalTab } from '@/types'

const props = defineProps<{
  tab: TerminalTab
  active: boolean
}>()

const emit = defineEmits<{
  status: [patch: Partial<TerminalTab>]
  saveTheme: [hostId: string, themeId: TerminalThemeChoice]
  notify: [text: string, type: 'success' | 'error' | 'warning' | 'info']
}>()

const containerRef = ref<HTMLElement | null>(null)
const tabThemeOverride = ref<TerminalThemeChoice>(
  (props.tab.terminalTheme as TerminalThemeChoice | null) || 'follow-ui'
)
const resolvedTermTheme = computed(() => resolveTerminalTheme(tabThemeOverride.value))

watch(
  () => props.tab.terminalTheme,
  (next) => {
    tabThemeOverride.value = (next as TerminalThemeChoice | null) || 'follow-ui'
  }
)

function onThemeChange() {
  emit('saveTheme', props.tab.hostId, tabThemeOverride.value)
}
let term: Terminal | null = null
let fitAddon: FitAddon | null = null
let searchAddon: SearchAddon | null = null
let webglAddon: WebglAddon | null = null
let resizeObserver: ResizeObserver | null = null
let unlistenClosed: UnlistenFn | null = null
let unlistenDragDrop: UnlistenFn | null = null
let sessionId: string | null = null

// Search bar state
const showSearch = ref(false)
const searchQuery = ref('')
const searchCaseSensitive = ref(false)
const searchInputRef = ref<HTMLInputElement | null>(null)

// Session recording state
const isRecording = ref(false)
const MAX_LOG_BYTES = 5 * 1024 * 1024
let recordedBytes = 0
let recordedChunks: string[] = []
const textDecoder = new TextDecoder()

function openSearch() {
  showSearch.value = true
  nextTick(() => {
    searchInputRef.value?.focus()
    searchInputRef.value?.select()
  })
}

function closeSearch() {
  showSearch.value = false
  searchAddon?.clearDecorations()
  term?.focus()
}

function findNext() {
  if (!searchQuery.value) return
  searchAddon?.findNext(searchQuery.value, { caseSensitive: searchCaseSensitive.value })
}

function findPrev() {
  if (!searchQuery.value) return
  searchAddon?.findPrevious(searchQuery.value, { caseSensitive: searchCaseSensitive.value })
}

watch([searchQuery, searchCaseSensitive], () => {
  if (showSearch.value && searchQuery.value) {
    searchAddon?.findNext(searchQuery.value, {
      caseSensitive: searchCaseSensitive.value,
      incremental: true,
    })
  }
})

async function toggleRecording() {
  if (!isRecording.value) {
    recordedChunks = []
    recordedBytes = 0
    isRecording.value = true
    return
  }
  isRecording.value = false
  const content = recordedChunks.join('')
  recordedChunks = []
  recordedBytes = 0
  if (!content) return
  const safeName = props.tab.title.replace(/[^a-zA-Z0-9._-]/g, '_')
  const target = await save({
    defaultPath: `${safeName}-${Date.now()}.log`,
    title: t('terminal.recordStop'),
  })
  if (!target) return
  try {
    const bytes = await api.saveTerminalLog(target, content)
    emit('notify', t('terminal.recordSaved', { bytes }), 'success')
  } catch (err) {
    emit('notify', String(err), 'error')
  }
}

function shellEscape(path: string): string {
  if (!/[\s"'\\$`!()&;|<>?*[\]{}]/.test(path)) return path
  return `'${path.replace(/'/g, "'\\''")}'`
}

function sendCommand(command: string, pressEnter = true) {
  if (!sessionId) return
  const payload = pressEnter ? `${command}\r` : command
  api.sshWrite(sessionId, encoder.encode(payload)).catch(() => {})
  term?.focus()
}

defineExpose({ sendCommand, openSearch })
let isConnecting = false
let reconnectPending = false
let intentionalDisconnect = false
let isPastingNow = false
const UNDO_PASTE_WINDOW_MS = 15000
let lastUndoablePaste: { count: number; at: number } | null = null
const pendingPasteText = ref<string | null>(null)
const pastePreviewRef = ref<HTMLTextAreaElement | null>(null)
const pendingPasteLineCount = computed(() =>
  pendingPasteText.value ? pendingPasteText.value.split(/\r\n|\r|\n/).length : 0
)
const pendingPasteCharCount = computed(() =>
  pendingPasteText.value ? Array.from(pendingPasteText.value).length : 0
)
const encoder = new TextEncoder()

function sendPaste(text: string) {
  if (!term || !text) return
  if (!sessionId && reconnectPending && !isConnecting) return
  const isSingleLine = !/[\r\n]/.test(text)
  isPastingNow = true
  try {
    term.paste(text)
  } finally {
    isPastingNow = false
  }
  if (isSingleLine && sessionId) {
    const count = Array.from(text).length
    lastUndoablePaste = count > 0 ? { count, at: Date.now() } : null
  } else {
    lastUndoablePaste = null
  }
}

function handlePasteText(text: string) {
  if (!text || !term) return
  if (!sessionId && reconnectPending && !isConnecting) return
  if (appearance.confirmMultilinePaste && /[\r\n]/.test(text)) {
    pendingPasteText.value = text
    nextTick(() => {
      pastePreviewRef.value?.focus()
    })
    return
  }
  sendPaste(text)
}

function confirmPendingPaste() {
  const text = pendingPasteText.value
  pendingPasteText.value = null
  if (text) {
    sendPaste(text)
  }
  term?.focus()
}

function cancelPendingPaste() {
  pendingPasteText.value = null
  term?.focus()
}

function clearBlankSelection() {
  if (!term) return
  if (term.hasSelection() && term.getSelection().trim().length === 0) {
    term.clearSelection()
  }
}

function stripTerminalControl(input: string): string {
  // Remove OSC/CSI/single-char ANSI escape sequences and C0/DEL/C1 control chars
  return input
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, '')
    .replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, '')
    .replace(/\x1b[@-Z\\-_]/g, '')
    .replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/g, '')
}

async function connect() {
  if (!term || !fitAddon || isConnecting) return
  isConnecting = true
  reconnectPending = false
  if (sessionId) {
    intentionalDisconnect = true
    await api.sshDisconnect(sessionId).catch(() => {})
    sessionId = null
  }
  fitAddon.fit()
  term.clearSelection()
  term.reset()
  const safeTitle = stripTerminalControl(props.tab.title)
  const safeSub = stripTerminalControl(props.tab.subtitle)
  term.writeln(`\x1b[36m[sshys]\x1b[0m ${t('terminal.connecting', { title: safeTitle, subtitle: safeSub })}`)
  emit('status', { status: 'connecting', error: undefined, sessionId: null })

  try {
    const sid = await api.sshConnect(props.tab.hostId, term.cols, term.rows, (chunk) => {
      term?.write(chunk)
      if (isRecording.value && recordedBytes < MAX_LOG_BYTES) {
        const text = textDecoder.decode(chunk, { stream: true })
        recordedBytes += chunk.byteLength
        recordedChunks.push(text)
      }
    })
    intentionalDisconnect = false
    sessionId = sid
    emit('status', { status: 'connected', sessionId: sid })
    term.focus()
  } catch (err) {
    const message = stripTerminalControl(String(err)).replace(/\r?\n/g, '\r\n')
    reconnectPending = true
    term.writeln(`\r\n\x1b[31m[sshys] ${t('terminal.connectFailed', { error: message })}\x1b[0m`)
    term.writeln(`\x1b[33m[sshys] ${t('terminal.pressAnyKeyReconnect')}\x1b[0m`)
    emit('status', { status: 'error', error: String(err), sessionId: null })
    term.focus()
  } finally {
    isConnecting = false
  }
}

function handleResize() {
  if (!props.active || !fitAddon || !term) return
  fitAddon.fit()
  if (sessionId) {
    api.sshResize(sessionId, term.cols, term.rows).catch(() => {})
  }
}

function handlePointerUp() {
  // Defer a tick so xterm finishes updating its selection state first
  requestAnimationFrame(() => clearBlankSelection())
}

function handleWheel() {
  clearBlankSelection()
}

function isLastRowOrEmpty(e: MouseEvent): boolean {
  if (!term || !containerRef.value) return false
  const screen = containerRef.value.querySelector('.xterm-screen') as HTMLElement | null
  if (!screen) return false
  const rect = screen.getBoundingClientRect()
  if (e.clientY > rect.bottom || e.clientX > rect.right || e.clientY < rect.top || e.clientX < rect.left) {
    return true
  }
  const cellHeight = rect.height / Math.max(1, term.rows)
  const row = Math.floor((e.clientY - rect.top) / cellHeight)
  const buf = term.buffer.active
  const lineIndex = buf.viewportY + row
  let lastNonEmpty = -1
  for (let i = buf.length - 1; i >= buf.viewportY; i--) {
    const line = buf.getLine(i)?.translateToString(true) ?? ''
    if (line.trim().length > 0) {
      lastNonEmpty = i
      break
    }
  }
  return lineIndex > lastNonEmpty
}

function handlePointerDown(e: MouseEvent) {
  lastUndoablePaste = null
  if (!term || e.button !== 0) return
  if (isLastRowOrEmpty(e)) {
    term.clearSelection()
    window.getSelection()?.removeAllRanges()
    e.stopPropagation()
    e.preventDefault()
    term.focus()
  }
}

function handleMouseMove(e: MouseEvent) {
  if (!term) return
  // Prevent macOS WKWebView from hijacking drag selection gestures
  if (e.buttons === 1) {
    e.preventDefault()
  } else if (term.hasSelection() && term.getSelection().trim().length === 0) {
    // If no button is pressed (hover/single-finger slide), clear any stray blank selection
    term.clearSelection()
    window.getSelection()?.removeAllRanges()
  }
}

function handleContainerPaste(e: ClipboardEvent) {
  if (!props.active || !term) return
  const target = e.target as HTMLElement | null
  if (target?.closest('.paste-preview-input')) return
  const text = e.clipboardData?.getData('text/plain')
  if (!text) return
  e.preventDefault()
  e.stopPropagation()
  handlePasteText(text)
}

function handleWindowPaste(e: ClipboardEvent) {
  if (!props.active || !term) return
  const target = e.target as HTMLElement | null
  // Ignore pastes targeting other inputs/textareas/modals (including the paste preview editor)
  if (target && target !== term.textarea && target.closest('input, textarea, [contenteditable="true"]')) {
    return
  }
  // Container capture handler already processed events inside containerRef
  if (containerRef.value && target && containerRef.value.contains(target)) {
    return
  }
  const text = e.clipboardData?.getData('text/plain')
  if (text) {
    e.preventDefault()
    handlePasteText(text)
    if (!pendingPasteText.value) term.focus()
  }
}

function handleWindowFocus() {
  if (!props.active || !term || pendingPasteText.value !== null) return
  const active = document.activeElement as HTMLElement | null
  const isOtherEditable =
    active && active !== term.textarea && active.closest('input, textarea, select, [contenteditable="true"]')
  if (!isOtherEditable && !document.querySelector('.modal-backdrop')) {
    term.focus()
  }
}

onMounted(async () => {
  if (!containerRef.value) return
  term = new Terminal({
    cursorBlink: appearance.cursorBlink,
    cursorStyle: appearance.cursorStyle,
    scrollback: 10000,
    scrollSensitivity: 1.5,
    fastScrollSensitivity: 5,
    smoothScrollDuration: 0,
    rightClickSelectsWord: false,
    macOptionIsMeta: true,
    fontSize: appearance.fontSize,
    lineHeight: 1.25,
    fontFamily: appearance.fontFamily,
    theme: { ...toRaw(resolvedTermTheme.value.terminal) },
  })

  fitAddon = new FitAddon()
  term.loadAddon(fitAddon)
  searchAddon = new SearchAddon()
  term.loadAddon(searchAddon)
  term.loadAddon(
    new WebLinksAddon((_event, uri) => {
      if (/^https?:\/\//i.test(uri)) {
        window.open(uri, '_blank', 'noopener,noreferrer')
      }
    })
  )
  term.open(containerRef.value)

  // macOS WKWebView has known WebGL mouse-drag / stuck-selection bugs on Retina & empty rows.
  // Keep WebGL acceleration on Chromium-based WebView2 (Windows); use crisp DOM renderer on WKWebView.
  const isWKWebView =
    /AppleWebKit/.test(navigator.userAgent) && !/Chrome|Chromium/.test(navigator.userAgent)
  if (!isWKWebView) {
    try {
      webglAddon = new WebglAddon()
      term.loadAddon(webglAddon)
    } catch {
      webglAddon = null
    }
  }

  term.attachCustomKeyEventHandler((ev) => {
    if (ev.type !== 'keydown') return true
    const key = ev.key.toLowerCase()
    if (reconnectPending && !isConnecting) {
      // Allow copying selected text without triggering reconnect
      const isCopy = (ev.metaKey || (ev.ctrlKey && ev.shiftKey)) && key === 'c'
      const isModifierOnly = ['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'].includes(ev.key)
      if (isCopy || isModifierOnly) return true
      ev.preventDefault()
      connect()
      return false
    }
    // Ctrl+Shift+Z retracts an immediately-preceding single-line paste (does not interfere with Ctrl+Z or ESC)
    if (
      ev.ctrlKey &&
      ev.shiftKey &&
      !ev.altKey &&
      !ev.metaKey &&
      key === 'z' &&
      lastUndoablePaste &&
      Date.now() - lastUndoablePaste.at < UNDO_PASTE_WINDOW_MS &&
      sessionId
    ) {
      ev.preventDefault()
      const count = lastUndoablePaste.count
      lastUndoablePaste = null
      isPastingNow = true
      try {
        api.sshWrite(sessionId, encoder.encode('\x7f'.repeat(count))).catch(() => {})
      } finally {
        isPastingNow = false
      }
      return false
    }
    // Let WebView2/Chromium handle Ctrl+V, Ctrl+Shift+V, Shift+Insert, and Windows Win+V
    // (which injects a synthetic Ctrl+V) via the native `paste` event instead of letting
    // xterm.js emit ^V (\x16) and call preventDefault().
    const isPasteKey =
      (ev.ctrlKey && !ev.altKey && !ev.metaKey && key === 'v') ||
      (ev.shiftKey && !ev.ctrlKey && !ev.altKey && !ev.metaKey && ev.key === 'Insert')
    if (isPasteKey) {
      return false
    }
    if ((ev.metaKey || ev.ctrlKey) && !ev.altKey && !ev.shiftKey && key === 'f') {
      ev.preventDefault()
      openSearch()
      return false
    }
    return true
  })

  term.onData((data) => {
    if (!isPastingNow && lastUndoablePaste) {
      lastUndoablePaste = null
    }
    if (sessionId) {
      api.sshWrite(sessionId, encoder.encode(data)).catch(() => {})
    } else if (reconnectPending && !isConnecting) {
      connect()
    }
  })

  containerRef.value.addEventListener('mouseup', handlePointerUp)
  containerRef.value.addEventListener('mousedown', handlePointerDown, { capture: true })
  containerRef.value.addEventListener('mousemove', handleMouseMove, { passive: false })
  containerRef.value.addEventListener('wheel', handleWheel, { passive: true })
  containerRef.value.addEventListener('paste', handleContainerPaste, { capture: true })
  window.addEventListener('paste', handleWindowPaste)
  window.addEventListener('focus', handleWindowFocus)

  unlistenClosed = await listen<{ sessionId: string }>('ssh:session-closed', (event) => {
    if (sessionId && event.payload.sessionId === sessionId) {
      sessionId = null
      lastUndoablePaste = null
      pendingPasteText.value = null
      if (!intentionalDisconnect) {
        reconnectPending = true
        term?.writeln(`\r\n\x1b[33m[sshys] ${t('terminal.disconnected')}\x1b[0m`)
        emit('status', { status: 'closed', sessionId: null })
        term?.focus()
      }
    }
  })

  try {
    unlistenDragDrop = await getCurrentWindow().onDragDropEvent((event) => {
      if (!props.active || !sessionId) return
      if (event.payload.type === 'drop' && event.payload.paths.length > 0) {
        const joined = event.payload.paths.map(shellEscape).join(' ') + ' '
        api.sshWrite(sessionId, encoder.encode(joined)).catch(() => {})
        emit('notify', t('terminal.droppedPaths', { count: event.payload.paths.length }), 'info')
        term?.focus()
      }
    })
  } catch {
    // ignore on non-desktop webviews
  }

  resizeObserver = new ResizeObserver(() => handleResize())
  resizeObserver.observe(containerRef.value)

  if (props.tab.lazyConnect && !props.active) {
    reconnectPending = true
    const safeTitle = stripTerminalControl(props.tab.title)
    const safeSub = stripTerminalControl(props.tab.subtitle)
    term.writeln(`\x1b[36m[sshys]\x1b[0m ${t('terminal.restoredStandby', { title: safeTitle, subtitle: safeSub })}`)
    emit('status', { status: 'closed', sessionId: null })
  } else {
    emit('status', { lazyConnect: false })
    connect()
  }
})

watch(
  () => [
    resolvedTermTheme.value,
    appearance.fontSize,
    appearance.fontFamily,
    appearance.cursorStyle,
    appearance.cursorBlink,
  ] as const,
  ([theme, fontSize, fontFamily, cursorStyle, cursorBlink]) => {
    if (!term) return
    // Pass a plain object (strip Vue Proxy) and rebuild WebGL atlas so existing lines recolor immediately.
    term.options.theme = { ...toRaw(theme.terminal) }
    term.options.fontSize = fontSize
    term.options.fontFamily = fontFamily
    term.options.cursorStyle = cursorStyle
    term.options.cursorBlink = cursorBlink
    webglAddon?.clearTextureAtlas()
    term.clearTextureAtlas()
    term.refresh(0, Math.max(0, term.rows - 1))
    if (props.active) {
      requestAnimationFrame(() => handleResize())
    }
  }
)

watch(
  () => props.active,
  (isActive) => {
    if (isActive) {
      if (props.tab.lazyConnect && !sessionId && !isConnecting) {
        emit('status', { lazyConnect: false })
        requestAnimationFrame(() => {
          connect()
        })
        return
      }
      requestAnimationFrame(() => {
        handleResize()
        term?.focus()
      })
    }
  }
)

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  unlistenClosed?.()
  unlistenClosed = null
  unlistenDragDrop?.()
  unlistenDragDrop = null
  containerRef.value?.removeEventListener('mouseup', handlePointerUp)
  containerRef.value?.removeEventListener('mousedown', handlePointerDown, { capture: true })
  containerRef.value?.removeEventListener('mousemove', handleMouseMove)
  containerRef.value?.removeEventListener('wheel', handleWheel)
  containerRef.value?.removeEventListener('paste', handleContainerPaste, { capture: true })
  window.removeEventListener('paste', handleWindowPaste)
  window.removeEventListener('focus', handleWindowFocus)
  lastUndoablePaste = null
  pendingPasteText.value = null
  if (sessionId) {
    intentionalDisconnect = true
    api.sshDisconnect(sessionId).catch(() => {})
    sessionId = null
  }
  term?.dispose()
  webglAddon = null
  term = null
})
</script>

<template>
  <div
    class="term-wrap"
    :class="{ hidden: !active }"
    :style="{ background: resolvedTermTheme.terminal.background }"
  >
    <div class="term-toolbar">
      <div class="term-info mono">
        <span class="t-dot" :class="`t-${tab.status}`"></span>
        <span>{{ tab.subtitle }}</span>
      </div>
      <div class="term-controls">
        <label class="theme-picker" :title="t('terminal.themePickerTitle')">
          <Palette :size="12" />
          <select v-model="tabThemeOverride" class="mini-select" @change="onThemeChange">
            <option value="follow-ui">{{ t('common.followGlobal') }}</option>
            <option v-for="th in THEMES" :key="th.id" :value="th.id">
              {{ th.name }}
            </option>
          </select>
        </label>
        <div class="font-stepper" :title="t('terminal.fontSizeTitle')">
          <button class="mini-btn" @click="stepFontSize(-0.5)"><Minus :size="11" /></button>
          <span class="mono fsize">{{ appearance.fontSize }}</span>
          <button class="mini-btn" @click="stepFontSize(0.5)"><Plus :size="11" /></button>
        </div>
        <button class="mini-btn" :title="t('terminal.search')" @click="openSearch">
          <Search :size="12" />
        </button>
        <button
          class="mini-btn"
          :class="{ 'rec-active': isRecording }"
          :title="isRecording ? t('terminal.recordStop') : t('terminal.recordStart')"
          @click="toggleRecording"
        >
          <Square v-if="isRecording" :size="11" />
          <CircleDot v-else :size="12" />
        </button>
        <button class="mini-btn" :title="t('terminal.reconnect')" @click="connect">
          <RotateCw :size="12" />
        </button>
      </div>
    </div>

    <div v-if="showSearch" class="term-search-bar">
      <Search :size="13" class="search-icon" />
      <input
        ref="searchInputRef"
        v-model="searchQuery"
        class="term-search-input mono"
        :placeholder="t('terminal.searchPlaceholder')"
        @keydown.enter.exact.prevent="findNext"
        @keydown.shift.enter.prevent="findPrev"
        @keydown.esc.prevent="closeSearch"
      />
      <button
        class="mini-btn case-btn"
        :class="{ active: searchCaseSensitive }"
        :title="t('terminal.searchCase')"
        @click="searchCaseSensitive = !searchCaseSensitive"
      >
        Aa
      </button>
      <button class="mini-btn" :title="t('terminal.searchPrev')" @click="findPrev">
        <ChevronUp :size="13" />
      </button>
      <button class="mini-btn" :title="t('terminal.searchNext')" @click="findNext">
        <ChevronDown :size="13" />
      </button>
      <button class="mini-btn" :title="t('common.close')" @click="closeSearch">
        <X :size="13" />
      </button>
    </div>

    <div v-if="tab.status === 'error'" class="term-banner">
      <span>{{ t('terminal.bannerError', { error: tab.error ?? '' }) }}</span>
      <button class="btn btn-primary" @click="connect">
        <RotateCw :size="13" /> {{ t('terminal.reconnect') }}
      </button>
    </div>
    <div ref="containerRef" class="term-host"></div>

    <div v-if="pendingPasteText !== null" class="paste-confirm-bar">
      <div class="paste-confirm-head">
        <strong>{{ t('terminal.pasteConfirmTitle', { lines: pendingPasteLineCount, chars: pendingPasteCharCount }) }}</strong>
        <span class="paste-warn">{{ t('terminal.pasteConfirmWarn') }}</span>
      </div>
      <textarea
        ref="pastePreviewRef"
        v-model="pendingPasteText"
        class="paste-preview-input mono"
        rows="4"
        spellcheck="false"
        @keydown.esc.prevent.stop="cancelPendingPaste"
        @keydown.ctrl.enter.prevent.stop="confirmPendingPaste"
        @keydown.meta.enter.prevent.stop="confirmPendingPaste"
      ></textarea>
      <div class="paste-confirm-foot">
        <span class="hint">{{ t('terminal.pasteConfirmHint') }}</span>
        <div class="paste-confirm-actions">
          <button class="btn" @click="cancelPendingPaste">{{ t('terminal.pasteCancel') }}</button>
          <button class="btn btn-primary" @click="confirmPendingPaste">{{ t('terminal.pasteConfirm') }}</button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.term-wrap {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--bg-app);
  user-select: none;
  -webkit-user-select: none;
  overscroll-behavior: contain;
}

.term-wrap.hidden {
  display: none;
}

.term-toolbar {
  height: 30px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 10px;
  background: var(--bg-bar);
  border-bottom: 1px solid var(--border);
  font-size: 11.5px;
  color: var(--text-muted);
}

.term-info {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.t-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
}
.t-connecting { background: var(--warn); }
.t-connected { background: var(--accent); }
.t-error, .t-closed { background: var(--danger); }

.term-controls {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.theme-picker {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--text-secondary);
}

.mini-select {
  padding: 2px 6px;
  font-size: 11.5px;
  border-radius: 5px;
  background: var(--bg-surface);
  color: var(--text-primary);
  border: 1px solid var(--border);
}

.font-stepper {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 1px 4px;
  border-radius: 5px;
  background: var(--bg-surface);
  border: 1px solid var(--border);
}

.fsize {
  font-size: 11px;
  min-width: 26px;
  text-align: center;
  color: var(--text-secondary);
}

.mini-btn {
  padding: 3px 4px;
  border-radius: 4px;
  display: inline-flex;
  align-items: center;
  color: var(--text-secondary);
}

.mini-btn:hover {
  background: var(--bg-surface-hover);
  color: var(--text-primary);
}

.term-host {
  flex: 1;
  min-height: 0;
  width: 100%;
  padding: 6px 8px;
  overflow: hidden;
  user-select: none;
  -webkit-user-select: none;
  overscroll-behavior: contain;
}

.term-host :deep(.xterm),
.term-host :deep(.xterm-viewport),
.term-host :deep(.xterm-screen) {
  user-select: none;
  -webkit-user-select: none;
  overscroll-behavior: contain;
}

.term-host :deep(.xterm-helper-textarea) {
  user-select: text;
  -webkit-user-select: text;
}

.term-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin: 8px 8px 0;
  padding: 8px 12px;
  border-radius: 6px;
  background: var(--danger-soft);
  border: 1px solid rgba(248, 113, 113, 0.35);
  color: var(--danger);
  font-size: 12px;
}

.paste-confirm-bar {
  position: absolute;
  left: 12px;
  right: 12px;
  bottom: 12px;
  z-index: 30;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-sidebar);
  border: 1px solid var(--border-strong);
  box-shadow: 0 14px 36px rgba(0, 0, 0, 0.5);
}

.paste-confirm-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
  color: var(--text-primary);
}

.paste-warn {
  font-size: 11.5px;
  color: var(--warn);
}

.paste-preview-input {
  width: 100%;
  resize: vertical;
  max-height: 180px;
  min-height: 64px;
  font-size: 12px;
  line-height: 1.45;
  background: var(--bg-input);
  color: var(--text-primary);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 7px 9px;
}

.paste-confirm-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.paste-confirm-actions {
  display: flex;
  gap: 8px;
}

.rec-active {
  color: var(--danger);
}

.term-search-bar {
  position: absolute;
  top: 38px;
  right: 12px;
  z-index: 25;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 5px 7px;
  border-radius: 7px;
  background: var(--bg-sidebar);
  border: 1px solid var(--border-strong);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
}

.search-icon {
  color: var(--text-muted);
  margin-left: 2px;
}

.term-search-input {
  width: 200px;
  padding: 3px 6px;
  font-size: 12px;
  border: 1px solid var(--border);
  border-radius: 5px;
  background: var(--bg-input);
}

.case-btn {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 5px;
}

.case-btn.active {
  background: var(--accent-soft);
  color: var(--accent);
}
</style>
