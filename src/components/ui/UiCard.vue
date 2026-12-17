<script setup>
defineProps({
  variant: { type: String, default: 'surface' }, // surface | tinted | flat
  padding: { type: String, default: 'md' }, // none | sm | md | lg
})
</script>

<template>
  <div class="ui-card" :class="[`is-${variant}`, `pad-${padding}`]">
    <slot />
  </div>
</template>

<style scoped>
.ui-card {
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--card-shadow);
  min-width: 0;
  transition: background-color 200ms var(--ease), border-color 200ms var(--ease), box-shadow 200ms var(--ease);
}

.ui-card.is-tinted {
  background: var(--primary-tint);
  border-color: var(--primary-border);
}

.ui-card.is-flat {
  background: var(--bg-subtle);
  box-shadow: none;
}

.ui-card.pad-none { padding: 0; }
.ui-card.pad-sm { padding: 14px 16px; }
.ui-card.pad-md { padding: 18px 22px; }
.ui-card.pad-lg { padding: 24px 28px; }
</style>
