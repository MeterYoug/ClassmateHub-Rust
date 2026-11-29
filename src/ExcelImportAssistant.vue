<script setup>
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ElAlert, ElButton, ElCheckbox, ElInputNumber, ElOption, ElSelect, ElTag } from 'element-plus'
import { Upload } from '@element-plus/icons-vue'
import { subjectLabel } from './classOptions.js'
import { locale, localizeMessage, t } from './i18n.js'

const props = defineProps({
  mode: { type: String, required: true },
  classId: { type: Number, default: null },
  examId: { type: Number, default: null },
  subjects: { type: Array, default: () => [] },
  disabled: Boolean,
  beforeOpen: { type: Function, default: () => true },
})
const emit = defineEmits(['opened', 'committed'])
const concealed = inject('workspaceConcealed', ref(false))
const workbook = ref(null)
const sheetIndex = ref(0)
const headerRow = ref(1)
const inspection = ref(null)
const mappings = ref({})
const preview = ref(null)
const updateExisting = ref(false)
const expanded = ref(false)
const operation = ref('')
const error = ref('')
const initialMappingsJson = ref('{}')
let requestSeq = 0

const studentFields = [
  ['student_no', '学号'], ['name', '学生姓名'], ['gender', '性别'], ['height', '身高厘米'],
  ['eyesight', '视力等级'], ['score_level', '成绩等级'], ['discipline', '纪律等级'],
  ['notes', '特殊需求'], ['sort_no', '排序号'], ['remark', '备注'],
]
const targetFields = computed(() => props.mode === 'students'
  ? studentFields.map(([value, label]) => ({ value, label: t(label) }))
  : [
      { value: 'student_no', label: t('学号') },
      { value: 'name', label: t('学生姓名') },
      { value: 'remark', label: t('备注') },
      ...props.subjects.map(subject => ({ value: 'subject:' + subject.id, label: subjectLabel(subject.name) })),
    ])
const available = computed(() => !concealed.value && !props.disabled && !!props.classId && (props.mode === 'students' || !!props.examId))
const validHeader = computed(() => Number.isInteger(headerRow.value) && headerRow.value >= 1 && headerRow.value <= 50)
const isBusy = () => operation.value === 'commit'
defineExpose({
  isBusy,
  hasUnsavedChanges: () => Boolean(
    preview.value?.preview_token ||
    (inspection.value && (JSON.stringify(mappings.value) !== initialMappingsJson.value || updateExisting.value)),
  ),
})

function discard(token) {
  if (token) void invoke('discard_import_session', { sessionToken: token }).catch(() => {})
}

function reset() {
  requestSeq += 1
  discard(workbook.value?.session_token)
  workbook.value = null
  inspection.value = null
  preview.value = null
  mappings.value = {}
  initialMappingsJson.value = '{}'
  error.value = ''
  operation.value = ''
  updateExisting.value = false
}

function invalidatePreview() {
  preview.value = null
  error.value = ''
}

function sheetArgs() {
  return { sessionToken: workbook.value.session_token, sheetIndex: sheetIndex.value, headerRow: headerRow.value }
}

function current(seq) {
  return seq === requestSeq && !concealed.value
}

function showError(failure) {
  error.value = typeof failure === 'string' ? failure : failure?.message ?? '操作失败'
}

async function inspectSheet(autoPreview = false) {
  const seq = ++requestSeq
  invalidatePreview()
  inspection.value = null
  mappings.value = {}
  operation.value = ''
  if (!workbook.value || !validHeader.value || !available.value) return
  operation.value = 'inspect'
  try {
    const result = await invoke('inspect_import_sheet', sheetArgs())
    if (!current(seq)) return
    inspection.value = result
    mappings.value = Object.fromEntries(result.suggested_mappings.map(item => [item.col_index, item.field]))
    initialMappingsJson.value = JSON.stringify(mappings.value)
    if (autoPreview && result.template_compatible) {
      operation.value = ''
      await runPreview()
    } else if (autoPreview) {
      expanded.value = true
    }
  } catch (failure) {
    if (current(seq)) {
      expanded.value = true
      showError(failure)
    }
  } finally {
    if (current(seq)) operation.value = ''
  }
}

async function chooseFile() {
  if (!available.value || operation.value) return
  const seq = ++requestSeq
  operation.value = 'open'
  error.value = ''
  try {
    if (!(await props.beforeOpen()) || !current(seq) || !available.value) return
    const result = await invoke('open_import_workbook', {
      mode: props.mode, classId: props.classId, examId: props.examId, locale: locale.value,
    })
    if (!current(seq)) {
      discard(result?.session_token)
      return
    }
    if (!result) return
    emit('opened')
    workbook.value = result
    sheetIndex.value = result.sheet_index
    headerRow.value = result.header_row
    expanded.value = !result.auto_template_matched
    await inspectSheet(result.auto_template_matched)
  } catch (failure) {
    if (current(seq)) {
      reset()
      showError(failure)
    }
  } finally {
    if (current(seq)) operation.value = ''
  }
}

function changeSheet(index) {
  sheetIndex.value = index
  headerRow.value = 1
  void inspectSheet()
}

function changeHeader(row) {
  headerRow.value = row
  void inspectSheet()
}

function changeMapping(column, field) {
  mappings.value[column] = field
  invalidateOptions()
}

function changeUpdate(value) {
  updateExisting.value = value
  invalidateOptions()
}

function invalidateOptions() {
  if (operation.value === 'preview') {
    requestSeq += 1
    operation.value = ''
  }
  invalidatePreview()
}

async function runPreview() {
  if (!available.value || !inspection.value || operation.value) return
  const seq = ++requestSeq
  invalidatePreview()
  operation.value = 'preview'
  try {
    const result = await invoke('preview_mapped_import', {
      ...sheetArgs(),
      mappings: Object.entries(mappings.value).filter(([, field]) => field).map(([column, field]) => ({ col_index: Number(column), field })),
      updateExisting: updateExisting.value,
    })
    if (current(seq)) preview.value = result
  } catch (failure) {
    if (current(seq)) showError(failure)
  } finally {
    if (current(seq)) operation.value = ''
  }
}

async function commit() {
  const token = preview.value?.preview_token
  if (!available.value || !token || operation.value) return
  const seq = ++requestSeq
  operation.value = 'commit'
  invalidatePreview()
  try {
    await invoke('commit_mapped_import', { sessionToken: workbook.value.session_token, previewToken: token })
    if (!current(seq)) return
    reset()
    emit('committed')
  } catch (failure) {
    if (current(seq)) showError(failure)
  } finally {
    if (current(seq)) operation.value = ''
  }
}

watch(() => [props.classId, props.examId, concealed.value], reset, { flush: 'sync' })
onBeforeUnmount(reset)
</script>

<template>
  <div class="import-assistant">
    <div class="import-actions">
      <ElButton type="primary" :icon="Upload" :disabled="!available || !!operation" :loading="operation === 'open'" @click="chooseFile">
        {{ t('选择 Excel 文件') }}
      </ElButton>
      <span v-if="workbook" class="import-filename">{{ workbook.file_name }}</span>
    </div>
    <ElAlert v-if="error" type="error" :closable="false" :title="localizeMessage(error)" show-icon />
    <template v-if="workbook">
      <ElButton link :aria-expanded="expanded" @click="expanded = !expanded">{{ t('调整工作表、表头与列映射') }}</ElButton>
      <div v-if="expanded" class="import-config">
        <div class="import-actions">
          <label>{{ t('工作表') }}
            <ElSelect :model-value="sheetIndex" :disabled="!available || !!operation" style="width: 180px" @change="changeSheet">
              <ElOption v-for="sheet in workbook.sheets" :key="sheet.index" :value="sheet.index" :label="sheet.name" />
            </ElSelect>
          </label>
          <label>{{ t('实际表头行') }}
            <ElInputNumber :model-value="headerRow" :min="1" :max="50" :step-strictly="true" :disabled="!available || !!operation" @change="changeHeader" />
          </label>
        </div>
        <template v-if="inspection">
          <div class="import-scroll">
            <table>
              <thead><tr><th>{{ t('Excel 列') }}</th><th>{{ t('表头') }}</th><th>{{ t('映射到') }}</th><th>{{ t('样例值') }}</th></tr></thead>
              <tbody>
                <tr v-for="column in inspection.columns" :key="column.col_index">
                  <th scope="row">{{ column.col_letter }}</th>
                  <td>{{ column.header || '—' }}</td>
                  <td>
                    <ElSelect :model-value="mappings[column.col_index] || ''" :aria-label="t('映射 Excel 列 {0}', column.col_letter)" :disabled="!available || !!operation" style="width: 155px" @change="field => changeMapping(column.col_index, field)">
                      <ElOption :value="''" :label="t('忽略此列')" />
                      <ElOption v-for="field in targetFields" :key="field.value" v-bind="field" />
                    </ElSelect>
                  </td>
                  <td>{{ column.sample_values.join(' · ') || '—' }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <details v-if="inspection.sample_rows.length">
            <summary>{{ t('查看样例行') }}</summary>
            <div class="import-scroll">
              <table>
                <thead><tr><th>{{ t('Excel 行号') }}</th><th v-for="column in inspection.columns" :key="column.col_index">{{ column.col_letter }}</th></tr></thead>
                <tbody><tr v-for="row in inspection.sample_rows" :key="row.row_number">
                  <th scope="row">{{ row.row_number }}</th><td v-for="(value, index) in row.values" :key="index">{{ value }}</td>
                </tr></tbody>
              </table>
            </div>
          </details>
        </template>
      </div>
      <div class="import-actions">
        <ElCheckbox :model-value="updateExisting" :disabled="!available || !!operation" @change="changeUpdate">
          {{ t(mode === 'students' ? '按学号更新该班已有学生资料' : '按学号更新已有成绩') }}
        </ElCheckbox>
        <ElButton :disabled="!available || !inspection || !!operation" :loading="operation === 'preview'" @click="runPreview">{{ t('预检导入') }}</ElButton>
      </div>
      <div v-if="preview" class="import-config" aria-live="polite">
        <h3>{{ t('导入预检结果') }}</h3>
        <div class="import-actions">
          <ElTag>{{ t('待导入 {0} 人', preview.stats.students) }}</ElTag>
          <ElTag type="warning">{{ t('已有记录 {0} 人', preview.stats.affected_students) }}</ElTag>
          <template v-if="mode === 'scores'">
            <ElTag type="success">{{ t('新增') }} {{ preview.stats.additions }}</ElTag>
            <ElTag>{{ t('覆盖') }} {{ preview.stats.replacements }}</ElTag>
            <ElTag type="warning">{{ t('清空') }} {{ preview.stats.clears }}</ElTag>
            <ElTag type="info">{{ t('备注变更') }} {{ preview.stats.remark_changes }}</ElTag>
          </template>
          <ElTag :type="preview.total_errors ? 'danger' : 'success'">{{ t('错误') }} {{ preview.total_errors }}</ElTag>
        </div>
        <ul v-if="preview.errors.length" class="import-errors">
          <li v-for="(item, index) in preview.errors" :key="index"><strong>{{ item.coordinate }}</strong> {{ localizeMessage(item.message) }}</li>
        </ul>
        <p v-if="preview.total_errors > preview.errors.length">{{ t('显示前 {0} 项错误，共 {1} 项', preview.errors.length, preview.total_errors) }}</p>
      </div>
      <div class="import-actions">
        <ElButton type="primary" :disabled="!available || !preview?.preview_token || !!operation" :loading="operation === 'commit'" @click="commit">
          {{ t('确认导入') }}
        </ElButton>
      </div>
    </template>
  </div>
</template>

<style scoped>
.import-assistant, .import-config { display: grid; gap: 12px; justify-items: start; min-width: 0; width: 100%; }
.import-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.import-actions :deep(.el-button) { margin-left: 0; }
.import-actions label { display: flex; align-items: center; gap: 8px; }
.import-filename { overflow-wrap: anywhere; }
.import-scroll { width: 100%; max-height: 290px; overflow: auto; }
.import-config details { width: 100%; }
.import-config h3, .import-config p { margin: 0; }
.import-scroll table { width: 100%; border-collapse: collapse; text-align: start; }
.import-scroll th, .import-scroll td { padding: 7px 9px; border-bottom: 1px solid var(--el-border-color-lighter); }
.import-scroll thead { position: sticky; top: 0; z-index: 1; background: var(--el-fill-color-light); }
.import-errors { margin: 0; max-height: 230px; overflow: auto; color: var(--el-color-danger); overflow-wrap: anywhere; }
</style>
