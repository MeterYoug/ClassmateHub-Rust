<script setup>
import { computed } from 'vue'
import { activeTheme, setTheme, themes } from '../../theme/themes.js'
import { t } from '../../i18n.js'

defineProps({
  mode: { type: String, default: 'compact' }, // compact (sidebar dock) | cards (settings)
  disabled: { type: Boolean, default: false },
})

const currentMeta = computed(() => themes.find(item => item.id === activeTheme.value) ?? themes[0])

function choose(id) {
  setTheme(id)
}
</script>

<template>
  <div v-if="mode === 'compact'" class="ui-theme-dock" role="group" :aria-label="t('主题皮肤')">
    <div class="ui-theme-dock-head">
      <span class="ui-theme-dock-label">{{ t('主题皮肤') }}</span>
      <span class="ui-theme-dock-current">{{ t(currentMeta.label) }}</span>
    </div>
    <div class="ui-theme-swatches">
      <button
        v-for="item in themes"
        :key="item.id"
        type="button"
        class="ui-swatch-btn"
        :class="{ active: activeTheme === item.id }"
        :style="{ background: item.swatchSoft }"
        :title="t(item.label)"
        :aria-label="t(item.label)"
        :aria-pressed="activeTheme === item.id"
        :disabled="disabled"
        :data-theme-choice="item.id"
        @click="choose(item.id)"
      >
        <i class="ui-swatch-dot" :style="{ background: item.swatch }" aria-hidden="true"></i>
      </button>
    </div>
  </div>

  <div v-else class="ui-theme-cards" role="radiogroup" :aria-label="t('主题皮肤')">
    <button
      v-for="item in themes"
      :key="item.id"
      type="button"
      role="radio"
      class="ui-theme-card"
      :class="{ active: activeTheme === item.id }"
      :aria-checked="activeTheme === item.id"
      :disabled="disabled"
      :data-theme-choice="item.id"
      @click="choose(item.id)"
    >
      <span class="ui-theme-card-top">
        <i class="ui-swatch-dot" :style="{ background: item.swatch }" aria-hidden="true"></i>
        <strong>{{ t(item.label) }}</strong>
      </span>
      <span class="ui-theme-card-desc">{{ t(item.description) }}</span>
    </button>
  </div>
</template>

<style scoped>
.ui-theme-dock {
  padding: 10px 11px;
  background: rgba(255, 255, 255, 0.86);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}

.ui-theme-dock-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--fs-meta);
  margin-bottom: 8px;
}

.ui-theme-dock-label {
  color: var(--ink-secondary);
}

.ui-theme-dock-current {
  color: var(--primary);
  font-weight: 600;
}

.ui-theme-swatches {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 6px;
}

.ui-swatch-btn {
  height: 26px;
  border-radius: 7px;
  border: 2px solid transparent;
  display: grid;
  place-items: center;
  cursor: pointer;
  padding: 0;
  transition: transform 150ms var(--ease), border-color 150ms var(--ease);
}

.ui-swatch-btn:hover:not(:disabled) {
  border-color: var(--primary-border);
}

.ui-swatch-btn.active {
  border-color: var(--ink-primary);
}

.ui-swatch-btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.ui-swatch-dot {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  display: block;
  flex: none;
}

.ui-theme-cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
  gap: 12px;
}

.ui-theme-card {
  display: grid;
  gap: 6px;
  text-align: left;
  padding: 14px 16px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-hairline);
  background: var(--bg-surface);
  color: var(--ink-primary);
  font: inherit;
  cursor: pointer;
  transition: border-color 150ms var(--ease), background-color 150ms var(--ease), box-shadow 150ms var(--ease);
}

.ui-theme-card:hover:not(:disabled) {
  border-color: var(--primary-border);
}

.ui-theme-card.active {
  border-color: var(--primary);
  background: var(--primary-tint);
  box-shadow: var(--focus-ring);
}

.ui-theme-card-top {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--fs-body);
}

.ui-theme-card-desc {
  font-size: var(--fs-meta);
  color: var(--ink-secondary);
  line-height: 1.45;
}
</style>
