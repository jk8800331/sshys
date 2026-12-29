<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, toRaw, watch } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { WebglAddon } from '@xterm/addon-webgl'
import { Minus, Palette, Plus, RotateCw } from 'lucide-vue-next'
import { api } from '@/api/sshys'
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
let webglAddon: WebglAddon | null = null
let resizeObserver: ResizeObserver | null = null
let unlistenClosed: UnlistenFn | null = null
let sessionId: string | null = null
let isConnecting = false
let reconnectPending = false
let intentionalDisconnect = false
const encoder = new TextEncoder()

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
  term.writeln(`\x1b[36m[sshys]\x1b[0m 正在连接 ${safeTitle} (${safeSub})...`)
  emit('status', { status: 'connecting', error: undefined, sessionId: null })

  try {
    const sid = await api.sshConnect(props.tab.hostId, term.cols, term.rows, (chunk) => {
      term?.write(chunk)
    })
    intentionalDisconnect = false
    sessionId = sid
    emit('status', { status: 'connected', sessionId: sid })
    term.focus()
  } catch (err) {
    const message = stripTerminalControl(String(err)).replace(/\r?\n/g, '\r\n')
    reconnectPending = true
    term.writeln(`\r\n\x1b[31m[sshys] 连接失败: ${message}\x1b[0m`)
    term.writeln(`\x1b[33m[sshys] 按任意键重新连接...\x1b[0m`)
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
    if (reconnectPending && !isConnecting) {
      // Allow copying selected text without triggering reconnect
      const isCopy = (ev.metaKey || (ev.ctrlKey && ev.shiftKey)) && ev.key.toLowerCase() === 'c'
      const isModifierOnly = ['Shift', 'Control', 'Alt', 'Meta', 'CapsLock'].includes(ev.key)
      if (isCopy || isModifierOnly) return true
      ev.preventDefault()
      connect()
      return false
    }
    return true
  })

  term.onData((data) => {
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

  unlistenClosed = await listen<{ sessionId: string }>('ssh:session-closed', (event) => {
    if (sessionId && event.payload.sessionId === sessionId) {
      sessionId = null
      if (!intentionalDisconnect) {
        reconnectPending = true
        term?.writeln('\r\n\x1b[33m[sshys] 连接已中断，按任意键重新连接...\x1b[0m')
        emit('status', { status: 'closed', sessionId: null })
        term?.focus()
      }
    }
  })

  resizeObserver = new ResizeObserver(() => handleResize())
  resizeObserver.observe(containerRef.value)

  connect()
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
  containerRef.value?.removeEventListener('mouseup', handlePointerUp)
  containerRef.value?.removeEventListener('mousedown', handlePointerDown, { capture: true })
  containerRef.value?.removeEventListener('mousemove', handleMouseMove)
  containerRef.value?.removeEventListener('wheel', handleWheel)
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
        <label class="theme-picker" title="为当前主机设置并记住专属终端配色">
          <Palette :size="12" />
          <select v-model="tabThemeOverride" class="mini-select" @change="onThemeChange">
            <option value="follow-ui">跟随全局</option>
            <option v-for="t in THEMES" :key="t.id" :value="t.id">
              {{ t.name }}
            </option>
          </select>
        </label>
        <div class="font-stepper" title="调整终端字号">
          <button class="mini-btn" @click="stepFontSize(-0.5)"><Minus :size="11" /></button>
          <span class="mono fsize">{{ appearance.fontSize }}</span>
          <button class="mini-btn" @click="stepFontSize(0.5)"><Plus :size="11" /></button>
        </div>
        <button class="mini-btn" title="重新连接" @click="connect">
          <RotateCw :size="12" />
        </button>
      </div>
    </div>

    <div v-if="tab.status === 'error'" class="term-banner">
      <span>连接失败：{{ tab.error }}</span>
      <button class="btn btn-primary" @click="connect">
        <RotateCw :size="13" /> 重新连接
      </button>
    </div>
    <div ref="containerRef" class="term-host"></div>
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
</style>
