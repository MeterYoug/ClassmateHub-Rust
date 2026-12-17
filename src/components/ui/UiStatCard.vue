<script setup>
defineProps({
  label: { type: String, required: true },
  value: { type: [String, Number], required: true },
  hint: { type: String, default: '' },
  tone: { type: String, default: 'muted' }, // theme | muted | ok | warn | danger
})
</script>

<template>
  <div class="ui-stat-card">
    <div class="ui-stat-label">{{ label }}</div>
    <div class="ui-stat-value">{{ value }}</div>
    <div v-if="hint" class="ui-stat-hint" :class="`tone-${tone}`">{{ hint }}</div>
  </div>
</template>

<style scoped>
.ui-stat-card {
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--card-shadow);
  padding: 16px 18px;
  min-width: 0;
  transition: border-color 180ms var(--ease), box-shadow 180ms var(--ease);
}

.ui-stat-card:hover {
  border-color: var(--primary-border);
}

.ui-stat-label {
  font-size: var(--fs-meta);
  color: var(--ink-muted);
  line-height: 1.4;
}

.ui-stat-value {
  margin-top: 6px;
  font-size: var(--fs-display);
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
  font-variant-numeric: tabular-nums;
  line-height: 1.25;
}

.ui-stat-hint {
  margin-top: 5px;
  font-size: var(--fs-meta);
  line-height: 1.4;
}

.ui-stat-hint.tone-theme { color: var(--primary); }
.ui-stat-hint.tone-muted { color: var(--ink-muted); }
.ui-stat-hint.tone-ok { color: var(--status-ok); }
.ui-stat-hint.tone-warn { color: var(--status-warn); }
.ui-stat-hint.tone-danger { color: var(--status-danger); }
</style>
