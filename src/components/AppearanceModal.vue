<script setup lang="ts">
import { computed } from 'vue'
import { Check, Languages, Palette, RotateCcw, X } from 'lucide-vue-next'
import { locale, LOCALE_OPTIONS, t, type MessageKey } from '@/i18n'
import {
  appearance,
  FONT_PRESETS,
  resetAppearance,
  THEMES,
  type CursorStyle,
  type ThemeId,
} from '@/theme/themes'

defineProps<{ visible: boolean }>()
const emit = defineEmits<{ close: [] }>()

const THEME_DESC_KEYS: Record<ThemeId, MessageKey> = {
  midnight: 'theme.desc.midnight',
  'tokyo-night': 'theme.desc.tokyo-night',
  'catppuccin-mocha': 'theme.desc.catppuccin-mocha',
  dracula: 'theme.desc.dracula',
  nord: 'theme.desc.nord',
  'gruvbox-dark': 'theme.desc.gruvbox-dark',
  monokai: 'theme.desc.monokai',
  'solarized-dark': 'theme.desc.solarized-dark',
  'one-light': 'theme.desc.one-light',
}

const cursorOptions = computed<{ label: string; value: CursorStyle }[]>(() => [
  { label: t('appearance.cursorBlock'), value: 'block' },
  { label: t('appearance.cursorBar'), value: 'bar' },
  { label: t('appearance.cursorUnderline'), value: 'underline' },
])
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="emit('close')">
    <div class="modal-card wide">
      <div class="modal-header">
        <div style="display: flex; align-items: center; gap: 8px">
          <Palette :size="16" style="color: var(--accent)" />
          <h3>{{ t('appearance.title') }}</h3>
        </div>
        <button class="btn-icon" :title="t('common.close')" @click="emit('close')"><X :size="16" /></button>
      </div>

      <div class="modal-body">
        <div class="lang-row">
          <label class="sec-label lang-label">
            <Languages :size="14" style="color: var(--accent)" />
            <span>{{ t('lang.label') }}</span>
          </label>
          <select v-model="locale" class="lang-select">
            <option v-for="opt in LOCALE_OPTIONS" :key="opt.value" :value="opt.value">
              {{ opt.label }}
            </option>
          </select>
        </div>

        <div class="divider"></div>

        <div class="section-head">
          <label class="sec-label">{{ t('appearance.paletteLabel') }}</label>
          <label class="sys-toggle">
            <input v-model="appearance.followSystem" type="checkbox" />
            <span>{{ t('appearance.followSystem') }}</span>
          </label>
        </div>

        <div class="theme-grid">
          <button
            v-for="th in THEMES"
            :key="th.id"
            class="theme-card"
            :class="{ selected: appearance.themeId === th.id }"
            @click="appearance.themeId = th.id"
          >
            <div class="preview" :style="{ background: th.terminal.background, borderColor: th.ui.borderStrong }">
              <div class="prev-bar" :style="{ background: th.ui.bgSidebar }">
                <span class="pdot" :style="{ background: th.terminal.red }"></span>
                <span class="pdot" :style="{ background: th.terminal.yellow }"></span>
                <span class="pdot" :style="{ background: th.terminal.green }"></span>
              </div>
              <div class="prev-code mono">
                <div>
                  <span :style="{ color: th.terminal.green }">$</span>
                  <span :style="{ color: th.terminal.foreground }"> ssh prod-01</span>
                </div>
                <div>
                  <span :style="{ color: th.terminal.blue }">INFO</span>
                  <span :style="{ color: th.terminal.cyan }"> connected</span>
                  <span :style="{ color: th.terminal.yellow }"> 12ms</span>
                </div>
              </div>
            </div>
            <div class="t-meta">
              <div>
                <div class="t-name">
                  {{ th.name }}
                  <span class="mode-tag">{{ th.mode === 'light' ? t('common.light') : t('common.dark') }}</span>
                </div>
                <div class="t-desc">{{ t(THEME_DESC_KEYS[th.id]) }}</div>
              </div>
              <Check v-if="appearance.themeId === th.id" :size="15" style="color: var(--accent)" />
            </div>
          </button>
        </div>

        <div class="divider"></div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('appearance.terminalThemeLabel') }}</label>
            <select v-model="appearance.terminalThemeId">
              <option value="follow-ui">{{ t('common.followUiTheme') }}</option>
              <option v-for="th in THEMES" :key="th.id" :value="th.id">
                {{ th.name }} ({{ th.mode === 'light' ? t('common.light') : t('common.dark') }})
              </option>
            </select>
          </div>
          <div class="field">
            <label>{{ t('appearance.fontFamilyLabel') }}</label>
            <select v-model="appearance.fontFamily">
              <option v-for="f in FONT_PRESETS" :key="f.label" :value="f.value">
                {{ f.label }}
              </option>
            </select>
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>{{ t('appearance.fontSizeLabel', { size: appearance.fontSize }) }}</label>
            <input
              v-model.number="appearance.fontSize"
              type="range"
              min="11"
              max="20"
              step="0.5"
              class="slider"
            />
          </div>
          <div class="field">
            <label>{{ t('appearance.cursorStyleLabel') }}</label>
            <select v-model="appearance.cursorStyle">
              <option v-for="c in cursorOptions" :key="c.value" :value="c.value">
                {{ c.label }}
              </option>
            </select>
          </div>
        </div>

        <label class="sys-toggle">
          <input v-model="appearance.cursorBlink" type="checkbox" />
          <span>{{ t('appearance.cursorBlink') }}</span>
        </label>

        <label class="sys-toggle">
          <input v-model="appearance.closeToTray" type="checkbox" />
          <span>{{ t('appearance.closeToTray') }}</span>
        </label>

        <label class="sys-toggle">
          <input v-model="appearance.confirmMultilinePaste" type="checkbox" />
          <span>{{ t('appearance.confirmMultilinePaste') }}</span>
        </label>
      </div>

      <div class="modal-footer">
        <button class="btn" @click="resetAppearance">
          <RotateCcw :size="13" /> {{ t('appearance.resetDefault') }}
        </button>
        <button class="btn btn-primary" @click="emit('close')">{{ t('common.done') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.modal-card.wide {
  width: 640px;
}

.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.lang-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.lang-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.lang-select {
  min-width: 150px;
}

.sec-label {
  font-size: 12px;
  color: var(--text-secondary);
  font-weight: 500;
}

.sys-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-secondary);
  cursor: pointer;
}

.theme-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 10px;
}

@media (max-width: 600px) {
  .theme-grid {
    grid-template-columns: repeat(2, 1fr);
  }
}

.theme-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px;
  border-radius: 9px;
  border: 1.5px solid var(--border);
  background: var(--bg-surface);
  text-align: left;
  transition: border-color 0.15s, transform 0.12s;
}

.theme-card:hover {
  border-color: var(--border-strong);
  transform: translateY(-1px);
}

.theme-card.selected {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px var(--accent-soft);
}

.preview {
  border-radius: 6px;
  overflow: hidden;
  border: 1px solid;
}

.prev-bar {
  display: flex;
  gap: 4px;
  padding: 5px 7px;
}

.pdot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.prev-code {
  padding: 8px 9px 10px;
  font-size: 10.5px;
  line-height: 1.45;
  white-space: nowrap;
}

.t-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.t-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-primary);
  display: flex;
  align-items: center;
  gap: 5px;
}

.mode-tag {
  font-size: 10px;
  font-weight: 500;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--bg-surface-hover);
  color: var(--text-muted);
}

.t-desc {
  font-size: 11px;
  color: var(--text-muted);
  margin-top: 2px;
}

.divider {
  height: 1px;
  background: var(--border);
  margin: 4px 0;
}

.slider {
  padding: 6px 0;
  accent-color: var(--accent);
}
</style>
