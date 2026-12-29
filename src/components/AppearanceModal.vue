<script setup lang="ts">
import { Check, Palette, RotateCcw, X } from 'lucide-vue-next'
import {
  appearance,
  FONT_PRESETS,
  resetAppearance,
  THEMES,
  type CursorStyle,
} from '@/theme/themes'

defineProps<{ visible: boolean }>()
const emit = defineEmits<{ close: [] }>()

const cursorOptions: { label: string; value: CursorStyle }[] = [
  { label: '方块 Block', value: 'block' },
  { label: '竖线 Bar', value: 'bar' },
  { label: '下划线 Underline', value: 'underline' },
]
</script>

<template>
  <div v-if="visible" class="modal-backdrop" @click.self="emit('close')">
    <div class="modal-card wide">
      <div class="modal-header">
        <div style="display: flex; align-items: center; gap: 8px">
          <Palette :size="16" style="color: var(--accent)" />
          <h3>外观与主题</h3>
        </div>
        <button class="btn-icon" @click="emit('close')"><X :size="16" /></button>
      </div>

      <div class="modal-body">
        <div class="section-head">
          <label class="sec-label">界面 & 终端配色（实时联动生效）</label>
          <label class="sys-toggle">
            <input v-model="appearance.followSystem" type="checkbox" />
            <span>跟随系统浅色自动切换 One Light</span>
          </label>
        </div>

        <div class="theme-grid">
          <button
            v-for="t in THEMES"
            :key="t.id"
            class="theme-card"
            :class="{ selected: appearance.themeId === t.id }"
            @click="appearance.themeId = t.id"
          >
            <div class="preview" :style="{ background: t.terminal.background, borderColor: t.ui.borderStrong }">
              <div class="prev-bar" :style="{ background: t.ui.bgSidebar }">
                <span class="pdot" :style="{ background: t.terminal.red }"></span>
                <span class="pdot" :style="{ background: t.terminal.yellow }"></span>
                <span class="pdot" :style="{ background: t.terminal.green }"></span>
              </div>
              <div class="prev-code mono">
                <div>
                  <span :style="{ color: t.terminal.green }">$</span>
                  <span :style="{ color: t.terminal.foreground }"> ssh prod-01</span>
                </div>
                <div>
                  <span :style="{ color: t.terminal.blue }">INFO</span>
                  <span :style="{ color: t.terminal.cyan }"> connected</span>
                  <span :style="{ color: t.terminal.yellow }"> 12ms</span>
                </div>
              </div>
            </div>
            <div class="t-meta">
              <div>
                <div class="t-name">
                  {{ t.name }}
                  <span class="mode-tag">{{ t.mode === 'light' ? '浅色' : '深色' }}</span>
                </div>
                <div class="t-desc">{{ t.description }}</div>
              </div>
              <Check v-if="appearance.themeId === t.id" :size="15" style="color: var(--accent)" />
            </div>
          </button>
        </div>

        <div class="divider"></div>

        <div class="field-grid">
          <div class="field">
            <label>终端独立配色（可与界面主题分离）</label>
            <select v-model="appearance.terminalThemeId">
              <option value="follow-ui">跟随界面主题</option>
              <option v-for="t in THEMES" :key="t.id" :value="t.id">
                {{ t.name }} ({{ t.mode === 'light' ? '浅色' : '深色' }})
              </option>
            </select>
          </div>
          <div class="field">
            <label>终端字体</label>
            <select v-model="appearance.fontFamily">
              <option v-for="f in FONT_PRESETS" :key="f.label" :value="f.value">
                {{ f.label }}
              </option>
            </select>
          </div>
        </div>

        <div class="field-grid">
          <div class="field">
            <label>终端字号：{{ appearance.fontSize }} px</label>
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
            <label>光标样式</label>
            <select v-model="appearance.cursorStyle">
              <option v-for="c in cursorOptions" :key="c.value" :value="c.value">
                {{ c.label }}
              </option>
            </select>
          </div>
        </div>

        <label class="sys-toggle">
          <input v-model="appearance.cursorBlink" type="checkbox" />
          <span>光标闪烁</span>
        </label>
      </div>

      <div class="modal-footer">
        <button class="btn" @click="resetAppearance">
          <RotateCcw :size="13" /> 恢复默认
        </button>
        <button class="btn btn-primary" @click="emit('close')">完成</button>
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
