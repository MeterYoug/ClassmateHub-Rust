<script setup>
defineProps({
  modelValue: { type: [String, Number], required: true },
  options: { type: Array, required: true }, // [{ value, label, disabled? }]
  ariaLabel: { type: String, default: '' },
})
const emit = defineEmits(['update:modelValue', 'change'])

function pick(value, disabled) {
  if (disabled) return
  emit('update:modelValue', value)
  emit('change', value)
}
</script>

<template>
  <div class="ui-segmented" role="group" :aria-label="ariaLabel">
    <button
      v-for="item in options"
      :key="item.value"
      type="button"
      class="ui-seg-item"
      :class="{ active: modelValue === item.value }"
      :aria-pressed="modelValue === item.value"
      :disabled="item.disabled"
      @click="pick(item.value, item.disabled)"
    >
      {{ item.label }}
    </button>
  </div>
</template>

<style scoped>
.ui-segmented {
  display: inline-flex;
  padding: 3px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  gap: 2px;
}

.ui-seg-item {
  border: 0;
  background: transparent;
  padding: 4px 12px;
  border-radius: 6px;
  font: inherit;
  font-size: var(--fs-meta);
  color: var(--ink-secondary);
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 150ms var(--ease), color 150ms var(--ease), box-shadow 150ms var(--ease);
}

.ui-seg-item:hover:not(:disabled) {
  color: var(--ink-primary);
}

.ui-seg-item.active {
  background: var(--bg-surface);
  color: var(--primary);
  font-weight: 600;
  box-shadow: 0 1px 3px rgba(15, 23, 42, 0.08);
}

.ui-seg-item:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
</style>
