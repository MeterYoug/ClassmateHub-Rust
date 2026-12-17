<script setup>
defineProps({
  tone: { type: String, default: 'theme' }, // theme | ok | warn | danger | info | neutral
  dot: { type: Boolean, default: false },
})
</script>

<template>
  <span class="ui-tag" :class="`is-${tone}`">
    <i v-if="dot" class="ui-tag-dot" aria-hidden="true"></i>
    <slot />
  </span>
</template>

<style scoped>
.ui-tag {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 10px;
  border-radius: 6px;
  font-size: var(--fs-meta);
  font-weight: 500;
  line-height: 1.4;
  white-space: nowrap;
}

.ui-tag-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
  flex: none;
}

.ui-tag.is-theme { background: var(--primary-tint); color: var(--primary); }
.ui-tag.is-ok { background: var(--status-ok-bg); color: var(--status-ok); }
.ui-tag.is-warn { background: var(--status-warn-bg); color: var(--status-warn); }
.ui-tag.is-danger { background: var(--status-danger-bg); color: var(--status-danger); }
.ui-tag.is-info { background: var(--status-info-bg); color: var(--status-info); }
.ui-tag.is-neutral { background: var(--bg-subtle); color: var(--ink-secondary); }
</style>
