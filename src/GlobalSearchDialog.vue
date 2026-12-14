<script setup>
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ElButton, ElIcon, ElTag } from 'element-plus'
import { Search } from '@element-plus/icons-vue'
import { termLabel } from './classOptions.js'
import { localizeMessage, t } from './i18n.js'

const props = defineProps({
  open: { type: Boolean, default: false },
  concealed: { type: Boolean, default: false },
  recoveryVersion: { type: Number, default: 0 },
  dbGeneration: { type: Number, default: null },
})

const emit = defineEmits(['close', 'select-result'])

const inputRef = ref(null)
const query = ref('')
const loading = ref(false)
const error = ref('')
const results = ref(null)
const activeIndex = ref(0)

let debounceTimer
let requestSeq = 0

function resetState() {
  clearTimeout(debounceTimer)
  requestSeq += 1
  query.value = ''
  loading.value = false
  error.value = ''
  results.value = null
  activeIndex.value = 0
}

const flatItems = computed(() => {
  if (!results.value) return []
  const list = []
  for (const student of results.value.students ?? []) {
    list.push({
      key: `student-${student.id}`,
      group: 'students',
      item: student,
    })
  }
  for (const cls of results.value.classes ?? []) {
    list.push({
      key: `class-${cls.id}`,
      group: 'classes',
      item: cls,
    })
  }
  for (const exam of results.value.exams ?? []) {
    list.push({
      key: `exam-${exam.id}`,
      group: 'exams',
      item: exam,
    })
  }
  for (const plan of results.value.seating_plans ?? []) {
    list.push({
      key: `seating-${plan.id}`,
      group: 'seating_plans',
      item: plan,
    })
  }
  for (const arrangement of results.value.exam_arrangements ?? []) {
    list.push({
      key: `arrangement-${arrangement.id}`,
      group: 'exam_arrangements',
      item: arrangement,
    })
  }
  return list
})

const groupedSections = computed(() => {
  const sections = []
  let offset = 0
  const groups = [
    { key: 'students', label: '学生' },
    { key: 'classes', label: '班级' },
    { key: 'exams', label: '考试' },
    { key: 'seating_plans', label: '排座方案' },
    { key: 'exam_arrangements', label: '考场方案' },
  ]
  for (const group of groups) {
    const items = (results.value?.[group.key] ?? []).map((item, idx) => ({
      item,
      index: offset + idx,
      key: `${group.key}-${item.id}`,
    }))
    if (items.length) {
      sections.push({ key: group.key, label: group.label, items })
      offset += items.length
    }
  }
  return sections
})

const hasSearched = computed(() => query.value.trim().length > 0 && !loading.value && results.value !== null)

async function executeSearch(rawQuery) {
  const trimmed = rawQuery.trim()
  const seq = ++requestSeq
  if (!trimmed || !props.open || props.concealed) {
    results.value = null
    error.value = ''
    loading.value = false
    return
  }
  loading.value = true
  error.value = ''
  try {
    const payload = { query: trimmed, limit: 8 }
    if (props.dbGeneration != null) payload.expectedDbGeneration = props.dbGeneration
    const data = await invoke('global_search', payload)
    if (seq !== requestSeq || !props.open || props.concealed) return
    results.value = data
    activeIndex.value = 0
  } catch (failure) {
    if (seq !== requestSeq || !props.open || props.concealed) return
    results.value = null
    error.value = typeof failure === 'string' ? failure : failure?.message ?? '检索失败'
  } finally {
    if (seq === requestSeq) loading.value = false
  }
}

watch(query, value => {
  clearTimeout(debounceTimer)
  if (!props.open || props.concealed) return
  if (!value.trim()) {
    requestSeq += 1
    results.value = null
    error.value = ''
    loading.value = false
    activeIndex.value = 0
    return
  }
  debounceTimer = setTimeout(() => {
    void executeSearch(value)
  }, 150)
})

watch(
  () => props.open,
  async opened => {
    if (opened && !props.concealed) {
      await nextTick()
      inputRef.value?.focus?.()
    } else {
      resetState()
    }
  },
)

watch(
  () => props.concealed,
  hidden => {
    if (hidden) {
      resetState()
      if (props.open) emit('close')
    }
  },
  { flush: 'sync' },
)

watch(
  () => props.recoveryVersion,
  () => {
    resetState()
    if (props.open) emit('close')
  },
)

onBeforeUnmount(() => {
  resetState()
})

function close() {
  resetState()
  emit('close')
}

function triggerEntry(entry, secondaryAction = false) {
  if (!entry) return
  const { group, item } = entry
  if (group === 'students') {
    if (secondaryAction) {
      emit('select-result', {
        target: 'scores',
        classId: item.class_id,
        tab: 'review',
        reviewView: 'trend',
        studentId: item.id,
      })
    } else {
      emit('select-result', {
        target: 'management',
        section: 'students',
        classId: item.class_id,
        studentId: item.id,
      })
    }
  } else if (group === 'classes') {
    emit('select-result', {
      target: 'management',
      section: 'classes',
      classId: item.id,
    })
  } else if (group === 'exams') {
    emit('select-result', {
      target: 'scores',
      classId: item.class_id,
      examId: item.id,
    })
  } else if (group === 'seating_plans') {
    emit('select-result', {
      target: 'seating',
      classId: item.class_id,
      planId: item.id,
    })
  } else if (group === 'exam_arrangements') {
    emit('select-result', {
      target: 'examRooms',
      arrangementId: String(item.id),
    })
  }
  close()
}

function handleKeydown(event) {
  if (event.key === 'Escape') {
    event.preventDefault()
    close()
    return
  }
  const total = flatItems.value.length
  if (!total) return
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    activeIndex.value = (activeIndex.value + 1) % total
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    activeIndex.value = (activeIndex.value - 1 + total) % total
  } else if (event.key === 'Enter' && !event.isComposing) {
    event.preventDefault()
    triggerEntry(flatItems.value[activeIndex.value], false)
  }
}

function planStatusText(plan) {
  if (plan.archived) return t('已归档')
  if (plan.confirmed) return t('已启用')
  return t('草稿')
}

function planStatusType(plan) {
  if (plan.archived) return 'info'
  if (plan.confirmed) return 'success'
  return 'warning'
}
</script>

<template>
  <div
    v-if="open && !concealed"
    class="global-search-backdrop"
    role="dialog"
    aria-modal="true"
    :aria-label="t('全局快捷搜索')"
    @click.self="close"
    @keydown="handleKeydown"
  >
    <div class="global-search-modal">
      <div class="global-search-input-row">
        <ElIcon class="search-leading-icon" :size="18"><Search /></ElIcon>
        <input
          ref="inputRef"
          v-model="query"
          type="text"
          class="global-search-input"
          maxlength="64"
          :placeholder="t('搜索学生姓名／学号／特殊需求、班级、考试或方案…')"
          :aria-label="t('全局快捷搜索')"
        />
        <span class="search-kbd-hint">ESC</span>
      </div>

      <div class="global-search-body">
        <div v-if="error" class="search-state-msg is-error">
          {{ localizeMessage(error) }}
        </div>
        <div v-else-if="loading" class="search-state-msg">
          {{ t('正在检索本地数据…') }}
        </div>
        <div v-else-if="!query.trim()" class="search-state-msg">
          {{ t('输入关键字即可跨班检索学生、班级、考试、排座方案与考场方案（仅保存在本次内存中）') }}
        </div>
        <div v-else-if="hasSearched && !groupedSections.length" class="search-state-msg">
          {{ t('未找到与「{0}」匹配的本地记录', query.trim()) }}
        </div>
        <div v-else class="search-groups">
          <div v-for="section in groupedSections" :key="section.key" class="search-group">
            <div class="search-group-label">{{ t(section.label) }}</div>

            <div
              v-for="entry in section.items"
              :key="entry.key"
              class="search-result-row"
              :class="{ active: activeIndex === entry.index }"
              role="option"
              :aria-selected="activeIndex === entry.index"
              @mouseenter="activeIndex = entry.index"
              @click="triggerEntry({ group: section.key, item: entry.item }, false)"
            >
              <template v-if="section.key === 'students'">
                <div class="result-main">
                  <div class="result-title-line">
                    <strong>{{ entry.item.name }}</strong>
                    <span class="result-code">{{ entry.item.student_no }}</span>
                    <ElTag size="small" type="info" effect="plain">{{ entry.item.class_name }}</ElTag>
                    <ElTag v-if="entry.item.score_level" size="small" type="success" effect="light">
                      {{ entry.item.score_level }}
                    </ElTag>
                    <ElTag v-if="!entry.item.active" size="small" type="warning" effect="plain">
                      {{ t('已停用') }}
                    </ElTag>
                  </div>
                  <div v-if="entry.item.notes || entry.item.remark" class="result-sub">
                    {{ [entry.item.notes, entry.item.remark].filter(Boolean).join(' · ') }}
                  </div>
                </div>
                <div class="result-actions">
                  <ElButton
                    size="small"
                    link
                    type="primary"
                    @click.stop="triggerEntry({ group: 'students', item: entry.item }, false)"
                  >
                    {{ t('打开学生档案') }}
                  </ElButton>
                  <ElButton
                    size="small"
                    link
                    type="primary"
                    @click.stop="triggerEntry({ group: 'students', item: entry.item }, true)"
                  >
                    {{ t('查看成绩趋势') }}
                  </ElButton>
                </div>
              </template>

              <template v-else-if="section.key === 'classes'">
                <div class="result-main">
                  <div class="result-title-line">
                    <strong>{{ entry.item.name }}</strong>
                    <span class="result-code">{{ [entry.item.grade, entry.item.school_year, t(termLabel(entry.item.term))].filter(Boolean).join(' · ') }}</span>
                    <ElTag v-if="!entry.item.active" size="small" type="warning" effect="plain">
                      {{ t('已停用') }}
                    </ElTag>
                  </div>
                </div>
                <div class="result-actions">
                  <span class="result-enter-hint">{{ t('定位班级') }}</span>
                </div>
              </template>

              <template v-else-if="section.key === 'exams'">
                <div class="result-main">
                  <div class="result-title-line">
                    <strong>{{ entry.item.name }}</strong>
                    <ElTag size="small" type="info" effect="plain">{{ entry.item.class_name }}</ElTag>
                    <ElTag v-if="entry.item.is_current" size="small" type="success" effect="light">
                      {{ t('当前') }}
                    </ElTag>
                  </div>
                  <div v-if="entry.item.exam_date" class="result-sub">{{ entry.item.exam_date }}</div>
                </div>
                <div class="result-actions">
                  <span class="result-enter-hint">{{ t('查看考试') }}</span>
                </div>
              </template>

              <template v-else-if="section.key === 'seating_plans'">
                <div class="result-main">
                  <div class="result-title-line">
                    <strong>{{ entry.item.name }}</strong>
                    <ElTag size="small" type="info" effect="plain">{{ entry.item.class_name }}</ElTag>
                    <ElTag size="small" :type="planStatusType(entry.item)" effect="light">
                      {{ planStatusText(entry.item) }}
                    </ElTag>
                  </div>
                </div>
                <div class="result-actions">
                  <span class="result-enter-hint">{{ t('打开方案') }}</span>
                </div>
              </template>

              <template v-else-if="section.key === 'exam_arrangements'">
                <div class="result-main">
                  <div class="result-title-line">
                    <strong>{{ entry.item.name }}</strong>
                    <ElTag size="small" :type="entry.item.confirmed ? 'success' : 'warning'" effect="light">
                      {{ entry.item.confirmed ? t('已确认') : t('草稿') }}
                    </ElTag>
                  </div>
                </div>
                <div class="result-actions">
                  <span class="result-enter-hint">{{ t('打开考场') }}</span>
                </div>
              </template>
            </div>
          </div>
        </div>
      </div>

      <div class="global-search-footer">
        <span>{{ t('↑↓ 选择 · Enter 直达 · Esc 关闭') }}</span>
        <span>{{ t('纯本地检索，不记录搜索历史') }}</span>
      </div>
    </div>
  </div>
</template>
