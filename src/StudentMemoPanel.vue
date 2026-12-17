<script setup>
import { inject, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ElButton, ElInput, ElOption, ElSelect, ElTag } from 'element-plus'
import { localizeMessage, t } from './i18n.js'
import { confirmAction, notifyError, notifySuccess } from './ui.js'

const props = defineProps({
  classId: { type: Number, required: true },
  studentId: { type: Number, required: true },
  disabled: { type: Boolean, default: false },
})

const concealed = inject('workspaceConcealed', ref(false))

const categories = [
  { value: 'seating', label: '换座原因', tagType: 'primary' },
  { value: 'study', label: '学业辅导', tagType: 'warning' },
  { value: 'care', label: '谈心关怀', tagType: 'success' },
  { value: 'other', label: '其他', tagType: 'info' },
]

const memos = ref([])
const loading = ref(false)
const submitting = ref(false)
const loadError = ref('')
const category = ref('seating')
const content = ref('')
let dbGeneration = null
let requestSeq = 0

function categoryMeta(code) {
  return categories.find(item => item.value === code) ?? categories[3]
}

function formatTime(value) {
  return value ? String(value).replace('T', ' ').slice(0, 16) : ''
}

function resetSensitiveState() {
  requestSeq += 1
  memos.value = []
  content.value = ''
  loadError.value = ''
  loading.value = false
  submitting.value = false
  dbGeneration = null
}

async function loadMemos() {
  const seq = ++requestSeq
  if (concealed.value || !props.classId || !props.studentId) {
    memos.value = []
    loading.value = false
    loadError.value = ''
    return
  }
  loading.value = true
  loadError.value = ''
  try {
    const result = await invoke('list_student_memos', {
      classId: Number(props.classId),
      studentId: Number(props.studentId),
    })
    if (seq !== requestSeq || concealed.value) return
    dbGeneration = result?.db_generation ?? null
    memos.value = result?.items ?? []
  } catch (error) {
    if (seq !== requestSeq || concealed.value) return
    memos.value = []
    loadError.value = typeof error === 'string' ? error : error?.message ?? '加载跟进备忘失败'
  } finally {
    if (seq === requestSeq) loading.value = false
  }
}

async function addMemo() {
  if (props.disabled || submitting.value || concealed.value) return
  const trimmed = content.value.trim()
  if (!trimmed) {
    notifyError('请填写跟进备忘内容')
    return
  }
  submitting.value = true
  try {
    const payload = {
      classId: Number(props.classId),
      studentId: Number(props.studentId),
      category: category.value,
      content: trimmed,
    }
    if (dbGeneration != null) payload.expectedDbGeneration = dbGeneration
    const created = await invoke('add_student_memo', payload)
    if (concealed.value) return
    memos.value = [created, ...memos.value]
    content.value = ''
    notifySuccess('已添加跟进备忘')
  } catch (error) {
    if (!concealed.value) notifyError(error)
  } finally {
    submitting.value = false
  }
}

async function removeMemo(item) {
  if (props.disabled || submitting.value || concealed.value) return
  const ok = await confirmAction('确定删除这条跟进备忘吗？删除后无法恢复。', {
    title: '删除跟进备忘',
    confirmText: '确认删除',
    type: 'warning',
    danger: true,
  })
  if (!ok || concealed.value) return
  submitting.value = true
  try {
    const payload = {
      classId: Number(props.classId),
      studentId: Number(props.studentId),
      memoId: item.id,
    }
    if (dbGeneration != null) payload.expectedDbGeneration = dbGeneration
    await invoke('delete_student_memo', payload)
    if (concealed.value) return
    memos.value = memos.value.filter(entry => entry.id !== item.id)
    notifySuccess('已删除跟进备忘')
  } catch (error) {
    if (!concealed.value) notifyError(error)
  } finally {
    submitting.value = false
  }
}

watch(
  concealed,
  hidden => {
    if (hidden) {
      resetSensitiveState()
    } else {
      void loadMemos()
    }
  },
  { flush: 'sync' },
)

watch(
  [() => props.classId, () => props.studentId],
  () => {
    content.value = ''
    void loadMemos()
  },
  { immediate: true },
)

defineExpose({
  isBusy: () => submitting.value,
  hasUnsavedChanges: () => content.value.trim().length > 0,
})
</script>

<template>
  <section class="memo-panel">
    <div class="memo-panel-head">
      <div>
        <h2>{{ t('跟进备忘') }}</h2>
        <p class="memo-panel-hint">{{ t('仅保存在本机，不随新学期复制，不进入投屏与 AI 分析。') }}</p>
      </div>
      <ElTag size="small" type="info" effect="plain">{{ t('{0} 条记录', memos.length) }}</ElTag>
    </div>

    <div class="memo-composer">
      <div class="memo-composer-row">
        <ElSelect
          v-model="category"
          size="small"
          class="memo-category-select"
          :disabled="disabled || submitting"
          :aria-label="t('备忘分类')"
        >
          <ElOption
            v-for="item in categories"
            :key="item.value"
            :label="t(item.label)"
            :value="item.value"
          />
        </ElSelect>
        <ElButton
          size="small"
          type="primary"
          plain
          :loading="submitting"
          :disabled="disabled || !content.trim()"
          @click="addMemo"
        >
          {{ t('添加备忘') }}
        </ElButton>
      </div>
      <ElInput
        v-model="content"
        type="textarea"
        :rows="2"
        maxlength="500"
        show-word-limit
        :disabled="disabled || submitting"
        :aria-label="t('跟进备忘内容')"
        :placeholder="t('记录换座原因、谈心沟通或辅导观察（限 500 字）…')"
      />
    </div>

    <div v-if="loadError" class="memo-error">
      <span>{{ localizeMessage(loadError) }}</span>
      <ElButton size="small" link type="primary" @click="loadMemos">{{ t('重试') }}</ElButton>
    </div>
    <div v-else-if="loading && !memos.length" class="memo-empty">
      {{ t('正在加载跟进备忘…') }}
    </div>
    <div v-else-if="!memos.length" class="memo-empty">
      {{ t('暂无跟进备忘记录') }}
    </div>
    <ul v-else class="memo-list">
      <li v-for="item in memos" :key="item.id" class="memo-item">
        <div class="memo-item-top">
          <div class="memo-item-meta">
            <ElTag size="small" :type="categoryMeta(item.category).tagType" effect="light">
              {{ t(categoryMeta(item.category).label) }}
            </ElTag>
            <span class="memo-time">{{ formatTime(item.created_at) }}</span>
          </div>
          <ElButton
            size="small"
            link
            type="danger"
            :disabled="disabled || submitting"
            @click="removeMemo(item)"
          >
            {{ t('删除') }}
          </ElButton>
        </div>
        <p class="memo-content">{{ item.content }}</p>
      </li>
    </ul>
  </section>
</template>
