<script setup>
import { locale, localizeMessage, t } from './i18n.js'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  ElAlert,
  ElButton,
  ElCheckbox,
  ElCheckboxGroup,
  ElCollapse,
  ElCollapseItem,
  ElDialog,
  ElDropdown,
  ElDropdownItem,
  ElDropdownMenu,
  ElEmpty,
  ElIcon,
  ElInput,
  ElInputNumber,
  ElOption,
  ElPopover,
  ElProgress,
  ElRadioButton,
  ElRadioGroup,
  ElSelect,
  ElTable,
  ElTableColumn,
  ElTabPane,
  ElTabs,
  ElTag,
  ElTooltip,
} from 'element-plus'
import {
  ArrowDown,
  ArrowLeft,
  Back,
  CopyDocument,
  Download,
  Lock,
  MagicStick,
  Plus,
  QuestionFilled,
  Refresh,
  Right,
  Search,
  Setting,
  Unlock,
} from '@element-plus/icons-vue'
import { renderPlan } from './planExport.js'
import ClassroomMode from './ClassroomMode.vue'
import WorkflowHelp from './WorkflowHelp.vue'
import { confirmAction, formatLocalTime, notifyError, notifyInfo, notifySuccess, notifyWarning } from './ui.js'

const props = defineProps({
  classId: { type: Number, default: null },
  classes: { type: Array, default: () => [] },
  focus: { type: Object, default: null },
})
const emit = defineEmits(['focus-handled'])
const focusedStudentId = ref(null)

const rooms = ref([])
const roomId = ref(null)
const exams = ref([])
const examId = ref(null)
const history = ref([])
const historySearch = ref('')
const historyStatus = ref('')
const comparison = ref(null)
const undoStack = ref([])
const redoStack = ref([])
const batchMode = ref(false)
const editingActive = ref(false)
const batchSelection = ref([])
const pendingStudent = ref(null)
const inputWarnings = ref([])
const plan = ref(null)
const seed = ref(1)
const selected = ref(null)
const busy = ref(false)
const dirty = ref(false)
const teacher = ref(false)
const classroomOpen = ref(false)
const helpOpen = ref(false)
const showBadges = ref(['gender', 'vision', 'score', 'discipline'])
const findQuery = ref('')
const inspectorOpen = ref(true)
const inspectorTab = ref('score')
const generateDialog = ref(false)
const advancedSeedOpen = ref([])
const dragOverId = ref(null)
const rotationBase = ref(null)
const rotationExamId = ref(null)
const rotationHistoryIds = ref([])
const rotationKeepLocks = ref(true)
const rotationContext = ref(null)
const rotationReport = ref(null)
const rotationBaselineSoft = ref(null)
const rotationReportError = ref('')
const rotationRefreshing = ref(false)
const rotationSkippedLocks = ref([])
const rotationHighlight = ref('')
const rotationDetailsOpen = ref(false)
let rotationRequest = 0
let loadedClassId

const aiPreview = ref(null)
const aiFailure = ref('')
const aiRunning = ref(false)
const autoFallback = ref(false)
const aiProfiles = ref([])
const aiProfileId = ref(null)

const helpSteps = [
  { title: '准备班级和教室', description: '在「基础资料」中录入或导入学生，并在「教室管理」保存有可用座位的教室布局。回到智能排座，在顶部选择要排座的班级。' },
  { title: '新建方案', description: '点击「新建方案」，选择目标教室，按需指定成绩来源。点击「智能生成新方案」可按本地规则排座，点击「空白手动创建」可从空座位表开始。如选用「AI 排座」，请先核对待发送内容再确认。' },
  { title: '检查并调整座位', description: '将学生拖到空座可移座，拖到另一名学生的座位可互换。也可从右侧「待入座学生」拖人到空座。选中座位可锁定或解锁，调错可撤销或重做。' },
  { title: '保存或启用方案', description: '填写方案名称后可「保存草稿」继续编辑。检查座位和规则评分后点「确认启用」，方案会成为本班当前方案，原启用方案会自动归档。' },
  { title: '生成轮换草稿', description: '打开本班当前启用的方案，点击「生成轮换草稿」。可补选同班同教室的历史方案，并选择是否保留锁座。生成后先核对换位统计，再确认启用。' },
  { title: '导出座位表或投屏', description: '保存方案后切换学生视角或教师视角，点击「导出」选择 PNG、Excel 或 PDF。课堂上可点「课堂模式」全屏展示座位。' },
]
const helpTip = {
  title: '新建方案按钮不可用？',
  description: '先检查顶部是否已选择班级，以及该班是否有可用教室。若生成时提示座位不足，请增加可用座位或改选容量足够的教室。',
}

let dragFrom = null
let dragStudent = null

const scoreLevelLabels = ['A', 'B', 'C', 'D', 'E']

const oppositePodium = { front: 'back', back: 'front', left: 'right', right: 'left' }
const podium = computed(() => {
  const snapshot = plan.value?.snapshot
  if (!snapshot) return null
  const side = snapshot.podium_side ?? (snapshot.podium_front ? 'front' : 'back')
  return teacher.value ? oppositePodium[side] : side
})

const grid = computed(() => {
  if (!plan.value) return []
  const { snapshot, assignments } = plan.value
  const positions = new Map(snapshot.positions.map(item => [`${item.row}:${item.column}`, item]))
  const students = new Map(snapshot.students.map(item => [item.id, item]))
  const occupied = new Map(assignments.map(item => [item.position_id, item]))
  const cells = Array.from({ length: snapshot.rows * snapshot.columns }, (_, index) => {
    const row = Math.floor(index / snapshot.columns) + 1
    const column = (index % snapshot.columns) + 1
    const position = positions.get(`${row}:${column}`)
    const assignment = occupied.get(position?.id)
    return { row, column, position, assignment, student: students.get(assignment?.student_id) }
  })
  return teacher.value ? cells.reverse() : cells
})

const displayColumns = computed(() => {
  const count = plan.value?.snapshot.columns ?? 0
  const list = Array.from({ length: count }, (_, index) => index + 1)
  return teacher.value ? list.reverse() : list
})

const gridRows = computed(() => {
  const count = plan.value?.snapshot.columns ?? 0
  if (!count || !grid.value.length) return []
  const rows = []
  for (let offset = 0; offset < grid.value.length; offset += count) {
    const cells = grid.value.slice(offset, offset + count)
    rows.push({ row: cells[0].row, cells })
  }
  return rows
})

const classroomProjection = computed(() => {
  const snapshot = plan.value?.snapshot
  if (!snapshot || snapshot.class_id !== props.classId || loadedClassId !== props.classId) return null
  const { rows, columns, podium_side: podiumSide, podium_front: podiumFront } = snapshot
  const positions = snapshot.positions
    .filter(({ row, column }) => row > 0 && column > 0 && row <= rows && column <= columns)
    .map(({ id, row, column, kind }) => ({ id, row, column, kind }))
  const seats = new Map(positions.filter(item => item.kind === 'seat').map(item => [item.id, item]))
  const students = new Map(snapshot.students.map(item => [item.id, item.name]))
  const seatedStudents = new Map()
  for (const { position_id: positionId, student_id: id } of plan.value.assignments) {
    const position = seats.get(positionId)
    if (position && students.has(id) && !seatedStudents.has(id)) {
      seatedStudents.set(id, { id, name: students.get(id), positionId, row: position.row, column: position.column })
    }
  }
  return { rows, columns, podiumSide, podiumFront, positions, seatedStudents: [...seatedStudents.values()] }
})

function openClassroom(event) {
  if (busy.value || !classroomProjection.value?.seatedStudents.length) return
  event?.currentTarget?.focus?.()
  classroomOpen.value = true
}

const total = computed(() => (plan.value?.ratings ?? []).reduce((sum, item) => sum + item.score, 0))
const maximum = computed(() => (plan.value?.ratings ?? []).reduce((sum, item) => sum + item.maximum, 0))
const scorePercent = computed(() => (maximum.value ? Math.round((total.value / maximum.value) * 100) : 0))
const chosen = computed(() => grid.value.find(cell => cell.position?.id === selected.value))
const editable = computed(() => !!plan.value && (!plan.value.confirmed || editingActive.value))
const planStatus = item => (item.archived ? '已归档' : item.confirmed ? '已启用' : '草稿')
const planStatusTagType = item => (item.archived ? 'info' : item.confirmed ? 'success' : 'warning')

const filteredHistory = computed(() =>
  history.value.filter(
    item =>
      (!historyStatus.value || planStatus(item) === historyStatus.value) &&
      item.name.toLowerCase().includes(historySearch.value.trim().toLowerCase()),
  ),
)

const canGenerateRotation = item => !!item?.confirmed && !item.archived && !editingActive.value
const rotationHistory = computed(() => history.value.filter(item =>
  rotationBase.value && item.confirmed && item.id !== rotationBase.value.id &&
  item.classroom_id === rotationBase.value.snapshot.classroom_id &&
  (item.class_id ?? Number(props.classId)) === rotationBase.value.snapshot.class_id,
))
const rotationStatus = computed(() => ({
  improved: ['success', '轮换已改善'],
  not_improved: ['warning', '当前条件下未找到更优方案，已保留符合硬约束与软规则的合法排座方案'],
  not_comparable: ['info', '因名单、布局或规则变化，无法与原方案整班对比，已展示当前实测统计'],
  incomplete: ['warning', '当前为部分入座状态，全部入座后再评估整班轮换效果'],
})[rotationReport.value?.comparison_status])
const rotationHighlightedIds = computed(() => {
  const report = rotationReport.value
  if (rotationHighlight.value === 'back') return new Set(report?.consecutive_back_student_ids)
  if (rotationHighlight.value === 'repeat') {
    return new Set(report?.repeated_pairs.flatMap(pair => [pair.first_student_id, pair.second_student_id]))
  }
  return new Set()
})

const unseated = computed(() => {
  if (!plan.value) return []
  const occupied = new Set(plan.value.assignments.map(item => item.student_id))
  return plan.value.snapshot.students.filter(item => !occupied.has(item.id))
})

const matchedStudentIds = computed(() => {
  const result = new Set()
  if (plan.value && focusedStudentId.value != null) {
    result.add(Number(focusedStudentId.value))
  }
  const query = findQuery.value.trim().toLowerCase()
  if (query && plan.value) {
    for (const student of plan.value.snapshot.students) {
      if (student.name.toLowerCase().includes(query) || student.number.toLowerCase().includes(query)) {
        result.add(student.id)
      }
    }
  }
  return result
})

const comparisonChanges = computed(() => {
  if (!comparison.value || !plan.value) return []
  function positionsByStudent(value) {
    const positions = new Map(value.snapshot.positions.map(item => [item.id, item]))
    return new Map(
      value.assignments.map(item => {
        const position = positions.get(item.position_id)
        const room = value.snapshot.classroom_name
        return [item.student_id, position ? t('{0} · {1}排{2}座', room, position.row, position.column) : t('未入座')]
      }),
    )
  }
  const before = positionsByStudent(comparison.value)
  const after = positionsByStudent(plan.value)
  const students = new Map(
    [...comparison.value.snapshot.students, ...plan.value.snapshot.students].map(item => [item.id, item.name]),
  )
  return Array.from(students, ([id, name]) => ({
    id,
    name,
    before: before.get(id) ?? t('未入座'),
    after: after.get(id) ?? t('未入座'),
  })).filter(item => item.before !== item.after)
})

const comparedMovedIds = computed(() => new Set(comparisonChanges.value.map(item => item.id)))

defineExpose({
  isBusy: () => busy.value || classroomOpen.value,
  hasUnsavedChanges: () => dirty.value || busy.value,
  returnToList: backToList,
})

async function canLeave() {
  if (!dirty.value) return true
  return confirmAction('当前方案有未保存的调整，确定放弃修改吗？', {
    title: '未保存的方案',
    confirmText: '放弃修改',
    type: 'warning',
    danger: true,
  })
}

async function backToList() {
  if (busy.value || !plan.value) return
  if (!(await canLeave())) return
  setPlan(null)
}

async function run(action) {
  if (busy.value) return
  busy.value = true
  try {
    await action()
  } catch (error) {
    notifyError(error)
  } finally {
    busy.value = false
  }
}

function inputOptions() {
  return {
    classId: Number(props.classId),
    classroomId: Number(roomId.value),
    examId: examId.value ? Number(examId.value) : null,
  }
}

async function inspectInputs() {
  inputWarnings.value = []
  if (!props.classId || !roomId.value) return
  try {
    inputWarnings.value = await invoke('inspect_plan_inputs', inputOptions())
  } catch (error) {
    inputWarnings.value = [String(error)]
  }
}

async function loadHistory() {
  history.value = props.classId ? await invoke('list_plans', { classId: Number(props.classId) }) : []
}

function setPlan(value, changed = false, preserveRotation = false) {
  classroomOpen.value = false
  rotationRequest += 1
  rotationBase.value = null
  if (!preserveRotation) {
    rotationContext.value = null
    rotationReport.value = null
    rotationBaselineSoft.value = null
    rotationReportError.value = ''
    rotationRefreshing.value = false
    rotationSkippedLocks.value = []
    rotationHighlight.value = ''
    rotationDetailsOpen.value = false
  }
  plan.value = value
  dirty.value = changed
  selected.value = null
  undoStack.value = []
  redoStack.value = []
  batchMode.value = false
  batchSelection.value = []
  pendingStudent.value = null
  comparison.value = null
  editingActive.value = false
  dragOverId.value = null
  planNameError.value = ''
  focusedStudentId.value = null
  if (value) seed.value = value.seed
}

async function loadClass(autoOpen = false) {
  loadedClassId = props.classId
  rooms.value = []
  exams.value = []
  history.value = []
  inputWarnings.value = []
  roomId.value = null
  examId.value = null
  setPlan(null)
  if (!props.classId) return
  const id = Number(props.classId)
  const [allRooms, allExams] = await Promise.all([
    invoke('list_records', { resource: 'classrooms', classId: id }),
    invoke('list_exams', { classId: id }),
  ])
  rooms.value = allRooms.filter(item => item.active)
  exams.value = allExams
  roomId.value = (rooms.value.find(room => room.is_default) ?? rooms.value[0])?.id ?? null
  examId.value = exams.value.find(exam => exam.is_current && exam.rank_grading)?.id ?? null
  await Promise.all([loadHistory(), inspectInputs()])

  if (autoOpen && history.value.length) {
    const preferred =
      history.value.find(item => item.confirmed && !item.archived) ??
      history.value.find(item => !item.confirmed) ??
      history.value[0]
    if (preferred) {
      setPlan(await invoke('open_plan', { id: preferred.id }))
    }
  }
  await applyFocus(props.focus)
}

async function applyFocus(focus) {
  if (!focus || focus.target !== 'seating') return
  if (focus.classId != null && focus.classId !== props.classId) return
  if (loadedClassId !== props.classId) return
  let targetPlanId = focus.planId != null ? Number(focus.planId) : null
  if (targetPlanId == null && focus.studentId != null) {
    const active = history.value.find(item => item.confirmed && !item.archived) ?? history.value[0]
    targetPlanId = active?.id ?? null
  }
  if (targetPlanId != null && plan.value?.id !== targetPlanId) {
    if (history.value.some(item => item.id === targetPlanId)) {
      setPlan(await invoke('open_plan', { id: targetPlanId }))
    }
  }
  if (focus.studentId != null) {
    const sid = Number(focus.studentId)
    if (plan.value?.assignments.some(item => item.student_id === sid)) {
      focusedStudentId.value = sid
    } else if (plan.value) {
      notifyWarning('该学生暂未在当前方案中入座')
    }
  }
  emit('focus-handled', focus.token)
}

async function openHistoryItem(item) {
  if (!item || item.id === plan.value?.id) return
  if (!(await canLeave())) return
  await run(async () => {
    setPlan(await invoke('open_plan', { id: item.id }))
  })
}

function loadComparison(id) {
  if (!id) {
    comparison.value = null
    return
  }
  return run(async () => {
    comparison.value = await invoke('open_plan', { id: Number(id) })
  })
}

function readSeed() {
  const value = Number(seed.value)
  if (seed.value === '' || !Number.isInteger(value) || value < 0 || value > 4294967295) {
    throw new Error('排座种子须为 0 至 4294967295 之间的整数')
  }
  return value
}

function nextRandomSeed() {
  seed.value = Math.floor(Math.random() * 900000) + 1
}

async function generate(manual = false) {
  if (!roomId.value) {
    notifyWarning('请先选择可用教室')
    return
  }
  if (!(await canLeave())) return
  await run(async () => {
    setPlan(await invoke(manual ? 'new_manual_plan' : 'generate_plan', { ...inputOptions(), seed: readSeed() }), true)
    generateDialog.value = false
    notifySuccess(manual ? '已创建空白手动草稿，可从右侧待入座池安排学生' : '已生成智能排座草稿')
  })
}

async function openRotation(item) {
  if (!canGenerateRotation(item)) return
  await run(async () => {
    const base = item.snapshot ? item : await invoke('open_plan', { id: item.id })
    if (base.snapshot.class_id !== Number(props.classId)) return
    if (!canGenerateRotation(base)) {
      notifyWarning('请基于当前已启用的方案生成轮换草稿')
      return
    }
    const baseExam = base.snapshot.exam_id
    rotationExamId.value = baseExam == null || exams.value.some(exam => exam.id === baseExam) ? baseExam ?? null : null
    rotationKeepLocks.value = true
    rotationHistoryIds.value = []
    seed.value = base.seed
    rotationBase.value = base
  })
}

async function generateRotation() {
  const base = rotationBase.value
  if (!canGenerateRotation(base) || !(await canLeave())) return
  await run(async () => {
    const draft = await invoke('generate_rotation_plan', {
      basePlanId: base.id,
      historyPlanIds: rotationHistoryIds.value,
      examId: rotationExamId.value,
      keepLocks: rotationKeepLocks.value,
      seed: readSeed(),
    })
    if (draft.plan.snapshot.class_id !== Number(props.classId)) return
    const suffixLength = [...t('{0} · 轮换草稿', '')].length
    const name = [...draft.context.base_plan_name].slice(0, 100 - suffixLength).join('')
    draft.plan.name = t('{0} · 轮换草稿', name)
    setPlan(draft.plan, true)
    rotationContext.value = draft.context
    rotationReport.value = draft.report
    rotationBaselineSoft.value = draft.report.baseline_soft_score ?? null
    rotationReportError.value = ''
    rotationRefreshing.value = false
    rotationSkippedLocks.value = draft.skipped_locks
    inspectorTab.value = 'score'
    inspectorOpen.value = true
  })
}

function toggleRotationHighlight(kind) {
  rotationHighlight.value = rotationHighlight.value === kind ? '' : kind
}

async function refreshRotationReport() {
  if (!rotationContext.value) return
  const request = ++rotationRequest
  rotationReport.value = null
  rotationHighlight.value = ''
  rotationDetailsOpen.value = false
  rotationReportError.value = ''
  rotationRefreshing.value = true
  try {
    const report = await invoke('evaluate_rotation', { plan: plan.value, context: rotationContext.value })
    if (request === rotationRequest) {
      rotationReport.value = { ...report, baseline_soft_score: rotationBaselineSoft.value }
      rotationReportError.value = ''
      rotationRefreshing.value = false
    }
  } catch (error) {
    if (request === rotationRequest) {
      rotationReport.value = null
      rotationReportError.value = (error?.message ?? String(error)) || '统计暂不可用'
      rotationRefreshing.value = false
      notifyError(error)
    }
  }
}

async function regenerateCurrentPlan() {
  const args = { plan: plan.value, seed: readSeed() }
  if (rotationContext.value) {
    const draft = await invoke('regenerate_rotation_plan', { ...args, context: rotationContext.value })
    setPlan(draft.plan, true, true)
    rotationContext.value = draft.context
    rotationReport.value = draft.report
    rotationBaselineSoft.value = draft.report.baseline_soft_score ?? null
    rotationReportError.value = ''
    rotationRefreshing.value = false
  } else {
    setPlan(await invoke('regenerate_plan', args), true)
  }
}

async function shuffleBatch() {
  if (!plan.value || !editable.value) return
  nextRandomSeed()
  await run(async () => {
    await regenerateCurrentPlan()
    notifySuccess('已换一批重排，锁定座位保持原位')
  })
}

async function regenerate() {
  await run(async () => {
    await regenerateCurrentPlan()
    generateDialog.value = false
    notifySuccess('已重新生成，锁定座位保持原位')
  })
}

async function prepareAi(keepLocks) {
  if (!keepLocks && !roomId.value) {
    notifyWarning('请先选择可用教室')
    return
  }
  if (!keepLocks && !(await canLeave())) return
  await run(async () => {
    const prior = keepLocks ? plan.value : null
    const inputs = prior
      ? { classId: prior.snapshot.class_id, classroomId: prior.snapshot.classroom_id, examId: prior.snapshot.exam_id }
      : inputOptions()
    const preview = await invoke('prepare_ai', {
      ...inputs,
      seed: readSeed(),
      prior,
      profileId: aiProfileId.value,
    })
    generateDialog.value = false
    aiFailure.value = ''
    autoFallback.value = false
    aiPreview.value = preview
  })
}

function clearAi() {
  aiPreview.value = null
  aiFailure.value = ''
}

async function cancelAi() {
  const id = aiPreview.value?.id
  clearAi()
  if (!id) return
  try {
    await invoke('cancel_ai', { id })
    notifyInfo('已取消 AI 排座')
  } catch (error) {
    notifyError(error)
  }
}

async function applyFallback(id) {
  const reason = aiFailure.value
  clearAi()
  setPlan(await invoke('fallback_ai', { id }), true)
  notifyWarning(reason ? `${reason}。已改用本地智能排座生成草稿` : '已改用本地智能排座生成草稿')
}

async function confirmAi() {
  const id = aiPreview.value?.id
  if (!id || aiRunning.value) return
  await run(async () => {
    aiRunning.value = true
    try {
      const result = await invoke('run_ai', { id })
      if (aiPreview.value?.id !== id) return
      if (result.status === 'success') {
        clearAi()
        setPlan(result.plan, true)
        notifySuccess('AI 方案已通过本地硬约束校验')
      } else if (result.status === 'failed') {
        aiFailure.value = result.reason
        if (autoFallback.value) await applyFallback(id)
      } else {
        clearAi()
        notifyInfo('已取消 AI 排座')
      }
    } catch (error) {
      if (aiPreview.value?.id === id) clearAi()
      throw error
    } finally {
      aiRunning.value = false
    }
  })
}

function manualFallback() {
  const id = aiPreview.value?.id
  if (id && aiFailure.value) return run(() => applyFallback(id))
}

onBeforeUnmount(() => {
  rotationRequest += 1
  const id = aiPreview.value?.id
  if (id) void invoke('cancel_ai', { id }).catch(() => {})
})

async function adjust(adjustment) {
  await run(async () => {
    const previous = { ...plan.value }
    plan.value = await invoke('adjust_plan', { plan: previous, adjustment, editingActive: editingActive.value })
    undoStack.value.push(previous)
    redoStack.value = []
    selected.value = adjustment.to ?? adjustment.position ?? null
    dirty.value = true
    void refreshRotationReport()
  })
}

function restoreAdjustment(from, to) {
  const previous = from.pop()
  if (!previous) return
  to.push({ ...plan.value })
  plan.value = { ...previous, name: plan.value.name }
  selected.value = null
  batchSelection.value = []
  dirty.value = true
  void refreshRotationReport()
}

function chooseCell(cell) {
  const id = cell.position?.id
  if (busy.value || !editable.value || cell.position?.kind !== 'seat') return
  if (batchMode.value) {
    if (cell.assignment) {
      batchSelection.value = batchSelection.value.includes(id)
        ? batchSelection.value.filter(item => item !== id)
        : [...batchSelection.value, id]
    }
    return
  }
  if (pendingStudent.value && !cell.assignment) {
    adjust({ kind: 'place', student_id: pendingStudent.value, position: id })
    pendingStudent.value = null
    return
  }
  if (selected.value === id) {
    selected.value = null
    return
  }
  if (chosen.value?.assignment) {
    adjust({ kind: 'move', from: selected.value, to: id })
    return
  }
  if (cell.assignment) selected.value = id
}

function startDrag(event, cell) {
  if (!cell.assignment || cell.assignment.locked) return
  dragFrom = cell.position.id
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('text/plain', String(dragFrom))
}

function startStudentDrag(event, student) {
  dragStudent = student.id
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('text/plain', String(student.id))
}

function onDragOver(event, cell) {
  if (!editable.value || cell.position?.kind !== 'seat') return
  if (dragStudent != null && cell.assignment) return
  if (dragFrom != null && dragFrom === cell.position.id) return
  event.preventDefault()
  dragOverId.value = cell.position.id
}

function onDragLeave(cell) {
  if (dragOverId.value === cell.position?.id) dragOverId.value = null
}

function drop(event, cell) {
  event.preventDefault()
  dragOverId.value = null
  if (dragStudent != null && !cell.assignment && cell.position.kind === 'seat') {
    adjust({ kind: 'place', student_id: dragStudent, position: cell.position.id })
  }
  if (dragFrom != null && dragFrom !== cell.position.id && cell.position.kind === 'seat') {
    adjust({ kind: 'move', from: dragFrom, to: cell.position.id })
  }
  dragFrom = null
  dragStudent = null
}

function clearDragState() {
  dragFrom = null
  dragStudent = null
  dragOverId.value = null
}

const planNameError = ref('')

function validatePlanName() {
  const trimmed = (plan.value?.name ?? '').trim()
  if (!trimmed || [...trimmed].length > 100) {
    planNameError.value = '请填写 1 至 100 个字符的方案名称'
    notifyError(planNameError.value)
    return false
  }
  planNameError.value = ''
  return true
}

async function save(confirm) {
  if (!validatePlanName()) return
  if (confirm && rotationContext.value && !rotationReport.value) {
    notifyWarning('轮换统计暂不可用，请重试刷新后再确认启用')
    return
  }
  if (confirm) {
    const ok = await confirmAction('确认后这份方案将设为本班「已启用」方案，原已启用方案会自动归档。确定继续吗？', {
      title: '确认启用方案',
      confirmText: '确认启用',
      type: 'info',
    })
    if (!ok) return
  }
  await run(async () => {
    const args = { plan: plan.value, confirm }
    if (confirm && rotationContext.value) {
      args.expectedActive = { id: rotationContext.value.base_plan_id, revision: rotationContext.value.base_plan_revision }
    }
    setPlan(await invoke('save_plan', args), false, !confirm && !!rotationContext.value)
    if (!confirm && !rotationReport.value) void refreshRotationReport()
    await loadHistory()
    notifySuccess(confirm ? '方案已确认启用' : '草稿已保存')
  })
}

async function activate(id = plan.value?.id, openAfter = true) {
  if (!id) return
  const ok = await confirmAction('重新启用这份方案并归档同班当前方案？', {
    title: '重新启用方案',
    confirmText: '确认启用',
    type: 'info',
  })
  if (!ok) return
  await run(async () => {
    const activated = await invoke('activate_plan', { id })
    if (openAfter) setPlan(activated)
    await loadHistory()
    notifySuccess('方案已重新启用')
  })
}

async function saveActive() {
  if (!validatePlanName()) return
  const ok = await confirmAction('将当前调整直接保存到已启用的方案中？', {
    title: '保存启用方案调整',
    confirmText: '保存调整',
    type: 'warning',
  })
  if (!ok) return
  await run(async () => {
    setPlan(await invoke('save_active_plan', { plan: plan.value }))
    await loadHistory()
    notifySuccess('已保存当前启用方案的调整')
  })
}

async function cancelActiveEdit() {
  if (!(await canLeave())) return
  await run(async () => {
    setPlan(await invoke('open_plan', { id: plan.value.id }))
  })
}

async function copy(id = plan.value?.id) {
  if (!id) return
  await run(async () => {
    setPlan(await invoke('copy_plan', { id }))
    await loadHistory()
    notifySuccess('已复制为可编辑草稿')
  })
}

async function exportFile(format) {
  if (!plan.value?.id || dirty.value) {
    notifyWarning('请先保存当前方案后再导出')
    return
  }
  await run(async () => {
    const options = { id: plan.value.id, teacher: teacher.value }
    let saved
    if (format === 'xlsx') {
      saved = await invoke('export_plan_workbook', { ...options, locale: locale.value })
    } else {
      const sheet = await invoke('plan_export_sheet', options)
      saved = await invoke('export_plan_image', await renderPlan(sheet, format), {
        headers: { 'x-classmatehub-locale': locale.value },
      })
    }
    if (saved) notifySuccess(t('座位表已导出（{0}）', t(options.teacher ? '教师版' : '学生版')))
  })
}

function studentScoreBadge(student) {
  if (!student) return ''
  if (student.score_level != null && scoreLevelLabels[student.score_level]) return scoreLevelLabels[student.score_level]
  if (student.score_rank != null) return `#${student.score_rank}`
  return ''
}

function formatTime(value) {
  return formatLocalTime(value)
}

function cellLabel(cell) {
  const label = t('第 {0} 排第 {1} 座', cell.row, cell.column)
  const content = cell.student?.name ?? t({ seat: '空座', aisle: '过道', unavailable: '不可用' }[cell.position?.kind] ?? '未设置')
  return t('{0}，{1}', label, content) + (cell.assignment?.locked ? t('（锁定）') : '')
}

watch(findQuery, value => {
  if (value.trim()) focusedStudentId.value = null
})

watch(
  () => props.focus,
  focus => {
    if (focus && !busy.value && loadedClassId === props.classId) {
      void run(() => applyFocus(focus))
    }
  },
)

watch([() => props.classId, busy], () => {
  if (props.classId === loadedClassId) return
  classroomOpen.value = false
  helpOpen.value = false
  if (!busy.value) void run(() => loadClass(false))
})

onMounted(() =>
  run(async () => {
    await loadClass(false)
    try {
      const view = await invoke('list_ai_profiles')
      aiProfiles.value = view.profiles.filter(item => item.profile.active).map(item => item.profile)
      aiProfileId.value = view.default_id
    } catch {
      aiProfiles.value = []
    }
  }),
)
</script>

<template>
  <div class="seating-page">
    <div v-if="!classId" class="page-container">
      <div class="page-card">
        <ElEmpty :description="t('请先在基础资料中创建班级，或在顶部选择一个班级')">
          <ElButton :icon="QuestionFilled" aria-haspopup="dialog" @click="helpOpen = true">{{ t('帮助') }}</ElButton>
        </ElEmpty>
      </div>
    </div>

    <template v-else>
      <div class="seating-toolbar">
        <div class="toolbar-left">
          <template v-if="plan">
            <ElButton size="small" text :icon="ArrowLeft" :disabled="busy" @click="backToList">{{ t('返回') }}</ElButton>
            <span class="toolbar-divider" aria-hidden="true"></span>
            <div v-if="editable" class="plan-name-wrap">
              <span class="form-label is-required">{{ t('方案名称') }}</span>
              <ElInput
                :model-value="plan.name"
                size="small"
                maxlength="100"
                :disabled="busy"
                :aria-label="t('方案名称')"
                :placeholder="t('请输入方案名称（必填）')"
                :class="{ 'is-field-error': !!planNameError }"
                style="width: 200px"
                @update:model-value="plan.name = $event; dirty = true; if ($event.trim()) planNameError = ''"
              />
            </div>
            <strong v-else class="plan-title">{{ plan.name }}</strong>
            <span class="plan-status-inline" :class="`is-${planStatusTagType(plan)}`">
              <i aria-hidden="true"></i>{{ t(planStatus(plan)) }}
            </span>
            <span v-if="dirty" class="plan-status-inline is-warning">
              <i aria-hidden="true"></i>{{ t('未保存') }}
            </span>
            <span class="plan-meta">
              {{ plan.source === 'ai' ? t('AI 排座') : t('智能排座') }} · {{ plan.snapshot.classroom_name }}
            </span>
          </template>
          <template v-else>
            <strong class="plan-title">{{ t('排座方案列表') }}</strong>
            <span class="plan-meta">{{ t('共') }} {{ history.length }} {{ t('份方案') }}</span>
          </template>
        </div>

        <div class="toolbar-right">
          <ElButton size="small" text :icon="QuestionFilled" aria-haspopup="dialog" @click="helpOpen = true">{{ t('帮助') }}</ElButton>
          <template v-if="plan">
            <ElButton size="small" :disabled="busy || !classroomProjection?.seatedStudents.length" @click="openClassroom">
              {{ t('课堂模式') }}
            </ElButton>
            <ElButton size="small" :icon="Plus" :disabled="busy || !rooms.length" @click="generateDialog = true">{{ t('新建方案') }}</ElButton>
            <span class="toolbar-divider" aria-hidden="true"></span>
            <template v-if="editable && !editingActive">
              <ElTooltip :content="t('随机更换排座种子重新生成，保持已锁定的座位不动')" placement="bottom">
                <ElButton size="small" :icon="Refresh" :loading="busy" @click="shuffleBatch">{{ t('换一批') }}</ElButton>
              </ElTooltip>
              <ElButton size="small" :icon="MagicStick" :disabled="busy" @click="prepareAi(true)">{{ t('AI 重排') }}</ElButton>
              <ElButton size="small" :loading="busy" @click="save(false)">{{ t('保存草稿') }}</ElButton>
              <ElButton size="small" type="primary" :loading="busy" :disabled="!plan.assignments.length || (!!rotationContext && !rotationReport)" @click="save(true)">
                {{ t('确认启用') }}
              </ElButton>
            </template>
            <template v-else-if="editingActive">
              <ElButton size="small" :disabled="busy" @click="cancelActiveEdit">{{ t('取消编辑') }}</ElButton>
              <ElButton size="small" type="primary" :loading="busy" :disabled="!dirty || !plan.assignments.length" @click="saveActive">
                {{ t('保存调整') }}
              </ElButton>
            </template>
            <template v-else>
              <ElButton v-if="canGenerateRotation(plan)" size="small" :icon="Refresh" :disabled="busy" @click="openRotation(plan)">
                {{ t('生成轮换草稿') }}
              </ElButton>
              <ElButton v-if="plan.id" size="small" :icon="CopyDocument" :disabled="busy || dirty" @click="copy()">{{ t('复制为草稿') }}</ElButton>
              <ElButton v-if="plan.confirmed && !plan.archived" size="small" type="primary" :disabled="busy" @click="editingActive = true">
                {{ t('编辑已启用方案') }}
              </ElButton>
              <ElButton v-if="plan.archived" size="small" type="primary" :loading="busy" @click="activate()">{{ t('重新启用') }}</ElButton>
            </template>

            <ElDropdown trigger="click" :disabled="busy || dirty || !plan.id" @command="exportFile">
              <ElButton size="small" :icon="Download" :disabled="busy || dirty || !plan.id">
                {{ t('导出') }}<ElIcon class="el-icon--right"><ArrowDown /></ElIcon>
              </ElButton>
              <template #dropdown>
                <ElDropdownMenu>
                  <ElDropdownItem command="png">{{ t('导出 PNG 图片（') }}{{ teacher ? t('教师版') : t('学生版') }}）</ElDropdownItem>
                  <ElDropdownItem command="xlsx">{{ t('导出 Excel 表格（') }}{{ teacher ? t('教师版') : t('学生版') }}）</ElDropdownItem>
                  <ElDropdownItem command="pdf">{{ t('导出横向 A4 PDF（') }}{{ teacher ? t('教师版') : t('学生版') }}）</ElDropdownItem>
                </ElDropdownMenu>
              </template>
            </ElDropdown>
            <ElButton size="small" text @click="inspectorOpen = !inspectorOpen">
              {{ inspectorOpen ? t('收起侧栏') : t('展开侧栏') }}
            </ElButton>
          </template>
          <template v-else>
            <ElButton v-if="rooms.length && history.length" size="small" :loading="busy" @click="generate(false)">{{ t('一键智能排座') }}</ElButton>
            <ElButton size="small" type="primary" :icon="Plus" :disabled="busy || !rooms.length" @click="generateDialog = true">{{ t('新建方案') }}</ElButton>
          </template>
        </div>
      </div>

      <div class="seating-workspace" :class="{ 'no-inspector': !plan || !inspectorOpen }">
        <div class="canvas-pane" :class="{ 'is-plan': !!plan }">
          <div v-if="!plan && history.length" class="plan-list-wrap">
            <ElAlert
              v-if="inputWarnings.length"
              type="warning"
              show-icon
              :closable="false"
              :title="t('生成前数据检查提醒')"
              style="margin-bottom: 12px"
            >
              <ul class="warn-list">
                <li v-for="warning in inputWarnings" :key="warning">{{ localizeMessage(warning) }}</li>
              </ul>
            </ElAlert>

            <div class="page-card plan-list-card">
              <div class="filter-bar">
                <ElInput
                  v-model="historySearch"
                  clearable
                  :aria-label="t('搜索方案名称')"
                  :placeholder="t('搜索方案名称')"
                  :prefix-icon="Search"
                  style="width: 240px"
                />
                <ElRadioGroup v-model="historyStatus">
                  <ElRadioButton value="">{{ t('全部') }}</ElRadioButton>
                  <ElRadioButton value="已启用">{{ t('已启用') }}</ElRadioButton>
                  <ElRadioButton value="草稿">{{ t('草稿') }}</ElRadioButton>
                  <ElRadioButton value="已归档">{{ t('已归档') }}</ElRadioButton>
                </ElRadioGroup>
              </div>

              <ElTable
                v-if="filteredHistory.length"
                :data="filteredHistory"
                stripe
                border
                style="width: 100%"
                row-class-name="plan-list-row"
                @row-dblclick="openHistoryItem"
              >
                <ElTableColumn type="index" :label="t('序号')" width="70" />
                <ElTableColumn :label="t('方案名称')" min-width="220">
                  <template #default="{ row }">
                    <button type="button" class="plan-name-link" :disabled="busy" @click="openHistoryItem(row)">
                      {{ row.name }}
                    </button>
                  </template>
                </ElTableColumn>
                <ElTableColumn :label="t('状态')" width="110" align="center">
                  <template #default="{ row }">
                    <ElTag :type="planStatusTagType(row)" effect="light" size="small">{{ t(planStatus(row)) }}</ElTag>
                  </template>
                </ElTableColumn>
                <ElTableColumn :label="t('排座方式')" width="120" align="center">
                  <template #default="{ row }">
                    <ElTag :type="row.source === 'ai' ? 'primary' : 'info'" effect="plain" size="small">
                      {{ row.source === 'ai' ? t('AI 排座') : t('智能排座') }}
                    </ElTag>
                  </template>
                </ElTableColumn>
                <ElTableColumn :label="t('更新时间')" width="175">
                  <template #default="{ row }">{{ formatTime(row.updated_at) }}</template>
                </ElTableColumn>
                <ElTableColumn :label="t('操作')" width="270" fixed="right">
                  <template #default="{ row }">
                    <div class="action-group plan-row-actions">
                      <ElButton size="small" type="primary" plain :disabled="busy" @click="openHistoryItem(row)">{{ t('打开') }}</ElButton>
                      <ElButton v-if="row.archived" size="small" :disabled="busy" @click="activate(row.id, false)">{{ t('重新启用') }}</ElButton>
                      <ElButton v-if="canGenerateRotation(row)" size="small" :disabled="busy" @click="openRotation(row)">{{ t('生成轮换') }}</ElButton>
                      <ElButton size="small" :disabled="busy" @click="copy(row.id)">{{ t('复制为草稿') }}</ElButton>
                    </div>
                  </template>
                </ElTableColumn>
              </ElTable>
              <ElEmpty v-else :description="t('暂无符合条件的排座方案')" />
            </div>
          </div>

          <div v-else-if="!plan" class="empty-canvas page-card">
            <ElEmpty :description="rooms.length ? t('当前班级还没有排座方案，点击下方按钮立即生成') : t('当前班级暂无可用教室，请先在「基础资料 → 教室管理」配置布局')">
              <div v-if="rooms.length" class="empty-actions">
                <ElButton type="primary" size="large" :loading="busy" @click="generate(false)">{{ t('一键智能排座') }}</ElButton>
                <ElButton size="large" :disabled="busy" @click="generate(true)">{{ t('空白手动排座') }}</ElButton>
                <ElButton size="large" :disabled="busy" @click="generateDialog = true">{{ t('更多排座选项') }}</ElButton>
              </div>
            </ElEmpty>
            <ElAlert
              v-if="inputWarnings.length"
              type="warning"
              show-icon
              :closable="false"
              :title="t('生成前数据检查提醒')"
              style="margin-top: 16px; max-width: 560px"
            >
              <ul class="warn-list">
                <li v-for="warning in inputWarnings" :key="warning">{{ localizeMessage(warning) }}</li>
              </ul>
            </ElAlert>
          </div>

          <template v-else>
            <div class="canvas-subbar">
              <div class="subbar-left">
                <template v-if="editable">
                  <ElTooltip :content="t('撤销上一步调座')" placement="top">
                    <ElButton size="small" :icon="Back" :disabled="busy || !undoStack.length" @click="restoreAdjustment(undoStack, redoStack)">
                      {{ t('撤销') }}
                    </ElButton>
                  </ElTooltip>
                  <ElTooltip :content="t('重做')" placement="top">
                    <ElButton size="small" :icon="Right" :disabled="busy || !redoStack.length" @click="restoreAdjustment(redoStack, undoStack)">
                      {{ t('重做') }}
                    </ElButton>
                  </ElTooltip>
                  <ElButton
                    size="small"
                    :type="batchMode ? 'primary' : 'default'"
                    :plain="!batchMode"
                    :disabled="busy"
                    @click="batchMode = !batchMode; batchSelection = []; selected = null"
                  >
                    {{ batchMode ? t('退出多选 ({0})', batchSelection.length) : t('多选锁座') }}
                  </ElButton>
                  <template v-if="batchMode">
                    <ElButton size="small" :icon="Lock" :disabled="busy || !batchSelection.length" @click="adjust({ kind: 'batch_lock', positions: batchSelection, locked: true })">
                      {{ t('批量锁定') }}
                    </ElButton>
                    <ElButton size="small" :icon="Unlock" :disabled="busy || !batchSelection.length" @click="adjust({ kind: 'batch_lock', positions: batchSelection, locked: false })">
                      {{ t('批量解锁') }}
                    </ElButton>
                  </template>
                </template>
                <ElInput
                  v-model="findQuery"
                  size="small"
                  clearable
                  :aria-label="t('快速找人（姓名／学号）')"
                  :placeholder="t('快速找人（姓名／学号）')"
                  :prefix-icon="Search"
                  style="width: 185px"
                />
                <ElTag v-if="findQuery.trim()" size="small" :type="matchedStudentIds.size ? 'success' : 'info'">
                  {{ t('命中') }} {{ matchedStudentIds.size }} {{ t('人') }}
                </ElTag>
              </div>

              <div class="subbar-right">
                <ElPopover placement="bottom-end" :width="210" trigger="click">
                  <template #reference>
                    <ElButton size="small" :icon="Setting">{{ t('座位标签') }}</ElButton>
                  </template>
                  <div class="badge-popover">
                    <p class="form-hint" style="margin-bottom: 8px">{{ t('在座位卡上显示调座参考特征：') }}</p>
                    <ElCheckboxGroup v-model="showBadges" class="badge-checks">
                      <ElCheckbox value="gender">{{ t('性别（男／女）') }}</ElCheckbox>
                      <ElCheckbox value="vision">{{ t('视力关注（近视）') }}</ElCheckbox>
                      <ElCheckbox value="score">{{ t('成绩等级／排名') }}</ElCheckbox>
                      <ElCheckbox value="discipline">{{ t('纪律关注') }}</ElCheckbox>
                    </ElCheckboxGroup>
                  </div>
                </ElPopover>
                <ElTooltip :content="t('导出座位表时同步采用当前选择的视角')" placement="top">
                  <ElRadioGroup v-model="teacher" size="small">
                    <ElRadioButton :value="false">{{ t('学生视角') }}</ElRadioButton>
                    <ElRadioButton :value="true">{{ t('教师视角') }}</ElRadioButton>
                  </ElRadioGroup>
                </ElTooltip>
              </div>
            </div>

            <div v-if="editable && chosen?.assignment" class="seat-context-bar">
              <span>
                {{ t('已选中：') }}<strong>{{ chosen.student?.name }}</strong>{{ t('（第') }} {{ chosen.row }} {{ t('排第') }} {{ chosen.column }} {{ t('座）') }}
                <span class="form-hint">{{ t('· 点击另一座位可移座或互换') }}</span>
              </span>
              <div class="action-group">
                <ElButton
                  size="small"
                  :icon="chosen.assignment.locked ? Unlock : Lock"
                  :disabled="busy"
                  @click="adjust({ kind: 'lock', position: selected })"
                >
                  {{ chosen.assignment.locked ? t('解除锁定') : t('锁定座位') }}
                </ElButton>
                <ElButton
                  size="small"
                  type="danger"
                  plain
                  :disabled="busy || chosen.assignment.locked"
                  @click="adjust({ kind: 'clear', position: selected })"
                >
                  {{ t('移回待入座') }}
                </ElButton>
                <ElButton size="small" text @click="selected = null">{{ t('取消选中') }}</ElButton>
              </div>
            </div>

            <ElAlert
              v-if="plan.snapshot.warnings.length"
              type="warning"
              show-icon
              :closable="false"
              style="margin-bottom: 10px"
            >
              <template #title>
                {{ t('快照规则提示（') }}{{ plan.snapshot.warnings.length }} {{ t('条）：') }}{{ plan.snapshot.warnings.map(localizeMessage).join(t('；')) }}
              </template>
            </ElAlert>

            <div class="canvas-board studio-stage">
              <div v-if="podium === 'front'" class="podium">{{ t('讲台') }}</div>
              <div class="layout-scroll seating-scroll" :aria-label="t('排座网格')">
                <div class="layout-body">
                  <div v-if="podium === 'left'" class="podium podium-side">{{ t('讲台') }}</div>
                  <div
                    class="seat-grid"
                    :style="{ gridTemplateColumns: `52px repeat(${plan.snapshot.columns}, minmax(104px, 1fr))` }"
                  >
                    <div class="seat-axis-corner">{{ t('排 \\ 列') }}</div>
                    <div v-for="col in displayColumns" :key="`col-${col}`" class="seat-axis-header">{{ col }}</div>

                    <template v-for="entry in gridRows" :key="`row-${entry.row}`">
                      <div class="seat-axis-header seat-axis-row">{{ entry.row }}</div>
                      <template v-for="cell in entry.cells" :key="`${cell.row}:${cell.column}`">
                        <button
                          v-if="cell.position?.kind === 'seat'"
                          type="button"
                          class="seat-card"
                          :class="{
                            occupied: !!cell.student,
                            vacant: !cell.student,
                            locked: !!cell.assignment?.locked,
                            chosen: selected === cell.position.id || batchSelection.includes(cell.position.id),
                            'drag-over': dragOverId === cell.position.id,
                            highlighted: !!cell.student && matchedStudentIds.has(cell.student.id),
                            'rotation-highlighted': !!cell.student && rotationHighlightedIds.has(cell.student.id),
                            moved: !!cell.student && comparedMovedIds.has(cell.student.id),
                          }"
                          :aria-label="cellLabel(cell)"
                          :disabled="busy || !editable"
                          :draggable="!busy && editable && !!cell.assignment && !cell.assignment.locked"
                          @click="chooseCell(cell)"
                          @dragstart="startDrag($event, cell)"
                          @dragenter.prevent="onDragOver($event, cell)"
                          @dragover="onDragOver($event, cell)"
                          @dragleave="onDragLeave(cell)"
                          @drop="drop($event, cell)"
                          @dragend="clearDragState"
                        >
                          <span v-if="cell.assignment?.locked" class="lock-pill" :title="t('已锁定')">🔒</span>
                          <div class="seat-student-name">
                            {{ cell.student?.name ?? t('空座') }}
                          </div>
                          <div v-if="teacher && cell.student" class="seat-student-no">{{ cell.student.number }}</div>
                          <div v-if="cell.student && showBadges.length" class="seat-badges">
                            <span
                              v-if="showBadges.includes('gender') && cell.student.gender != null"
                              class="micro-badge"
                              :class="cell.student.gender ? 'badge-boy' : 'badge-girl'"
                            >
                              {{ cell.student.gender ? t('男') : t('女') }}
                            </span>
                            <span v-if="showBadges.includes('vision') && cell.student.poor_vision" class="micro-badge badge-vision">
                              {{ t('近视') }}
                            </span>
                            <span
                              v-if="showBadges.includes('score') && studentScoreBadge(cell.student)"
                              class="micro-badge badge-score"
                            >
                              {{ studentScoreBadge(cell.student) }}
                            </span>
                            <span
                              v-if="showBadges.includes('discipline') && cell.student.discipline_attention"
                              class="micro-badge badge-discipline"
                            >
                              {{ t('关注') }}
                            </span>
                          </div>
                        </button>
                        <div v-else-if="cell.position" class="seat-nonseat" :class="cell.position.kind">
                          {{ cell.position.kind === 'aisle' ? t('过道') : t('不可用') }}
                        </div>
                        <div v-else class="seat-nonseat empty-slot" aria-hidden="true"></div>
                      </template>
                    </template>
                  </div>
                  <div v-if="podium === 'right'" class="podium podium-side">{{ t('讲台') }}</div>
                </div>
              </div>
              <div v-if="podium === 'back'" class="podium">{{ t('讲台') }}</div>
            </div>
          </template>
        </div>

        <aside v-if="plan && inspectorOpen" class="inspector-pane">
          <ElTabs v-model="inspectorTab" class="inspector-tabs">
            <ElTabPane :label="t('评分与待入座')" name="score">
              <section v-if="rotationContext" class="rotation-summary">
                <strong>{{ t('轮换统计概览') }}</strong>
                <template v-if="rotationReport">
                  <ElAlert v-if="rotationStatus" :type="rotationStatus[0]" :title="t(rotationStatus[1])"
                    :class="{ 'rotation-incomplete': rotationReport.comparison_status === 'incomplete' }"
                    show-icon :closable="false" />
                  <dl class="rotation-metrics">
                    <div>
                      <dt>{{ t('换位人数') }}</dt>
                      <dd>{{ t('{0} / {1} 人', rotationReport.changed_count, rotationReport.comparable_students) }}</dd>
                    </div>
                    <div>
                      <dt>{{ t('连续后排') }}</dt>
                      <dd>
                        <ElButton text size="small" :disabled="!rotationReport.consecutive_back_count"
                          :aria-pressed="rotationHighlight === 'back'" @click="toggleRotationHighlight('back')">
                          {{ t('{0} 人', rotationReport.consecutive_back_count) }}
                        </ElButton>
                      </dd>
                    </div>
                    <div>
                      <dt>{{ t('重复同桌') }}</dt>
                      <dd>
                        <ElButton text size="small" :disabled="!rotationReport.repeated_deskmate_pairs"
                          :aria-pressed="rotationHighlight === 'repeat'" @click="toggleRotationHighlight('repeat')">
                          {{ t('{0} 对 / 累计 {1} 次', rotationReport.repeated_deskmate_pairs, rotationReport.repeated_deskmate_occurrences) }}
                        </ElButton>
                      </dd>
                    </div>
                    <div v-if="rotationReport.seated_count < rotationReport.total_students || rotationReport.new_student_count">
                      <dt>{{ t('已入座 / 应入座') }}</dt>
                      <dd>{{ t('{0} / {1} 人', rotationReport.seated_count, rotationReport.total_students) }}</dd>
                    </div>
                    <div v-if="rotationReport.new_student_count">
                      <dt>{{ t('基准方案未入座') }}</dt>
                      <dd>{{ t('{0} 人', rotationReport.new_student_count) }}</dd>
                    </div>
                    <div v-if="rotationReport.baseline_soft_score != null">
                      <dt>{{ t('当前软规则得分 / 普通排座底线') }}</dt>
                      <dd>{{ rotationReport.current_soft_score }} / {{ rotationReport.baseline_soft_score }}</dd>
                    </div>
                  </dl>
                  <details v-if="rotationReport.repeated_pairs.length" :open="rotationDetailsOpen" @toggle="rotationDetailsOpen = $event.target.open">
                    <summary>{{ t('重复同桌明细') }}</summary>
                    <ul class="warn-list">
                      <li v-for="pair in rotationReport.repeated_pairs" :key="`${pair.first_student_id}:${pair.second_student_id}`">
                        {{ t('{0} 与 {1} · {2} 次', pair.first_name, pair.second_name, pair.count) }}
                      </li>
                    </ul>
                  </details>
                </template>
                <ElAlert v-else-if="rotationRefreshing" type="info" :title="t('正在更新轮换统计…')" show-icon :closable="false" />
                <ElAlert v-else type="warning" :title="t('统计暂不可用')" show-icon :closable="false">
                  <p v-if="rotationReportError" class="form-hint" style="margin: 0 0 8px">{{ localizeMessage(rotationReportError) }}</p>
                  <ElButton size="small" type="primary" plain :disabled="busy" @click="refreshRotationReport">{{ t('重试统计') }}</ElButton>
                </ElAlert>
                <ElAlert v-if="rotationSkippedLocks.length" type="warning" :title="t('已跳过失效锁座')" show-icon :closable="false">
                  <ul class="warn-list">
                    <li v-for="(item, index) in rotationSkippedLocks" :key="index">{{ localizeMessage(item) }}</li>
                  </ul>
                </ElAlert>
                <p v-if="plan.id" class="form-hint">{{ t('轮换统计仅在本次编辑会话中保留，重新打开后将按普通草稿显示') }}</p>
              </section>
              <div v-if="plan && editable && unseated.length" class="unseated-box">
                <div class="box-title">
                  <strong>{{ t('待入座学生') }}</strong>
                  <ElTag type="warning" size="small" round>{{ unseated.length }} {{ t('人') }}</ElTag>
                </div>
                <p class="form-hint">{{ t('拖动或先点击学生再点击空座即可入座。') }}</p>
                <div class="unseated-chips">
                  <button
                    v-for="student in unseated"
                    :key="student.id"
                    type="button"
                    class="student-chip"
                    :class="{ active: pendingStudent === student.id }"
                    :disabled="busy || batchMode"
                    draggable="true"
                    @click="pendingStudent = pendingStudent === student.id ? null : student.id; selected = null"
                    @dragstart="startStudentDrag($event, student)"
                    @dragend="clearDragState"
                  >
                    {{ student.name }}
                  </button>
                </div>
              </div>

              <template v-if="plan">
                <div class="score-summary">
                  <div class="score-head">
                    <span>{{ t('综合规则得分') }}</span>
                    <strong v-if="maximum">{{ total }} / {{ maximum }}</strong>
                    <span v-else class="form-hint">{{ t('暂无软规则评分') }}</span>
                  </div>
                  <ElProgress v-if="maximum" :percentage="scorePercent" :stroke-width="8" />
                </div>

                <div v-if="plan.ratings.length" class="rating-list">
                  <div v-for="(rating, index) in plan.ratings" :key="index" class="rating-row">
                    <div class="rating-label">
                      <span>{{ rating.label }}</span>
                      <strong>{{ rating.maximum ? `${rating.score}/${rating.maximum}` : t('无数据') }}</strong>
                    </div>
                    <ElProgress
                      v-if="rating.maximum"
                      :percentage="Math.round((rating.score / rating.maximum) * 100)"
                      :show-text="false"
                      :stroke-width="5"
                    />
                  </div>
                </div>
                <ElEmpty v-else :image-size="56" :description="t('当前方案无软规则评分项')" />
              </template>
              <ElEmpty v-else :image-size="60" :description="t('打开或生成方案后查看实时评分')" />
            </ElTabPane>

            <ElTabPane :label="t('方案历史 ({0})', history.length)" name="history">
              <div class="history-filters">
                <ElInput v-model="historySearch" size="small" clearable :aria-label="t('搜索方案名称')" :placeholder="t('搜索方案名称')" :prefix-icon="Search" />
                <ElRadioGroup v-model="historyStatus" size="small">
                  <ElRadioButton value="">{{ t('全部') }}</ElRadioButton>
                  <ElRadioButton value="已启用">{{ t('已启用') }}</ElRadioButton>
                  <ElRadioButton value="草稿">{{ t('草稿') }}</ElRadioButton>
                  <ElRadioButton value="已归档">{{ t('归档') }}</ElRadioButton>
                </ElRadioGroup>
              </div>
              <div v-if="filteredHistory.length" class="history-list">
                <button
                  v-for="item in filteredHistory"
                  :key="item.id"
                  type="button"
                  class="history-card"
                  :class="{ current: plan?.id === item.id }"
                  :disabled="busy"
                  @click="openHistoryItem(item)"
                >
                  <div class="history-card-top">
                    <strong class="history-name">{{ item.name }}</strong>
                    <ElTag :type="planStatusTagType(item)" size="small" effect="light">{{ t(planStatus(item)) }}</ElTag>
                  </div>
                  <div class="history-card-meta">
                    <ElTag size="small" effect="plain" :type="item.source === 'ai' ? 'primary' : 'info'">
                      {{ item.source === 'ai' ? 'AI' : t('智能') }}
                    </ElTag>
                    <span>{{ formatTime(item.updated_at) }}</span>
                  </div>
                </button>
              </div>
              <ElEmpty v-else :image-size="56" :description="t('暂无符合条件的历史方案')" />
            </ElTabPane>

            <ElTabPane :label="t('历史对比')" name="compare">
              <template v-if="plan && history.some(item => item.id !== plan.id)">
                <ElSelect
                  :model-value="comparison?.id ?? null"
                  clearable
                  :placeholder="t('选择要对比的历史方案')"
                  style="width: 100%; margin-bottom: 12px"
                  :disabled="busy"
                  @change="loadComparison"
                >
                  <ElOption
                    v-for="item in history.filter(entry => entry.id !== plan.id)"
                    :key="item.id"
                    :label="t('{0}（{1}）', item.name, t(planStatus(item)))"
                    :value="item.id"
                  />
                </ElSelect>
                <template v-if="comparison">
                  <p class="form-hint" style="margin-bottom: 10px">
                    {{ t('与「') }}{{ comparison.name }}{{ t('」相比，共') }} <strong>{{ comparisonChanges.length }}</strong> {{ t('名学生座位变动（左侧已用蓝边标出）。') }}
                  </p>
                  <ElTable v-if="comparisonChanges.length" :data="comparisonChanges" size="small" max-height="420">
                    <ElTableColumn type="index" :label="t('序号')" width="70" />
                    <ElTableColumn prop="name" :label="t('学生')" width="76" />
                    <ElTableColumn prop="before" :label="t('原座位')" />
                    <ElTableColumn prop="after" :label="t('当前座位')" />
                  </ElTable>
                  <ElEmpty v-else :image-size="48" :description="t('两份方案座位完全一致')" />
                </template>
              </template>
              <ElEmpty v-else :image-size="56" :description="t('需要至少两份已保存方案才能对比')" />
            </ElTabPane>
          </ElTabs>
        </aside>
      </div>
    </template>

    <!-- 新建／生成方案弹窗 -->
    <ElDialog v-model="generateDialog" :title="t('生成或创建排座方案')" width="min(92vw, 560px)" destroy-on-close>
      <div class="drawer-form">
        <p class="required-legend"><span>*</span> {{ t('为必填项') }}</p>
        <div class="form-field" :class="{ 'is-error': !roomId }">
          <span class="form-label is-required">{{ t('目标教室') }}</span>
          <ElSelect v-model="roomId" :placeholder="t('请选择目标教室')" :disabled="busy" @change="run(inspectInputs)">
            <ElOption v-for="room in rooms" :key="room.id" :label="`${room.name}${room.is_default ? t('（默认）') : ''}`" :value="room.id" />
          </ElSelect>
          <p v-if="!roomId" class="form-error">{{ t('请选择目标教室') }}</p>
        </div>
        <div class="form-field">
          <span class="form-label">{{ t('成绩来源') }}</span>
          <ElSelect v-model="examId" clearable :placeholder="t('学生档案中的成绩等级（默认）')" :disabled="busy" @change="run(inspectInputs)">
            <ElOption :label="t('学生档案中的成绩等级（默认）')" :value="null" />
            <ElOption
              v-for="exam in exams"
              :key="exam.id"
              :label="`${exam.name}${exam.rank_grading ? t('（使用档案等级）') : t('（沿用旧版总排名）')}${exam.is_current ? t('（当前）') : ''}`"
              :value="exam.id"
            />
          </ElSelect>
        </div>
        <div v-if="aiProfiles.length" class="form-field">
          <span class="form-label">{{ t('AI 模型（使用 AI 排座时）') }}</span>
          <ElSelect v-model="aiProfileId" :disabled="busy">
            <ElOption
              v-for="item in aiProfiles"
              :key="item.id"
              :label="`${item.name} · ${item.settings.model}`"
              :value="item.id"
            />
          </ElSelect>
        </div>

        <ElCollapse v-model="advancedSeedOpen">
          <ElCollapseItem :title="t('高级选项：排座随机种子')" name="seed">
            <div class="seed-row">
              <ElInputNumber v-model="seed" :min="0" :max="4294967295" :disabled="busy" controls-position="right" style="flex: 1" />
              <ElButton :disabled="busy" @click="nextRandomSeed">{{ t('随机种子') }}</ElButton>
            </div>
            <p class="form-hint" style="margin-top: 6px">{{ t('相同资料和种子下，本地规则引擎会复现完全一致的座位表。') }}</p>
          </ElCollapseItem>
        </ElCollapse>

        <ElAlert v-if="inputWarnings.length" type="warning" show-icon :closable="false" :title="t('生成前数据提示')">
          <ul class="warn-list">
            <li v-for="warning in inputWarnings" :key="warning">{{ localizeMessage(warning) }}</li>
          </ul>
        </ElAlert>
      </div>
      <template #footer>
        <div class="generate-footer">
          <ElButton :disabled="busy || !roomId" @click="generate(true)">{{ t('空白手动创建') }}</ElButton>
          <ElButton :icon="MagicStick" :disabled="busy || !roomId" @click="prepareAi(false)">{{ t('AI 排座') }}</ElButton>
          <ElButton v-if="plan && editable && !editingActive" :disabled="busy" @click="regenerate">{{ t('保留锁座重排') }}</ElButton>
          <ElButton type="primary" :loading="busy" :disabled="!roomId" @click="generate(false)">{{ t('智能生成新方案') }}</ElButton>
        </div>
      </template>
    </ElDialog>

    <ElDialog :model-value="!!rotationBase" :title="t('生成轮换草稿')" width="min(92vw, 560px)" destroy-on-close
      :close-on-click-modal="!busy" :close-on-press-escape="!busy" :show-close="!busy"
      @update:model-value="$event || (rotationBase = null)">
      <div v-if="rotationBase" class="drawer-form">
        <div class="form-field">
          <span class="form-label">{{ t('基准方案') }}</span>
          <span>{{ rotationBase.name }}</span>
        </div>
        <div class="form-field">
          <span class="form-label">{{ t('目标教室') }}</span>
          <span>{{ rotationBase.snapshot.classroom_name }}</span>
        </div>
        <div class="form-field">
          <span class="form-label">{{ t('成绩来源') }}</span>
          <ElSelect v-model="rotationExamId" clearable :placeholder="t('学生档案中的成绩等级（默认）')" :disabled="busy">
            <ElOption :label="t('学生档案中的成绩等级（默认）')" :value="null" />
            <ElOption v-for="exam in exams" :key="exam.id" :label="exam.name" :value="exam.id" />
          </ElSelect>
        </div>
        <div class="form-field">
          <span class="form-label">{{ t('历史参考方案') }}</span>
          <ElCheckbox :model-value="true" disabled>{{ t('{0}（基准）', rotationBase.name) }}</ElCheckbox>
          <ElCheckboxGroup v-model="rotationHistoryIds" class="rotation-history" :disabled="busy">
            <ElCheckbox v-for="item in rotationHistory" :key="item.id" :value="item.id">{{ item.name }}</ElCheckbox>
          </ElCheckboxGroup>
        </div>
        <ElCheckbox v-model="rotationKeepLocks" :disabled="busy">{{ t('保留当前方案的已锁定座位') }}</ElCheckbox>
        <ElCollapse v-model="advancedSeedOpen">
          <ElCollapseItem :title="t('高级选项：排座随机种子')" name="seed">
            <div class="seed-row">
              <ElInputNumber v-model="seed" :min="0" :max="4294967295" :disabled="busy" controls-position="right" style="flex: 1" />
              <ElButton :disabled="busy" @click="nextRandomSeed">{{ t('随机种子') }}</ElButton>
            </div>
          </ElCollapseItem>
        </ElCollapse>
      </div>
      <template #footer>
        <ElButton :disabled="busy" @click="rotationBase = null">{{ t('取消') }}</ElButton>
        <ElButton type="primary" :loading="busy" @click="generateRotation">{{ t('生成轮换草稿') }}</ElButton>
      </template>
    </ElDialog>

    <!-- AI 脱敏发送范围确认弹窗 -->
    <ElDialog
      :model-value="!!aiPreview"
      :title="t('确认 AI 发送范围')"
      width="min(92vw, 620px)"
      :close-on-click-modal="false"
      :before-close="() => cancelAi()"
    >
      <div v-if="aiPreview" class="drawer-form">
        <div class="ai-meta-box">
          <div><strong>{{ t('服务地址：') }}</strong><code>{{ aiPreview.endpoint }}</code></div>
          <div><strong>{{ t('模型名称：') }}</strong><code>{{ aiPreview.model }}</code></div>
        </div>
        <p class="form-hint ai-privacy-note">
          {{ t('本次仅发送') }} <strong>{{ aiPreview.payload.students.length }}</strong> {{ t('个一次性学生编号、') }}<strong>{{ aiPreview.payload.seats.length }}</strong> {{ t('个座位，以及讲台方向、相邻、同桌、锁座和前排等必要硬约束。姓名、学号与成绩均保留在本机。') }}
        </p>
        <details class="payload-details">
          <summary>{{ t('查看实际发送 JSON 字段') }}</summary>
          <pre>{{ JSON.stringify(aiPreview.payload, null, 2) }}</pre>
        </details>
        <ElAlert v-if="aiRunning" type="info" show-icon :closable="false" :title="t('正在等待 AI 返回排座建议，当前本地方案仍完整保留…')" />
        <ElAlert v-else-if="aiFailure" type="error" show-icon :closable="false" :title="t('{0}。可点击下方改用本地智能排座。', localizeMessage(aiFailure))" />
        <ElCheckbox v-else v-model="autoFallback">{{ t('AI 失败或校验未通过时自动改用本地智能排座') }}</ElCheckbox>
      </div>
      <template #footer>
        <div class="drawer-footer">
          <ElButton @click="cancelAi">{{ aiRunning ? t('取消 AI 调用') : t('取消') }}</ElButton>
          <ElButton v-if="aiFailure" type="primary" :loading="busy" @click="manualFallback">{{ t('改用本地智能排座') }}</ElButton>
          <ElButton v-if="!aiRunning && !aiFailure" type="primary" :loading="busy" @click="confirmAi">{{ t('确认发送') }}</ElButton>
        </div>
      </template>
    </ElDialog>
    <WorkflowHelp v-model="helpOpen" title="智能排座帮助" :steps="helpSteps" :tip="helpTip" />
    <ClassroomMode
      v-if="classroomOpen && classroomProjection"
      :projection="classroomProjection"
      :initial-teacher="teacher"
      @close="classroomOpen = false"
    />
  </div>
</template>

<style scoped>
.rotation-summary {
  display: grid;
  gap: 8px;
  margin-bottom: 16px;
}

.rotation-metrics {
  margin: 0;
  font-size: var(--fs-meta);
}

.rotation-metrics > div {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 6px;
  min-height: 26px;
}

.rotation-metrics dd {
  margin: 0;
  flex-shrink: 0;
}

.rotation-metrics button[aria-pressed="true"] {
  color: var(--el-color-primary);
  background: var(--el-color-primary-light-9);
}

.rotation-summary summary {
  cursor: pointer;
}

.rotation-incomplete {
  --el-color-warning-light-9: var(--status-warn-bg);
  --el-color-warning: var(--status-warn);
}

.ai-privacy-note {
  color: var(--ink-secondary);
}

.rotation-history {
  display: grid;
  max-height: 150px;
  overflow: auto;
}

.seating-page {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}

.seating-toolbar {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 8px 12px;
  padding: 10px 28px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-hairline);
}

.toolbar-left,
.toolbar-right {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.toolbar-right :deep(.el-button + .el-button) {
  margin-left: 0;
}

.toolbar-divider {
  width: 1px;
  height: 16px;
  background: var(--border-hairline);
  margin: 0 2px;
}

.plan-title {
  font-size: var(--fs-body);
  font-weight: 600;
  color: var(--ink-primary);
}

.plan-status-inline {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-meta);
  font-weight: 500;
  color: var(--ink-secondary);
  white-space: nowrap;
}

.plan-status-inline i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}

.plan-status-inline.is-success { color: var(--status-ok); }
.plan-status-inline.is-warning { color: var(--status-warn); }
.plan-status-inline.is-primary { color: var(--primary); }
.plan-status-inline.is-info { color: var(--ink-muted); }

.plan-list-wrap {
  display: flex;
  flex-direction: column;
}

.plan-list-card {
  padding: 16px 18px;
}

.plan-row-actions {
  flex-wrap: nowrap;
  gap: 6px;
}

.plan-row-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}

.plan-name-link {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--primary);
  font: inherit;
  font-weight: 600;
  text-align: left;
  cursor: pointer;
}

.plan-name-link:hover:not(:disabled) {
  color: var(--primary-hover);
  text-decoration: underline;
}

:deep(.plan-list-row) {
  cursor: pointer;
}

.plan-name-wrap {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.plan-meta {
  font-size: var(--fs-meta);
  color: var(--ink-muted);
}

.seating-workspace {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 332px;
  gap: 0;
  padding: 0;
}

.seating-workspace.no-inspector {
  grid-template-columns: minmax(0, 1fr);
}

.canvas-pane {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 18px 28px 24px;
  overflow: auto;
}

.canvas-pane.is-plan {
  overflow: hidden;
}

.empty-canvas {
  display: grid;
  place-items: center;
  min-height: 360px;
}

.empty-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 10px;
}

.canvas-subbar {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 8px 12px;
  margin-bottom: 10px;
}

.subbar-left,
.subbar-right {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.seat-context-bar {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  padding: 8px 14px;
  margin-bottom: 10px;
  background: var(--primary-tint);
  border: 1px solid var(--primary-border);
  border-radius: var(--radius-sm);
  font-size: var(--fs-meta);
  color: var(--primary);
}

.canvas-board.studio-stage {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 18px 20px 22px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border-hairline);
  background-color: var(--bg-canvas);
  background-image: radial-gradient(var(--canvas-dot) 1px, transparent 1px);
  background-size: 20px 20px;
}

.canvas-board.studio-stage .podium:not(.podium-side) {
  max-width: 340px;
  min-width: 180px;
  margin: 0 auto 14px;
  padding: 6px 18px;
  background: var(--bg-surface);
  border: 1px solid var(--border-hairline);
  border-bottom: 2px solid var(--primary);
  border-radius: var(--radius-sm);
  color: var(--ink-primary);
  box-shadow: var(--shadow-xs);
}

.seating-scroll {
  flex: 1;
  max-height: none;
  min-height: 0;
  overflow: auto;
}

.canvas-pane > .canvas-subbar,
.canvas-pane > .seat-context-bar,
.canvas-pane > .el-alert,
.canvas-board.studio-stage > .podium {
  flex-shrink: 0;
}

.seat-axis-corner,
.seat-axis-header {
  display: grid;
  place-items: center;
  min-height: 30px;
  border-radius: 6px;
  background: transparent;
  border: 0;
  color: var(--ink-muted);
  font-size: var(--fs-meta);
  font-weight: 500;
  user-select: none;
}

.seat-axis-corner {
  font-size: var(--fs-meta);
  font-weight: 400;
  color: var(--ink-muted);
}

.seat-axis-row {
  min-height: 76px;
  font-size: var(--fs-meta);
}

.seat-card {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: center;
  gap: 5px;
  min-height: 76px;
  padding: 9px 10px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--ink-primary);
  box-shadow: var(--shadow-xs);
  font: inherit;
  text-align: center;
  cursor: pointer;
  transition: transform 120ms var(--ease), border-color 140ms var(--ease), box-shadow 140ms var(--ease), background-color 140ms var(--ease);
}

.seat-card.occupied {
  background: var(--bg-surface);
  border-color: var(--border-hairline);
}

.seat-card.occupied:hover:not(:disabled) {
  border-color: var(--primary);
  background: var(--bg-surface);
  box-shadow: var(--shadow-sm);
}

.seat-card.vacant {
  background: rgba(255, 255, 255, 0.55);
  border: 1px dashed var(--border-strong);
  box-shadow: none;
  color: var(--ink-muted);
}

.seat-card.vacant:hover:not(:disabled) {
  border-color: var(--primary);
  background: var(--primary-tint);
}

.seat-card.locked {
  background: var(--status-warn-bg);
  border-color: var(--status-warn-border);
}

.seat-card.chosen {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
  box-shadow: var(--focus-ring);
}

.seat-card.drag-over {
  border: 2px dashed var(--primary) !important;
  background: var(--primary-tint) !important;
}

.seat-card.highlighted {
  box-shadow: 0 0 0 3px var(--status-warn-border);
  background: var(--status-warn-bg);
}

.seat-card.moved {
  box-shadow: inset 0 0 0 1.5px var(--primary);
}

.seat-card.rotation-highlighted {
  border-color: var(--primary);
  background: var(--primary-tint);
}

.seat-card:disabled {
  opacity: 1;
  cursor: default;
}

.lock-pill {
  position: absolute;
  top: 5px;
  right: 6px;
  font-size: var(--fs-meta);
  line-height: 1;
}

.seat-student-name {
  font-size: var(--fs-body);
  font-weight: 600;
  text-align: center;
  line-height: 1.25;
  word-break: break-all;
}

.seat-card.vacant .seat-student-name {
  font-size: var(--fs-meta);
  font-weight: 500;
}

.seat-student-no {
  font-size: var(--fs-meta);
  color: var(--ink-muted);
  text-align: center;
}

.seat-badges {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 3px;
}

.micro-badge {
  display: inline-block;
  padding: 1px 5px;
  border-radius: 4px;
  font-size: var(--fs-meta);
  font-weight: 500;
  line-height: 1.3;
}

.badge-boy {
  background: var(--gender-boy-bg);
  color: var(--gender-boy);
}

.badge-girl {
  background: var(--gender-girl-bg);
  color: var(--gender-girl);
}

.badge-vision {
  background: var(--status-warn-bg);
  color: var(--status-warn);
}

.badge-score {
  background: var(--primary-tint);
  color: var(--primary);
}

.badge-discipline {
  background: var(--status-danger-bg);
  color: var(--status-danger);
}

.seat-nonseat {
  display: grid;
  place-items: center;
  min-height: 76px;
  border-radius: var(--radius-sm);
  font-size: var(--fs-meta);
}

.seat-nonseat.aisle {
  background: transparent;
  border: 0;
  color: var(--ink-muted);
  opacity: 0.72;
}

.seat-nonseat.unavailable {
  background: var(--status-danger-bg);
  border: 1px solid var(--status-danger-border);
  color: var(--status-danger);
}

.seat-nonseat.empty-slot {
  background: transparent;
}

.inspector-pane {
  padding: 12px 16px 18px;
  background: var(--bg-surface);
  border-left: 1px solid var(--border-hairline);
  overflow: auto;
  height: 100%;
}

.inspector-tabs :deep(.el-tabs__header) {
  margin-bottom: 14px;
}

.inspector-tabs :deep(.el-tabs__item) {
  padding: 0 11px;
  font-size: var(--fs-meta);
  font-weight: 500;
}

.inspector-tabs :deep(.el-tabs__item:first-child) {
  padding-left: 0;
}

.inspector-tabs :deep(.el-tabs__item:last-child) {
  padding-right: 0;
}

.unseated-box {
  padding: 10px 12px;
  margin-bottom: 14px;
  background: var(--status-warn-bg);
  border: 1px solid var(--status-warn-border);
  border-radius: var(--radius-sm);
}

.box-title {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 4px;
  font-size: var(--fs-meta);
}

.unseated-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}

.student-chip {
  padding: 5px 10px;
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  background: var(--bg-surface);
  color: var(--ink-primary);
  font: inherit;
  font-size: var(--fs-meta);
  cursor: grab;
}

.student-chip.active {
  background: var(--primary);
  border-color: var(--primary);
  color: #ffffff;
}

.score-summary {
  padding: 0 0 14px;
  border-bottom: 1px solid var(--border-hairline);
  margin-bottom: 14px;
}

.score-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  margin-bottom: 8px;
  font-size: var(--fs-meta);
  color: var(--ink-secondary);
}

.score-head strong {
  font-size: var(--fs-display);
  color: var(--ink-primary);
  letter-spacing: -0.02em;
}

.rating-list {
  display: grid;
  gap: 10px;
}

.rating-row {
  display: grid;
  gap: 4px;
}

.rating-label {
  display: flex;
  justify-content: space-between;
  font-size: var(--fs-meta);
  color: var(--ink-secondary);
}

.history-filters {
  display: grid;
  gap: 8px;
  margin-bottom: 12px;
}

.history-list {
  display: grid;
  gap: 8px;
}

.history-card {
  width: 100%;
  display: grid;
  gap: 6px;
  padding: 10px 12px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  text-align: left;
  font: inherit;
  cursor: pointer;
  transition: border-color 140ms var(--ease), background-color 140ms var(--ease);
}

.history-card:hover {
  border-color: var(--primary-border);
  background: var(--bg-subtle);
}

.history-card.current {
  border-color: var(--primary);
  background: var(--primary-tint);
}

.history-card-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 6px;
}

.history-name {
  font-size: var(--fs-body);
  color: var(--ink-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.history-card-meta {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: var(--fs-meta);
  color: var(--ink-muted);
}

.badge-checks {
  display: grid;
  gap: 6px;
}

.seed-row {
  display: flex;
  gap: 8px;
}

.warn-list {
  margin: 4px 0 0;
  padding-left: 18px;
  font-size: var(--fs-meta);
}

.generate-footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}

.ai-meta-box {
  padding: 10px 12px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  display: grid;
  gap: 4px;
  font-size: var(--fs-meta);
  word-break: break-all;
}

.payload-details pre {
  max-height: 200px;
  overflow: auto;
  padding: 10px;
  margin-top: 8px;
  background: var(--bg-subtle);
  border-radius: var(--radius-sm);
  font-size: var(--fs-meta);
}

@media (max-width: 1060px) {
  .seating-workspace {
    grid-template-columns: minmax(0, 1fr);
  }
  .seating-workspace:not(.no-inspector) {
    grid-template-rows: minmax(0, 1fr) 34%;
  }
  .canvas-pane {
    padding: 12px 16px;
  }
  .canvas-board.studio-stage {
    min-height: 0;
    padding: 10px 12px;
  }
  .inspector-pane {
    border-left: 0;
    border-top: 1px solid var(--border-hairline);
  }
  .seating-toolbar {
    padding: 10px 16px;
  }
}
</style>
