<script setup>
defineProps({
  modelValue: { type: [String, Number], required: true },
  items: { type: Array, required: true }, // [{ id, label, badge? }]
  disabled: { type: Boolean, default: false },
  ariaLabel: { type: String, default: '' },
})
const emit = defineEmits(['update:modelValue', 'select'])

function select(id) {
  if (id == null) return
  emit('update:modelValue', id)
  emit('select', id)
}
</script>

<template>
  <nav class="ui-page-tabs" role="tablist" :aria-label="ariaLabel">
    <button
      v-for="item in items"
      :key="item.id"
      type="button"
      role="tab"
      class="ui-page-tab"
      :class="{ active: modelValue === item.id }"
      :aria-selected="modelValue === item.id"
      :disabled="disabled"
      @click="select(item.id)"
    >
      <span>{{ item.label }}</span>
      <span v-if="item.badge != null" class="ui-tab-badge">{{ item.badge }}</span>
    </button>
  </nav>
</template>

<style scoped>
.ui-page-tabs {
  display: flex;
  align-items: center;
  gap: 22px;
  padding: 0 28px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-hairline);
  overflow-x: auto;
  overflow-y: hidden;
  flex: none;
}

.ui-page-tab {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 12px 2px;
  border: 0;
  background: transparent;
  font: inherit;
  font-size: var(--fs-body);
  font-weight: 400;
  color: var(--ink-secondary);
  white-space: nowrap;
  cursor: pointer;
  transition: color 150ms var(--ease);
}

.ui-page-tab:hover:not(:disabled) {
  color: var(--ink-primary);
}

.ui-page-tab.active {
  color: var(--primary);
  font-weight: 600;
}

.ui-page-tab.active::after {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 2px;
  border-radius: 2px;
  background: var(--primary);
}

.ui-page-tab:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.ui-tab-badge {
  font-size: var(--fs-meta);
  color: var(--ink-muted);
  font-variant-numeric: tabular-nums;
}

.ui-page-tab.active .ui-tab-badge {
  color: var(--primary);
}

@media (max-width: 1020px) {
  .ui-page-tabs {
    padding: 0 16px;
    gap: 16px;
  }
}
</style>
