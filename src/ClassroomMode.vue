<script setup>
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ElButton, ElCheckbox, ElIcon, ElInput, ElRadioButton, ElRadioGroup, ElTag } from 'element-plus'
import { Close, FullScreen, Refresh, Search, User } from '@element-plus/icons-vue'
import { t } from './i18n.js'

const props = defineProps({
  projection: { type: Object, required: true },
  initialTeacher: { type: Boolean, default: false },
  randomFn: { type: Function, default: () => Math.random() },
})
const emit = defineEmits(['close'])

const root = ref(null)
const concealed = inject('workspaceConcealed', ref(false))
const workspaceLockFailed = inject('workspaceLockFailed', ref(false))
const lockFailed = ref(false)
const teacher = ref(props.initialTeacher)
const locateQuery = ref('')
const locateInputRef = ref(null)
const noRepeat = ref(true)
const calledIds = ref([])
const currentPickedId = ref(null)
const isFullscreen = ref(false)
const fullscreenAvailable = ref(false)
const fullscreenPending = ref(false)
let fullscreenRevision = 0
let fullscreenRequestRevision
let focusOrigin
let closing = false
let fullscreenExit

const oppositePodium = { front: 'back', back: 'front', left: 'right', right: 'left' }
const podium = computed(() => {
  const { podiumSide, podiumFront } = props.projection
  const side = podiumSide ?? (podiumFront ? 'front' : 'back')
  return teacher.value ? oppositePodium[side] : side
})

const seatedStudents = computed(() => props.projection.seatedStudents)

const seatedById = computed(() => new Map(seatedStudents.value.map(item => [item.id, item])))
const calledSet = computed(() => new Set(calledIds.value))
const remainingStudents = computed(() =>
  noRepeat.value
    ? seatedStudents.value.filter(item => !calledSet.value.has(item.id))
    : seatedStudents.value,
)
const currentPicked = computed(() => seatedById.value.get(currentPickedId.value) ?? null)
const exhaustedNotice = computed(() =>
  noRepeat.value && seatedStudents.value.length > 0 && remainingStudents.value.length === 0,
)
const calledHistory = computed(() =>
  calledIds.value.map(id => seatedById.value.get(id)).filter(Boolean).reverse(),
)

const grid = computed(() => {
  const { rows, columns, positions: geometry } = props.projection
  const positions = new Map(geometry.map(item => [`${item.row}:${item.column}`, item]))
  const occupied = new Map(seatedStudents.value.map(item => [item.positionId, item]))
  const cells = Array.from({ length: rows * columns }, (_, index) => {
    const row = Math.floor(index / columns) + 1
    const column = (index % columns) + 1
    const position = positions.get(`${row}:${column}`)
    return { row, column, position, student: occupied.get(position?.id) }
  })
  return teacher.value ? cells.reverse() : cells
})

const displayColumns = computed(() => {
  const count = props.projection.columns
  const list = Array.from({ length: count }, (_, index) => index + 1)
  return teacher.value ? list.reverse() : list
})

const gridRows = computed(() => {
  const count = props.projection.columns
  if (!count || !grid.value.length) return []
  const rows = []
  for (let offset = 0; offset < grid.value.length; offset += count) {
    const cells = grid.value.slice(offset, offset + count)
    rows.push({ row: cells[0].row, cells })
  }
  return rows
})

// Projection mode only matches by student name, never exposing student numbers or sensitive tags.
const matchedIds = computed(() => {
  const query = locateQuery.value.trim().toLowerCase()
  if (!query) return new Set()
  return new Set(
    seatedStudents.value
      .filter(student => student.name.toLowerCase().includes(query))
      .map(student => student.id),
  )
})

function scrollToStudent(studentId) {
  if (concealed.value || studentId == null || !root.value?.querySelector) return
  const target = root.value.querySelector(`[data-classroom-student="${studentId}"]`)
  target?.scrollIntoView?.({ behavior: 'smooth', block: 'center', inline: 'center' })
}

function focusFirstMatch() {
  const firstId = [...matchedIds.value][0]
  if (firstId != null) scrollToStudent(firstId)
}

function pickRandom() {
  if (concealed.value || closing) return null
  const pool = remainingStudents.value
  if (!pool.length) return null
  const raw = Number(props.randomFn())
  const normalized = Number.isFinite(raw) ? Math.min(Math.max(raw, 0), 0.999999999999) : 0
  const chosen = pool[Math.floor(normalized * pool.length)]
  currentPickedId.value = chosen.id
  if (!calledSet.value.has(chosen.id)) {
    calledIds.value = [...calledIds.value, chosen.id]
  } else {
    calledIds.value = [...calledIds.value.filter(id => id !== chosen.id), chosen.id]
  }
  void nextTick(() => scrollToStudent(chosen.id))
  return chosen
}

function resetRollCall() {
  calledIds.value = []
  currentPickedId.value = null
}

function ownsFullscreen(element = root.value) {
  return !!element && globalThis.document?.fullscreenElement === element
}

function exitOwnedFullscreen(element = root.value) {
  if (!ownsFullscreen(element)) return
  fullscreenExit ??= (async () => {
    try {
      await globalThis.document.exitFullscreen()
    } catch {
      // The fixed overlay continues to cover the workspace if the platform rejects exit.
    }
  })().finally(() => { fullscreenExit = null })
  return fullscreenExit
}

async function toggleFullscreen() {
  const element = root.value
  const doc = globalThis.document
  if (concealed.value || closing || fullscreenPending.value || !fullscreenAvailable.value) return
  if (ownsFullscreen()) {
    await exitOwnedFullscreen()
    return
  }
  if (doc.fullscreenElement) return
  fullscreenRequestRevision = fullscreenRevision
  fullscreenPending.value = true
  try {
    await element.requestFullscreen()
  } catch {
    // The fixed overlay remains usable if the platform rejects fullscreen.
  } finally {
    if (fullscreenRequestRevision !== fullscreenRevision || concealed.value) {
      await nextTick()
      await exitOwnedFullscreen(element)
    }
    fullscreenPending.value = false
    syncFullscreenState()
  }
}

function syncFullscreenState() {
  isFullscreen.value = ownsFullscreen()
  if (isFullscreen.value && (concealed.value || closing ||
      (fullscreenPending.value && fullscreenRequestRevision !== fullscreenRevision))) {
    void nextTick(() => exitOwnedFullscreen())
  }
}

async function closeMode() {
  if (concealed.value || closing) return
  closing = true
  const revision = ++fullscreenRevision
  if (ownsFullscreen()) await exitOwnedFullscreen()
  if (concealed.value || revision !== fullscreenRevision) {
    closing = false
    return
  }
  emit('close')
}

const focusable = 'button, a[href], input, textarea, select, summary, [contenteditable], [tabindex]'
const interactive = 'button, a, input, textarea, select, summary, label, [contenteditable], [tabindex]:not(.classroom-mode-overlay), [role="button"], [role="link"], [role="checkbox"], [role="radio"], [role="switch"], [role="slider"], [role="combobox"], [role="textbox"], [role="option"]'

function trapFocus(event) {
  if (!root.value) return
  const controls = [...root.value.querySelectorAll(focusable)].filter(element =>
    element.tabIndex >= 0 && !element.matches(':disabled') && element.getClientRects().length > 0,
  )
  const first = controls[0]
  const last = controls.at(-1)
  const index = controls.indexOf(globalThis.document?.activeElement)
  if (index === -1 || (event.shiftKey ? index === 0 : index === controls.length - 1)) {
    event.preventDefault()
    const target = (event.shiftKey ? last : first) ?? root.value
    target.focus()
  }
}

function handleKeydown(event) {
  if (concealed.value || closing || event.repeat || event.isComposing) return
  const key = event.key?.toLowerCase()
  const isSearchKey = event.code === 'KeyF' || event.code === 'KeyK' || key === 'f' || key === 'k'
  if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && isSearchKey) {
    event.preventDefault()
    event.stopPropagation()
    locateInputRef.value?.focus?.()
    return
  }
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return
  if (event.key === 'Tab') {
    trapFocus(event)
    return
  }
  if (event.key === 'Escape') {
    if (ownsFullscreen() || fullscreenPending.value) return
    event.preventDefault()
    void closeMode()
    return
  }
  if (event.code === 'Space' || event.key === ' ') {
    if (event.target?.closest?.(interactive)) return
    event.preventDefault()
    pickRandom()
  }
}

function keepFocusInClassroom(event) {
  const element = root.value
  if (!concealed.value && !closing && element && !element.contains(event.target)) element.focus()
}

watch(concealed, hidden => {
  if (hidden) fullscreenRevision += 1
}, { flush: 'sync' })

watch(workspaceLockFailed, failed => { lockFailed.value = failed })

watch(concealed, async hidden => {
  if (hidden) {
    // Wait for the app shell's v-show and inert updates before leaving fullscreen.
    await nextTick()
    await exitOwnedFullscreen()
  } else {
    await nextTick()
    if (!concealed.value) root.value?.focus()
  }
}, { flush: 'post' })

onMounted(() => {
  focusOrigin = globalThis.document?.activeElement
  if (!concealed.value) root.value?.focus()
  fullscreenAvailable.value = typeof root.value?.requestFullscreen === 'function' &&
    globalThis.document?.fullscreenEnabled !== false
  globalThis.window?.addEventListener?.('keydown', handleKeydown)
  globalThis.document?.addEventListener?.('fullscreenchange', syncFullscreenState)
  globalThis.document?.addEventListener?.('focusin', keepFocusInClassroom)
  syncFullscreenState()
})

onBeforeUnmount(() => {
  closing = true
  fullscreenRevision += 1
  globalThis.window?.removeEventListener?.('keydown', handleKeydown)
  globalThis.document?.removeEventListener?.('fullscreenchange', syncFullscreenState)
  globalThis.document?.removeEventListener?.('focusin', keepFocusInClassroom)
  const element = root.value
  void nextTick(() => {
    void exitOwnedFullscreen(element)
    if (!concealed.value && focusOrigin?.isConnected) focusOrigin.focus()
  })
})
</script>

<template>
  <div
    v-show="!concealed"
    ref="root"
    tabindex="-1"
    class="classroom-mode-overlay"
    role="dialog"
    aria-modal="true"
    :aria-label="t('课堂模式')"
  >
    <header class="cm-topbar">
      <div class="cm-title-group">
        <h2>{{ t('课堂模式') }}</h2>
        <ElTag size="small" type="info" effect="plain">{{ t('投屏仅显示姓名与座号') }}</ElTag>
      </div>

      <div class="cm-controls">
        <ElInput
          ref="locateInputRef"
          v-model="locateQuery"
          size="default"
          clearable
          :aria-label="t('按姓名定位学生')"
          :placeholder="t('按姓名定位学生')"
          :prefix-icon="Search"
          style="width: 190px"
          @keyup.enter="focusFirstMatch"
        />
        <ElTag v-if="locateQuery.trim()" size="small" :type="matchedIds.size ? 'success' : 'info'">
          {{ t('命中') }} {{ matchedIds.size }} {{ t('人') }}
        </ElTag>

        <ElRadioGroup v-model="teacher" size="small">
          <ElRadioButton :value="false">{{ t('学生视角') }}</ElRadioButton>
          <ElRadioButton :value="true">{{ t('教师视角') }}</ElRadioButton>
        </ElRadioGroup>

        <ElButton v-if="fullscreenAvailable" size="small" :icon="FullScreen" :disabled="fullscreenPending" @click="toggleFullscreen">
          {{ isFullscreen ? t('退出全屏') : t('切换全屏') }}
        </ElButton>
        <ElButton type="danger" plain size="small" :icon="Close" @click="closeMode">
          {{ t('退出课堂模式') }}
        </ElButton>
      </div>
    </header>

    <p v-if="lockFailed" class="cm-lock-error" role="alert">{{ t('锁定失败，请重试') }}</p>

    <section class="cm-rollcall-bar">
      <div class="cm-rollcall-actions">
        <ElButton
          type="primary"
          size="large"
          :icon="User"
          :disabled="!seatedStudents.length"
          @click="pickRandom"
        >
          {{ t('随机点名') }}
        </ElButton>
        <ElCheckbox v-model="noRepeat">{{ t('本节课不重复点名') }}</ElCheckbox>
        <ElTag type="success" effect="light">
          {{ t('本节课已点 {0} / {1} 人', calledIds.length, seatedStudents.length) }}
        </ElTag>
        <ElButton
          size="small"
          :icon="Refresh"
          :disabled="!calledIds.length && !currentPickedId"
          @click="resetRollCall"
        >
          {{ t('重置本节课记录') }}
        </ElButton>
        <span class="cm-shortcut-hint">{{ t('空格键快速点名 · Esc 退出') }}</span>
      </div>

      <div v-if="currentPicked" class="cm-picked-banner" role="status" aria-live="polite">
        <span class="cm-picked-label">{{ t('当前点名') }}</span>
        <strong class="cm-picked-name">{{ currentPicked.name }}</strong>
        <span class="cm-picked-seat">
          {{ t('第 {0} 排 第 {1} 座', currentPicked.row, currentPicked.column) }}
        </span>
      </div>
      <div v-if="exhaustedNotice" class="cm-picked-banner is-done" role="status" aria-live="polite">
        <span>{{ t('本节课全班已点完，可点击「重置本节课记录」开始新一轮。') }}</span>
      </div>
    </section>

    <div class="cm-body">
      <div class="cm-board">
        <div v-if="podium === 'front'" class="cm-podium">{{ t('讲台') }}</div>
        <div class="cm-grid-scroll">
          <div class="cm-grid-layout">
            <div v-if="podium === 'left'" class="cm-podium cm-podium-side">{{ t('讲台') }}</div>
            <div
              class="cm-seat-grid"
              :style="{ gridTemplateColumns: `48px repeat(${projection.columns}, minmax(108px, 1fr))` }"
            >
              <div class="cm-axis-corner">{{ t('排 \\ 列') }}</div>
              <div v-for="col in displayColumns" :key="`cm-col-${col}`" class="cm-axis-header">{{ col }}</div>

              <template v-for="entry in gridRows" :key="`cm-row-${entry.row}`">
                <div class="cm-axis-header">{{ entry.row }}</div>
                <template v-for="cell in entry.cells" :key="`cm-${cell.row}:${cell.column}`">
                  <div
                    v-if="cell.position?.kind === 'seat'"
                    class="cm-seat-card"
                    :data-classroom-student="cell.student?.id ?? undefined"
                    :class="{
                      occupied: !!cell.student,
                      vacant: !cell.student,
                      located: !!cell.student && matchedIds.has(cell.student.id),
                      picked: !!cell.student && currentPickedId === cell.student.id,
                      called: !!cell.student && calledSet.has(cell.student.id) && currentPickedId !== cell.student.id,
                    }"
                  >
                    <span class="cm-seat-coord">{{ cell.row }}-{{ cell.column }}</span>
                    <div class="cm-student-name">{{ cell.student?.name ?? t('空座') }}</div>
                  </div>
                  <div v-else-if="cell.position" class="cm-nonseat" :class="cell.position.kind">
                    {{ cell.position.kind === 'aisle' ? t('过道') : t('不可用') }}
                  </div>
                  <div v-else class="cm-nonseat empty-slot" aria-hidden="true"></div>
                </template>
              </template>
            </div>
            <div v-if="podium === 'right'" class="cm-podium cm-podium-side">{{ t('讲台') }}</div>
          </div>
        </div>
        <div v-if="podium === 'back'" class="cm-podium">{{ t('讲台') }}</div>
      </div>

      <aside v-if="calledHistory.length" class="cm-history-strip">
        <span class="cm-history-label">{{ t('本节课点名记录：') }}</span>
        <div class="cm-history-chips">
          <button
            v-for="item in calledHistory"
            :key="item.id"
            type="button"
            class="cm-history-chip"
            :class="{ current: item.id === currentPickedId }"
            @click="currentPickedId = item.id; scrollToStudent(item.id)"
          >
            {{ item.name }}
            <small>{{ item.row }}-{{ item.column }}</small>
          </button>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.classroom-mode-overlay {
  position: fixed;
  inset: 0;
  z-index: 2500;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
  color: var(--ink-primary);
}

.cm-topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 20px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-hairline);
}

.cm-title-group {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.cm-title-group h2 {
  margin: 0;
  font-size: var(--fs-display);
}

.cm-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.cm-lock-error {
  margin: 0;
  padding: 8px 20px;
  background: var(--status-warn-bg);
  color: var(--status-warn);
}

.cm-rollcall-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 20px;
  background: var(--primary-tint);
  border-bottom: 1px solid var(--primary-border);
}

.cm-rollcall-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
}

.cm-shortcut-hint {
  font-size: var(--fs-meta);
  color: var(--ink-secondary);
}

.cm-picked-banner {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 18px;
  border-radius: var(--radius-md);
  background: var(--primary-grad);
  color: #ffffff;
  box-shadow: var(--primary-shadow);
}

.cm-picked-banner.is-done {
  background: var(--status-warn);
}

.cm-picked-label {
  font-size: var(--fs-meta);
  opacity: 0.88;
}

.cm-picked-name {
  font-size: var(--fs-display);
  letter-spacing: 0.04em;
}

.cm-picked-seat {
  padding: 2px 10px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.2);
  font-size: var(--fs-meta);
}

.cm-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 16px 20px;
  gap: 12px;
}

.cm-board {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--card-shadow);
}

.cm-podium {
  align-self: center;
  min-width: 180px;
  padding: 8px 28px;
  border-radius: var(--radius-sm);
  background: var(--primary-grad);
  color: #ffffff;
  text-align: center;
  font-size: var(--fs-body);
  font-weight: 700;
  letter-spacing: 0.16em;
}

.cm-podium-side {
  min-width: 44px;
  padding: 18px 10px;
  writing-mode: vertical-rl;
  align-self: stretch;
  display: flex;
  align-items: center;
  justify-content: center;
}

.cm-grid-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

.cm-grid-layout {
  display: flex;
  align-items: stretch;
  gap: 12px;
  min-width: max-content;
}

.cm-seat-grid {
  flex: 1;
  display: grid;
  gap: 10px;
  align-items: stretch;
}

.cm-axis-corner,
.cm-axis-header {
  display: grid;
  place-items: center;
  min-height: 36px;
  border-radius: var(--radius-sm);
  background: var(--bg-table-head);
  color: var(--ink-secondary);
  font-size: var(--fs-meta);
  font-weight: 600;
}

.cm-seat-card {
  position: relative;
  min-height: 76px;
  padding: 10px 8px;
  border: 1.5px solid var(--border-hairline);
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  display: grid;
  place-items: center;
  transition: transform 160ms var(--ease), box-shadow 160ms var(--ease), border-color 160ms var(--ease);
}

.cm-seat-card.vacant {
  background: var(--bg-subtle);
  border-style: dashed;
  border-color: var(--border-strong);
  color: var(--ink-muted);
}

.cm-seat-card.called {
  background: var(--primary-tint);
  border-color: var(--primary-border);
}

.cm-seat-card.located {
  border-color: var(--primary);
  background: var(--primary-tint);
  box-shadow: var(--focus-ring);
}

.cm-seat-card.picked {
  border-color: var(--status-warn);
  background: var(--status-warn-bg);
  z-index: 2;
}

.cm-seat-coord {
  position: absolute;
  top: 4px;
  left: 7px;
  font-size: var(--fs-meta);
  color: var(--ink-muted);
}

.cm-student-name {
  font-size: var(--fs-display);
  font-weight: 700;
  text-align: center;
  line-height: 1.25;
  word-break: break-word;
}

.cm-seat-card.vacant .cm-student-name {
  font-size: var(--fs-body);
  font-weight: 500;
}

.cm-nonseat {
  min-height: 76px;
  border-radius: var(--radius-md);
  display: grid;
  place-items: center;
  font-size: var(--fs-meta);
  color: var(--ink-muted);
  background: var(--bg-subtle);
}

.cm-nonseat.unavailable {
  background: var(--status-danger-bg);
  color: var(--status-danger);
}

.cm-nonseat.empty-slot {
  background: transparent;
}

.cm-history-strip {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 14px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  overflow-x: auto;
}

.cm-history-label {
  flex: none;
  font-size: var(--fs-meta);
  font-weight: 600;
  color: var(--ink-secondary);
}

.cm-history-chips {
  display: flex;
  align-items: center;
  gap: 8px;
}

.cm-history-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border: 1px solid var(--primary-border);
  border-radius: 999px;
  background: var(--primary-tint);
  color: var(--primary);
  font-size: var(--fs-meta);
  cursor: pointer;
}

.cm-history-chip.current {
  border-color: var(--status-warn-border);
  background: var(--status-warn-bg);
  color: var(--status-warn);
  font-weight: 600;
}

.cm-history-chip small {
  color: var(--ink-muted);
}
</style>
