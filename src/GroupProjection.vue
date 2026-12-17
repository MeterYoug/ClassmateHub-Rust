<script setup>
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ElButton, ElTag } from 'element-plus'
import { Close, FullScreen } from '@element-plus/icons-vue'
import { t } from './i18n.js'

defineProps({ groups: { type: Array, required: true } })
const emit = defineEmits(['close'])
const concealed = inject('workspaceConcealed', ref(false))
const workspaceLockFailed = inject('workspaceLockFailed', ref(false))
const root = ref(null)
const nativeFullscreen = ref(false)
const pending = ref(false)
const canFullscreen = ref(false)
const lockFailed = computed(() => workspaceLockFailed.value)
let revision = 0
let focusOrigin
let closing = false
let exitPromise
let exiting = false

function ownsFullscreen(element = root.value) {
  return !!element && globalThis.document?.fullscreenElement === element
}

function exitFullscreen(element = root.value) {
  if (!ownsFullscreen(element)) return
  exiting = true
  exitPromise ??= (async () => {
    try {
      await globalThis.document.exitFullscreen()
    } catch {
      // The overlay stays concealed and inert if native exit fails.
    }
  })().finally(() => {
    exiting = false
    exitPromise = null
  })
  return exitPromise
}

function syncFullscreen() {
  const wasFullscreen = nativeFullscreen.value
  nativeFullscreen.value = ownsFullscreen()
  if (nativeFullscreen.value && (concealed.value || closing)) void nextTick(exitFullscreen)
  if (wasFullscreen && !nativeFullscreen.value && !concealed.value && !closing && !exiting && !pending.value) {
    void closeProjection()
  }
}

async function enterFullscreen() {
  const element = root.value
  if (!canFullscreen.value || pending.value || closing || concealed.value || globalThis.document?.fullscreenElement) return
  const request = revision
  pending.value = true
  try {
    await element.requestFullscreen()
  } catch {
    // The fixed overlay is also usable where native fullscreen is unavailable.
  } finally {
    if (request !== revision || concealed.value || closing) {
      await nextTick()
      await exitFullscreen(element)
    }
    pending.value = false
    syncFullscreen()
  }
}

async function closeProjection() {
  if (closing || concealed.value) return
  closing = true
  const request = ++revision
  await exitFullscreen()
  if (request === revision && !concealed.value) emit('close')
  else closing = false
}

function handleKey(event) {
  if (concealed.value || closing || event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return
  if (event.key === 'Escape') {
    event.preventDefault()
    void closeProjection()
  } else if (event.key === 'Tab') {
    const buttons = [...(root.value?.querySelectorAll('button') ?? [])].filter(button => !button.disabled)
    const index = buttons.indexOf(globalThis.document?.activeElement)
    if (index === -1 || (event.shiftKey ? index === 0 : index === buttons.length - 1)) {
      event.preventDefault()
      const target = (event.shiftKey ? buttons.at(-1) : buttons[0]) ?? root.value
      target?.focus()
    }
  }
}

function keepFocus(event) {
  if (!concealed.value && !closing && root.value && !root.value.contains(event.target)) root.value.focus()
}

watch(concealed, hidden => {
  if (hidden) revision += 1
}, { flush: 'sync' })
watch(concealed, async hidden => {
  await nextTick()
  if (hidden) await exitFullscreen()
  else if (!concealed.value) root.value?.focus()
}, { flush: 'post' })

onMounted(() => {
  focusOrigin = globalThis.document?.activeElement
  canFullscreen.value = typeof root.value?.requestFullscreen === 'function' && globalThis.document?.fullscreenEnabled !== false
  if (!concealed.value) root.value?.focus()
  globalThis.window?.addEventListener?.('keydown', handleKey)
  globalThis.document?.addEventListener?.('fullscreenchange', syncFullscreen)
  globalThis.document?.addEventListener?.('focusin', keepFocus)
  void enterFullscreen()
})

onBeforeUnmount(() => {
  closing = true
  revision += 1
  globalThis.window?.removeEventListener?.('keydown', handleKey)
  globalThis.document?.removeEventListener?.('fullscreenchange', syncFullscreen)
  globalThis.document?.removeEventListener?.('focusin', keepFocus)
  const element = root.value
  void nextTick(() => {
    void exitFullscreen(element)
    if (!concealed.value && focusOrigin?.isConnected) focusOrigin.focus()
  })
})
</script>

<template>
  <div v-show="!concealed" ref="root" class="group-projection" :inert="concealed" role="dialog" aria-modal="true" :aria-label="t('课堂分组')" tabindex="-1">
    <header>
      <h2>{{ t('课堂分组') }}</h2>
      <div>
        <ElButton v-if="canFullscreen && !nativeFullscreen" :icon="FullScreen" :loading="pending" @click="enterFullscreen">{{ t('全屏投屏') }}</ElButton>
        <ElButton :icon="Close" @click="closeProjection">{{ t('退出投屏') }}</ElButton>
      </div>
    </header>
    <p v-if="lockFailed" role="status">{{ t('锁定失败，请重试') }}</p>
    <div class="projection-grid">
      <article v-for="(group, index) in groups" :key="index">
        <h3>{{ group.name }}</h3>
        <ul>
          <li v-for="(member, memberIndex) in group.members" :key="memberIndex">
            <span>{{ member.display_name }}</span>
            <ElTag v-if="member.is_leader" type="success">{{ t('组长') }}</ElTag>
          </li>
        </ul>
      </article>
    </div>
  </div>
</template>

<style scoped>
.group-projection { position: fixed; inset: 0; z-index: 1100; overflow: auto; background: var(--bg-canvas); color: var(--ink-primary); padding: clamp(16px, 3vw, 44px); }
.group-projection header { display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap; margin-bottom: 24px; }
.group-projection h2 { font-size: clamp(26px, 4vw, 52px); margin: 0; color: var(--ink-primary); }
.projection-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(255px, 100%), 1fr)); gap: 16px; }
.projection-grid article { min-width: 0; padding: 18px 22px; background: var(--bg-surface); border-radius: var(--radius-md); border: 1px solid var(--border-hairline); box-shadow: var(--shadow-xs); }
.projection-grid h3 { margin: 0; padding-bottom: 10px; border-bottom: 1px solid var(--border-hairline); font-size: clamp(20px, 2.8vw, 32px); color: var(--ink-primary); overflow-wrap: anywhere; }
.projection-grid ul { list-style: none; padding: 0; margin: 12px 0 0; }
.projection-grid li { display: flex; align-items: center; gap: 12px; padding: 6px 0; font-size: clamp(18px, 2.3vw, 28px); overflow-wrap: anywhere; }
</style>
