<script setup>
defineProps({
  title: { type: String, required: true },
  subtitle: { type: String, default: '' },
})
</script>

<template>
  <div class="ui-section-header">
    <div class="ui-section-left">
      <h2 class="ui-section-title">{{ title }}</h2>
      <span v-if="subtitle" class="ui-section-sub">{{ subtitle }}</span>
    </div>
    <div v-if="$slots.actions" class="ui-section-actions">
      <slot name="actions" />
    </div>
  </div>
</template>

<style scoped>
.ui-section-header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.ui-section-left {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
}

.ui-section-title {
  margin: 0;
  font-size: var(--fs-body);
  font-weight: 600;
  color: var(--ink-primary);
}

.ui-section-sub {
  font-size: var(--fs-meta);
  color: var(--ink-muted);
}

.ui-section-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
