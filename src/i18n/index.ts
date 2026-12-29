import { ref, watch } from 'vue'
import { zhCN, type MessageKey, type Messages } from './messages/zh-CN'
import { enUS } from './messages/en-US'

export type Locale = 'zh-CN' | 'en-US'

export interface LocaleOption {
  value: Locale
  label: string
  shortLabel: string
}

export const LOCALE_OPTIONS: LocaleOption[] = [
  { value: 'zh-CN', label: '简体中文', shortLabel: '中文' },
  { value: 'en-US', label: 'English', shortLabel: 'EN' },
]

/** Canonical default group name stored in the backend vault. */
export const DEFAULT_GROUP_NAME = '默认分组'

const STORAGE_KEY = 'sshys:locale'
const DEFAULT_LOCALE: Locale = 'zh-CN'

const messages: Record<Locale, Messages> = {
  'zh-CN': zhCN,
  'en-US': enUS,
}

function isLocale(value: unknown): value is Locale {
  return value === 'zh-CN' || value === 'en-US'
}

function loadSavedLocale(): Locale {
  try {
    const saved = localStorage.getItem(STORAGE_KEY)
    return isLocale(saved) ? saved : DEFAULT_LOCALE
  } catch {
    return DEFAULT_LOCALE
  }
}

export const locale = ref<Locale>(loadSavedLocale())

export function setLocale(next: Locale) {
  locale.value = next
}

export function toggleLocale() {
  locale.value = locale.value === 'zh-CN' ? 'en-US' : 'zh-CN'
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const dict = messages[locale.value] ?? zhCN
  const template = dict[key] ?? zhCN[key] ?? key
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : match
  )
}

export function displayGroupName(group?: string | null): string {
  const trimmed = group?.trim()
  if (!trimmed || trimmed === DEFAULT_GROUP_NAME) {
    return t('common.defaultGroup')
  }
  return trimmed
}

export function formatDateTime(input: number | string | Date): string {
  return new Date(input).toLocaleString(locale.value)
}

let initialized = false
export function initI18n() {
  if (initialized) return
  initialized = true
  if (typeof document !== 'undefined') {
    document.documentElement.lang = locale.value
  }
  watch(locale, (val) => {
    if (typeof document !== 'undefined') {
      document.documentElement.lang = val
    }
    try {
      localStorage.setItem(STORAGE_KEY, val)
    } catch {
      // ignore storage errors
    }
  })
}

export function useI18n() {
  return {
    locale,
    setLocale,
    toggleLocale,
    t,
    displayGroupName,
    formatDateTime,
    localeOptions: LOCALE_OPTIONS,
  }
}

export type { MessageKey, Messages }
