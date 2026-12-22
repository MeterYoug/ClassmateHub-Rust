<script setup>
import { inject, ref, watch } from 'vue'
import { ElDialog } from 'element-plus'
import { t } from './i18n.js'

defineProps({
  title: { type: String, required: true },
  steps: { type: Array, required: true },
  tip: { type: Object, required: true },
})
const open = defineModel({ type: Boolean, required: true })
const concealed = inject('workspaceConcealed', ref(false))
watch(concealed, hidden => {
  if (hidden) open.value = false
}, { flush: 'sync' })
</script>

<template>
  <ElDialog v-if="!concealed" v-model="open" :title="t(title)"
    width="min(94vw, 700px)" top="min(7vh, 52px)" append-to-body destroy-on-close :close-on-click-modal="false"
    style="--el-dialog-padding-primary: clamp(16px, 4vw, 26px); --el-dialog-border-radius: 12px">
    <template #header="{ titleId }">
      <h2 :id="titleId" class="help-title">{{ t(title) }}</h2>
    </template>
    <div class="help-content" role="region" :aria-label="t('操作步骤')" tabindex="0">
      <ol class="help-steps">
        <li v-for="step in steps" :key="step.title">
          <h3>{{ t(step.title) }}</h3>
          <p>{{ t(step.description) }}</p>
        </li>
      </ol>
      <section class="help-tip">
        <h3>{{ t(tip.title) }}</h3>
        <p>{{ t(tip.description) }}</p>
      </section>
    </div>
  </ElDialog>
</template>

<style scoped>
.help-title { margin: 0; padding-inline-end: 30px; color: var(--ink-primary); font-size: var(--fs-display); font-weight: 600; line-height: 1.3; }
.help-content {
  max-height: min(78dvh, calc(100dvh - 124px), 44rem);
  padding: 2px 8px 2px 2px;
  overflow: auto;
  overscroll-behavior: contain;
  overflow-wrap: anywhere;
  color: var(--ink-primary);
  font-size: var(--fs-body);
  line-height: 1.6;
}
.help-content:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
.help-steps { margin: 0; padding-inline-start: 28px; }
.help-steps li { padding: 10px 0 10px 4px; border-bottom: 1px solid var(--border-hairline); }
.help-steps li:first-child { padding-top: 0; }
.help-steps li:last-child { border-bottom: 0; }
.help-steps li::marker { color: var(--primary); font-size: var(--fs-body); font-weight: 600; }
.help-content h3 { margin: 0 0 3px; font-size: var(--fs-body); font-weight: 600; }
.help-content p { margin: 0; color: var(--ink-secondary); }
.help-tip { margin-top: 10px; padding: 12px 14px; border: 1px solid var(--primary-border); border-radius: var(--radius-sm); background: var(--primary-tint); }
</style>
