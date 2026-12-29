import { computed, reactive, ref, watch } from 'vue'
import type { ITheme } from '@xterm/xterm'

export type ThemeId =
  | 'midnight'
  | 'tokyo-night'
  | 'catppuccin-mocha'
  | 'dracula'
  | 'nord'
  | 'gruvbox-dark'
  | 'monokai'
  | 'solarized-dark'
  | 'one-light'

export type TerminalThemeChoice = 'follow-ui' | ThemeId

export type CursorStyle = 'block' | 'bar' | 'underline'

export interface AppTheme {
  id: ThemeId
  name: string
  mode: 'dark' | 'light'
  description: string
  ui: {
    bgApp: string
    bgSidebar: string
    bgBar: string
    bgSurface: string
    bgSurfaceHover: string
    bgInput: string
    border: string
    borderStrong: string
    textPrimary: string
    textSecondary: string
    textMuted: string
    accent: string
    accentFg: string
    accentSoft: string
    accentBlue: string
    accentBlueSoft: string
    warn: string
    danger: string
    dangerSoft: string
    scrollThumb: string
  }
  terminal: ITheme
}

export const THEMES: AppTheme[] = [
  {
    id: 'midnight',
    name: 'Midnight',
    mode: 'dark',
    description: '深石板底 + 翡翠绿（默认）',
    ui: {
      bgApp: '#0c0f16',
      bgSidebar: '#111621',
      bgBar: '#0e131d',
      bgSurface: '#161c2a',
      bgSurfaceHover: '#1e2638',
      bgInput: '#0e131d',
      border: '#222b3e',
      borderStrong: '#32405c',
      textPrimary: '#e8edf7',
      textSecondary: '#98a4be',
      textMuted: '#65718c',
      accent: '#34d399',
      accentFg: '#062118',
      accentSoft: 'rgba(52, 211, 153, 0.14)',
      accentBlue: '#60a5fa',
      accentBlueSoft: 'rgba(96, 165, 250, 0.14)',
      warn: '#f59e0b',
      danger: '#f87171',
      dangerSoft: 'rgba(248, 113, 113, 0.14)',
      scrollThumb: '#273248',
    },
    terminal: {
      background: '#0c0f16',
      foreground: '#e8edf7',
      cursor: '#34d399',
      selectionBackground: 'rgba(52, 211, 153, 0.25)',
      black: '#1a2232',
      red: '#f87171',
      green: '#34d399',
      yellow: '#fbbf24',
      blue: '#60a5fa',
      magenta: '#c084fc',
      cyan: '#22d3ee',
      white: '#e2e8f0',
      brightBlack: '#4b5875',
      brightRed: '#fca5a5',
      brightGreen: '#6ee7b7',
      brightYellow: '#fde68a',
      brightBlue: '#93c5fd',
      brightMagenta: '#d8b4fe',
      brightCyan: '#67e8f9',
      brightWhite: '#ffffff',
    },
  },
  {
    id: 'tokyo-night',
    name: 'Tokyo Night',
    mode: 'dark',
    description: '东京夜景蓝紫配色',
    ui: {
      bgApp: '#1a1b26',
      bgSidebar: '#16161e',
      bgBar: '#13131a',
      bgSurface: '#24283b',
      bgSurfaceHover: '#2c3148',
      bgInput: '#15161e',
      border: '#292e42',
      borderStrong: '#3b4261',
      textPrimary: '#c0caf5',
      textSecondary: '#9aa5ce',
      textMuted: '#6b7599',
      accent: '#7aa2f7',
      accentFg: '#0f1423',
      accentSoft: 'rgba(122, 162, 247, 0.16)',
      accentBlue: '#7dcfff',
      accentBlueSoft: 'rgba(125, 207, 255, 0.14)',
      warn: '#e0af68',
      danger: '#f7768e',
      dangerSoft: 'rgba(247, 118, 142, 0.15)',
      scrollThumb: '#3b4261',
    },
    terminal: {
      background: '#1a1b26',
      foreground: '#c0caf5',
      cursor: '#c0caf5',
      selectionBackground: 'rgba(122, 162, 247, 0.28)',
      black: '#15161e',
      red: '#f7768e',
      green: '#9ece6a',
      yellow: '#e0af68',
      blue: '#7aa2f7',
      magenta: '#bb9af7',
      cyan: '#7dcfff',
      white: '#a9b1d6',
      brightBlack: '#414868',
      brightRed: '#f7768e',
      brightGreen: '#9ece6a',
      brightYellow: '#e0af68',
      brightBlue: '#7aa2f7',
      brightMagenta: '#bb9af7',
      brightCyan: '#7dcfff',
      brightWhite: '#c0caf5',
    },
  },
  {
    id: 'catppuccin-mocha',
    name: 'Catppuccin Mocha',
    mode: 'dark',
    description: '柔和温暖的莫卡暗色',
    ui: {
      bgApp: '#1e1e2e',
      bgSidebar: '#181825',
      bgBar: '#11111b',
      bgSurface: '#27273a',
      bgSurfaceHover: '#313244',
      bgInput: '#14141f',
      border: '#313244',
      borderStrong: '#45475a',
      textPrimary: '#cdd6f4',
      textSecondary: '#a6adc8',
      textMuted: '#6c7086',
      accent: '#cba6f7',
      accentFg: '#161124',
      accentSoft: 'rgba(203, 166, 247, 0.16)',
      accentBlue: '#89b4fa',
      accentBlueSoft: 'rgba(137, 180, 250, 0.15)',
      warn: '#f9e2af',
      danger: '#f38ba8',
      dangerSoft: 'rgba(243, 139, 168, 0.15)',
      scrollThumb: '#45475a',
    },
    terminal: {
      background: '#1e1e2e',
      foreground: '#cdd6f4',
      cursor: '#f5e0dc',
      selectionBackground: 'rgba(203, 166, 247, 0.25)',
      black: '#45475a',
      red: '#f38ba8',
      green: '#a6e3a1',
      yellow: '#f9e2af',
      blue: '#89b4fa',
      magenta: '#f5c2e7',
      cyan: '#94e2d5',
      white: '#bac2de',
      brightBlack: '#585b70',
      brightRed: '#f38ba8',
      brightGreen: '#a6e3a1',
      brightYellow: '#f9e2af',
      brightBlue: '#89b4fa',
      brightMagenta: '#f5c2e7',
      brightCyan: '#94e2d5',
      brightWhite: '#a6adc8',
    },
  },
  {
    id: 'dracula',
    name: 'Dracula',
    mode: 'dark',
    description: '经典高对比紫粉荧光',
    ui: {
      bgApp: '#21222c',
      bgSidebar: '#1b1c25',
      bgBar: '#171820',
      bgSurface: '#282a36',
      bgSurfaceHover: '#343746',
      bgInput: '#191a21',
      border: '#343746',
      borderStrong: '#44475a',
      textPrimary: '#f8f8f2',
      textSecondary: '#b6bbd4',
      textMuted: '#6f7796',
      accent: '#50fa7b',
      accentFg: '#0e2414',
      accentSoft: 'rgba(80, 250, 123, 0.14)',
      accentBlue: '#8be9fd',
      accentBlueSoft: 'rgba(139, 233, 253, 0.14)',
      warn: '#f1fa8c',
      danger: '#ff5555',
      dangerSoft: 'rgba(255, 85, 85, 0.15)',
      scrollThumb: '#44475a',
    },
    terminal: {
      background: '#21222c',
      foreground: '#f8f8f2',
      cursor: '#ff79c6',
      selectionBackground: 'rgba(189, 147, 249, 0.3)',
      black: '#21222c',
      red: '#ff5555',
      green: '#50fa7b',
      yellow: '#f1fa8c',
      blue: '#bd93f9',
      magenta: '#ff79c6',
      cyan: '#8be9fd',
      white: '#f8f8f2',
      brightBlack: '#6272a4',
      brightRed: '#ff6e6e',
      brightGreen: '#69ff94',
      brightYellow: '#ffffa5',
      brightBlue: '#d6acff',
      brightMagenta: '#ff92df',
      brightCyan: '#a4ffff',
      brightWhite: '#ffffff',
    },
  },
  {
    id: 'nord',
    name: 'Nord',
    mode: 'dark',
    description: '北欧冷冽冰川蓝灰',
    ui: {
      bgApp: '#242933',
      bgSidebar: '#1f242e',
      bgBar: '#1b2029',
      bgSurface: '#2e3440',
      bgSurfaceHover: '#3b4252',
      bgInput: '#1d222b',
      border: '#3b4252',
      borderStrong: '#4c566a',
      textPrimary: '#eceff4',
      textSecondary: '#c4cbd9',
      textMuted: '#7f8a9f',
      accent: '#88c0d0',
      accentFg: '#142026',
      accentSoft: 'rgba(136, 192, 208, 0.16)',
      accentBlue: '#81a1c1',
      accentBlueSoft: 'rgba(129, 161, 193, 0.16)',
      warn: '#ebcb8b',
      danger: '#bf616a',
      dangerSoft: 'rgba(191, 97, 106, 0.18)',
      scrollThumb: '#4c566a',
    },
    terminal: {
      background: '#242933',
      foreground: '#d8dee9',
      cursor: '#88c0d0',
      selectionBackground: 'rgba(136, 192, 208, 0.25)',
      black: '#3b4252',
      red: '#bf616a',
      green: '#a3be8c',
      yellow: '#ebcb8b',
      blue: '#81a1c1',
      magenta: '#b48ead',
      cyan: '#88c0d0',
      white: '#e5e9f0',
      brightBlack: '#4c566a',
      brightRed: '#bf616a',
      brightGreen: '#a3be8c',
      brightYellow: '#ebcb8b',
      brightBlue: '#81a1c1',
      brightMagenta: '#b48ead',
      brightCyan: '#8fbcbb',
      brightWhite: '#eceff4',
    },
  },
  {
    id: 'gruvbox-dark',
    name: 'Gruvbox Dark',
    mode: 'dark',
    description: '复古暖棕护眼配色',
    ui: {
      bgApp: '#282828',
      bgSidebar: '#1d2021',
      bgBar: '#1a1c1d',
      bgSurface: '#32302f',
      bgSurfaceHover: '#3c3836',
      bgInput: '#1d2021',
      border: '#3c3836',
      borderStrong: '#504945',
      textPrimary: '#ebdbb2',
      textSecondary: '#bdae93',
      textMuted: '#928374',
      accent: '#b8bb26',
      accentFg: '#1d2021',
      accentSoft: 'rgba(184, 187, 38, 0.16)',
      accentBlue: '#83a598',
      accentBlueSoft: 'rgba(131, 165, 152, 0.16)',
      warn: '#fabd2f',
      danger: '#fb4934',
      dangerSoft: 'rgba(251, 73, 52, 0.16)',
      scrollThumb: '#504945',
    },
    terminal: {
      background: '#282828',
      foreground: '#ebdbb2',
      cursor: '#fabd2f',
      selectionBackground: 'rgba(184, 187, 38, 0.25)',
      black: '#282828',
      red: '#cc241d',
      green: '#98971a',
      yellow: '#d79921',
      blue: '#458588',
      magenta: '#b16286',
      cyan: '#689d6a',
      white: '#a89984',
      brightBlack: '#928374',
      brightRed: '#fb4934',
      brightGreen: '#b8bb26',
      brightYellow: '#fabd2f',
      brightBlue: '#83a598',
      brightMagenta: '#d3869b',
      brightCyan: '#8ec07c',
      brightWhite: '#ebdbb2',
    },
  },
  {
    id: 'monokai',
    name: 'Monokai',
    mode: 'dark',
    description: '经典高饱和代码高亮',
    ui: {
      bgApp: '#272822',
      bgSidebar: '#1e1f1c',
      bgBar: '#181915',
      bgSurface: '#2f3029',
      bgSurfaceHover: '#3e3d32',
      bgInput: '#1e1f1c',
      border: '#3e3d32',
      borderStrong: '#525144',
      textPrimary: '#f8f8f2',
      textSecondary: '#c4c4b5',
      textMuted: '#888777',
      accent: '#a6e22e',
      accentFg: '#1e1f1c',
      accentSoft: 'rgba(166, 226, 46, 0.16)',
      accentBlue: '#66d9ef',
      accentBlueSoft: 'rgba(102, 217, 239, 0.15)',
      warn: '#e6db74',
      danger: '#f92672',
      dangerSoft: 'rgba(249, 38, 114, 0.16)',
      scrollThumb: '#525144',
    },
    terminal: {
      background: '#272822',
      foreground: '#f8f8f2',
      cursor: '#f8f8f0',
      selectionBackground: 'rgba(166, 226, 46, 0.24)',
      black: '#272822',
      red: '#f92672',
      green: '#a6e22e',
      yellow: '#f4bf75',
      blue: '#66d9ef',
      magenta: '#ae81ff',
      cyan: '#a1efe4',
      white: '#f8f8f2',
      brightBlack: '#75715e',
      brightRed: '#f92672',
      brightGreen: '#a6e22e',
      brightYellow: '#e6db74',
      brightBlue: '#66d9ef',
      brightMagenta: '#ae81ff',
      brightCyan: '#a1efe4',
      brightWhite: '#f9f8f5',
    },
  },
  {
    id: 'solarized-dark',
    name: 'Solarized Dark',
    mode: 'dark',
    description: '低对比深青蓝经典配色',
    ui: {
      bgApp: '#002b36',
      bgSidebar: '#00212b',
      bgBar: '#001a22',
      bgSurface: '#073642',
      bgSurfaceHover: '#0c4352',
      bgInput: '#00212b',
      border: '#0d404d',
      borderStrong: '#1c5a6b',
      textPrimary: '#eee8d5',
      textSecondary: '#93a1a1',
      textMuted: '#657b83',
      accent: '#2aa198',
      accentFg: '#002026',
      accentSoft: 'rgba(42, 161, 152, 0.18)',
      accentBlue: '#268bd2',
      accentBlueSoft: 'rgba(38, 139, 210, 0.18)',
      warn: '#b58900',
      danger: '#dc322f',
      dangerSoft: 'rgba(220, 50, 47, 0.18)',
      scrollThumb: '#1c5a6b',
    },
    terminal: {
      background: '#002b36',
      foreground: '#93a1a1',
      cursor: '#93a1a1',
      selectionBackground: 'rgba(42, 161, 152, 0.28)',
      black: '#073642',
      red: '#dc322f',
      green: '#859900',
      yellow: '#b58900',
      blue: '#268bd2',
      magenta: '#d33682',
      cyan: '#2aa198',
      white: '#eee8d5',
      brightBlack: '#586e75',
      brightRed: '#cb4b16',
      brightGreen: '#859900',
      brightYellow: '#b58900',
      brightBlue: '#268bd2',
      brightMagenta: '#6c71c4',
      brightCyan: '#2aa198',
      brightWhite: '#fdf6e3',
    },
  },
  {
    id: 'one-light',
    name: 'One Light',
    mode: 'light',
    description: '清爽明亮的日间浅色',
    ui: {
      bgApp: '#f7f8fa',
      bgSidebar: '#eef0f4',
      bgBar: '#e5e8ee',
      bgSurface: '#ffffff',
      bgSurfaceHover: '#e6eaf2',
      bgInput: '#ffffff',
      border: '#d5dae3',
      borderStrong: '#b8c0cf',
      textPrimary: '#24292f',
      textSecondary: '#4c5563',
      textMuted: '#788294',
      accent: '#0d9488',
      accentFg: '#ffffff',
      accentSoft: 'rgba(13, 148, 136, 0.12)',
      accentBlue: '#2563eb',
      accentBlueSoft: 'rgba(37, 99, 235, 0.10)',
      warn: '#d97706',
      danger: '#dc2626',
      dangerSoft: 'rgba(220, 38, 38, 0.10)',
      scrollThumb: '#c2cad6',
    },
    terminal: {
      background: '#fafafa',
      foreground: '#383a42',
      cursor: '#0d9488',
      selectionBackground: 'rgba(13, 148, 136, 0.2)',
      black: '#383a42',
      red: '#e45649',
      green: '#50a14f',
      yellow: '#c18401',
      blue: '#4078f2',
      magenta: '#a626a4',
      cyan: '#0184bc',
      white: '#fafafa',
      brightBlack: '#696c77',
      brightRed: '#e45649',
      brightGreen: '#50a14f',
      brightYellow: '#c18401',
      brightBlue: '#4078f2',
      brightMagenta: '#a626a4',
      brightCyan: '#0184bc',
      brightWhite: '#ffffff',
    },
  },
]

export const FONT_PRESETS = [
  { label: 'JetBrains Mono', value: '"JetBrains Mono", "SF Mono", Menlo, Consolas, monospace' },
  { label: 'Maple Mono', value: '"Maple Mono", "JetBrains Mono", Menlo, Consolas, monospace' },
  { label: 'SF Mono / Menlo', value: '"SF Mono", Menlo, Monaco, Consolas, monospace' },
  { label: 'Cascadia / Consolas', value: '"Cascadia Code", Consolas, "Courier New", monospace' },
]

export interface AppearanceSettings {
  themeId: ThemeId
  terminalThemeId: TerminalThemeChoice
  followSystem: boolean
  fontSize: number
  fontFamily: string
  cursorStyle: CursorStyle
  cursorBlink: boolean
  closeToTray: boolean
  confirmMultilinePaste: boolean
}

const STORAGE_KEY = 'sshys:appearance'

export const DEFAULT_APPEARANCE: AppearanceSettings = {
  themeId: 'midnight',
  terminalThemeId: 'follow-ui',
  followSystem: false,
  fontSize: 13.5,
  fontFamily: FONT_PRESETS[0].value,
  cursorStyle: 'block',
  cursorBlink: true,
  closeToTray: true,
  confirmMultilinePaste: true,
}

function loadSaved(): AppearanceSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return { ...DEFAULT_APPEARANCE }
    const parsed = JSON.parse(raw) as Partial<AppearanceSettings>
    return { ...DEFAULT_APPEARANCE, ...parsed }
  } catch {
    return { ...DEFAULT_APPEARANCE }
  }
}

export const appearance = reactive<AppearanceSettings>(loadSaved())

const systemPrefersDark = ref(
  typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches
)

if (typeof window !== 'undefined') {
  const mq = window.matchMedia('(prefers-color-scheme: dark)')
  const listener = (e: MediaQueryListEvent) => {
    systemPrefersDark.value = e.matches
  }
  mq.addEventListener?.('change', listener)
}

export const activeTheme = computed<AppTheme>(() => {
  if (appearance.followSystem && !systemPrefersDark.value) {
    return THEMES.find((t) => t.id === 'one-light')!
  }
  return THEMES.find((t) => t.id === appearance.themeId) ?? THEMES[0]
})

export const globalTerminalTheme = computed<AppTheme>(() => {
  if (appearance.terminalThemeId === 'follow-ui') {
    return activeTheme.value
  }
  return THEMES.find((t) => t.id === appearance.terminalThemeId) ?? activeTheme.value
})

export function resolveTerminalTheme(overrideId?: TerminalThemeChoice | null): AppTheme {
  if (!overrideId || overrideId === 'follow-ui') {
    return globalTerminalTheme.value
  }
  return THEMES.find((t) => t.id === overrideId) ?? globalTerminalTheme.value
}

export function stepFontSize(delta: number) {
  const next = Math.min(20, Math.max(11, Math.round((appearance.fontSize + delta) * 2) / 2))
  appearance.fontSize = next
}

export function applyThemeToDom(theme: AppTheme) {
  const root = document.documentElement.style
  root.setProperty('--bg-app', theme.ui.bgApp)
  root.setProperty('--bg-sidebar', theme.ui.bgSidebar)
  root.setProperty('--bg-bar', theme.ui.bgBar)
  root.setProperty('--bg-surface', theme.ui.bgSurface)
  root.setProperty('--bg-surface-hover', theme.ui.bgSurfaceHover)
  root.setProperty('--bg-input', theme.ui.bgInput)
  root.setProperty('--border', theme.ui.border)
  root.setProperty('--border-strong', theme.ui.borderStrong)
  root.setProperty('--text-primary', theme.ui.textPrimary)
  root.setProperty('--text-secondary', theme.ui.textSecondary)
  root.setProperty('--text-muted', theme.ui.textMuted)
  root.setProperty('--accent', theme.ui.accent)
  root.setProperty('--accent-fg', theme.ui.accentFg)
  root.setProperty('--accent-soft', theme.ui.accentSoft)
  root.setProperty('--accent-blue', theme.ui.accentBlue)
  root.setProperty('--accent-blue-soft', theme.ui.accentBlueSoft)
  root.setProperty('--warn', theme.ui.warn)
  root.setProperty('--danger', theme.ui.danger)
  root.setProperty('--danger-soft', theme.ui.dangerSoft)
  root.setProperty('--scroll-thumb', theme.ui.scrollThumb)
  root.colorScheme = theme.mode
  document.documentElement.dataset.themeMode = theme.mode
}

export function resetAppearance() {
  Object.assign(appearance, DEFAULT_APPEARANCE)
}

let initialized = false
export function initAppearance() {
  if (initialized) return
  initialized = true
  applyThemeToDom(activeTheme.value)
  watch(activeTheme, (t) => applyThemeToDom(t))
  watch(
    appearance,
    (val) => {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(val))
      } catch {
        // ignore storage errors
      }
    },
    { deep: true }
  )
}
