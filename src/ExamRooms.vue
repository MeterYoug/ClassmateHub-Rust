<script setup>
import { computed, inject, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { QuestionFilled } from '@element-plus/icons-vue'
import { ElButton, ElInput, ElOption, ElSelect, ElTag } from 'element-plus'
import { locale, localizeMessage, t } from './i18n.js'
import { confirmAction, formatLocalTime, notifySuccess } from './ui.js'
import { renderExamRoom } from './planExport.js'
import WorkflowHelp from './WorkflowHelp.vue'

const props = defineProps({
  recoveryVersion: { type: Number, required: true },
  focus: { type: Object, default: null },
})
const emit = defineEmits(['focus-handled'])
const concealed = inject('workspaceConcealed', ref(false))
const sources = ref({ classes: [], classrooms: [] })
const list = ref([])
const draft = ref(null)
const evaluation = ref(null)
const baseline = ref('')
const previous = ref(null)
const operation = ref('')
const error = ref('')
const classroomId = ref(null)
const roomId = ref(null)
const roomForm = reactive({ room_code: '', room_name: '' })
const search = ref('')
const teacher = ref(false)
const sealing = ref(false)
const selection = ref(null)
const highlighted = ref(null)
const classForExport = ref(null)
const namesOnLabels = ref(false)
const helpOpen = ref(false)
const preview = ref(false)
const previewHidden = ref(false)
const previewRoot = ref(null)
const gridRoot = ref(null)
const unlockedStudentIds = ref([])
const helpSteps = [
  { title: '新建方案并选择考生', description: '点击「新建考场方案」并填写方案名称。在「参考考生」选择一个或多个班级，可展开「查看考生名单」排除不参考的学生。' },
  { title: '添加考场', description: '在「考场平面图」选择教室模板，点击「添加考场」。可重复添加，修改考场编号和名称，并用「封座设置」标记停用的座位。' },
  { title: '生成座次', description: '默认按班级分散、按场序填满。按需设置分配模式、容量方式和座号规则，再点击「生成／重排座次」。' },
  { title: '检查并调整座位', description: '展开同班冲突列表可定位相邻座位。先点考生所在座位，再点空座移动或点另一名考生交换。跨考场时先选考生，再切换考场。锁定的座位需先解锁。' },
  { title: '保存或确认方案', description: '保存草稿后可继续编辑。「保存并补发考号」可提前发号。全部考生都有座位后可确认方案，系统会为缺号考生补发考号。确认后如需改动，选择「复制为修订版」。' },
  { title: '导出并打印', description: '展开「导出考场文件」。保存方案后可导出综合 Excel 工作簿或单班通知表，也可切换到所需考场导出 PNG 或 PDF。' },
]
const helpTip = {
  title: '遇到空名单或按钮不可用？',
  description: '参考人数为 0 时，在「基础资料 → 学生管理」检查对应班级的名单，也可核对是否已排除考生。模板为空时，到「基础资料 → 教室管理」保存教室布局。可用座位不足时，增加考场或解除封座。',
}
let dbGeneration = null
let requestSeq = 0
let exportSeq = 0
let nextRoomId = -1
let nextCandidateId = -1
let pendingFullscreen
let pendingFullscreenExit

const clone = value => JSON.parse(JSON.stringify(value))
const seatKey = (row, column) => `${row}:${column}`
const opposite = { front: 'back', back: 'front', left: 'right', right: 'left' }
const busy = computed(() => !!operation.value)
const editable = computed(() => !!draft.value && !draft.value.confirmed && !busy.value && !concealed.value)
const currentRoom = computed(() => draft.value?.rooms.find(room => room.id === roomId.value))
const dirty = computed(() => !!draft.value && !draft.value.confirmed && (
  JSON.stringify(draft.value) !== baseline.value || (!!currentRoom.value && (
    currentRoom.value.room_code !== roomForm.room_code || currentRoom.value.room_name !== roomForm.room_name
  ))))
const statsById = computed(() => new Map((evaluation.value?.rooms ?? []).map(room => [room.room_id, room])))
const candidatesById = computed(() => new Map((draft.value?.candidates ?? []).map(candidate => [candidate.id, candidate])))
const currentStats = computed(() => statsById.value.get(roomId.value))
const selectedLocked = computed(() => draft.value?.assignments.find(a => a.candidate_id === selection.value)?.locked ?? false)
const exportClasses = computed(() => new Map((draft.value?.candidates ?? []).filter(c => !c.excluded).map(c => [c.class_id, c.class_name])))
const newStudents = computed(() => {
  if (!draft.value) return []
  const selected = new Set(draft.value.source_class_ids)
  const existing = new Set(draft.value.candidates.map(c => c.student_id))
  return sources.value.classes.filter(item => selected.has(item.id))
    .flatMap(item => item.students.filter(student => !existing.has(student.id)))
})
const classChoices = computed(() => {
  const choices = new Map(sources.value.classes.map(item => [item.id, item.name]))
  for (const id of draft.value?.source_class_ids ?? []) {
    if (!choices.has(id)) choices.set(id, draft.value.candidates.find(c => c.class_id === id)?.class_name ?? String(id))
  }
  return choices
})
const shownCandidates = computed(() => {
  const keyword = search.value.trim().toLocaleLowerCase()
  return (draft.value?.candidates ?? []).filter(c =>
    `${c.class_name} ${c.student_no} ${c.student_name}`.toLocaleLowerCase().includes(keyword))
})
const capacityGap = computed(() => Math.max(0, (evaluation.value?.candidate_count ?? 0) - (evaluation.value?.capacity ?? 0)))
const slots = computed(() => {
  const room = currentRoom.value
  if (!room) return []
  const seats = new Map((currentStats.value?.seats ?? []).map(s => [seatKey(s.row, s.column), s.seat_no]))
  const assignments = new Map(draft.value.assignments.filter(a => a.room_id === room.id)
    .map(a => [seatKey(a.row, a.column), a]))
  const conflicts = new Set((evaluation.value?.conflicts ?? []).filter(c => c.room_id === room.id)
    .flatMap(c => [seatKey(c.row_a, c.column_a), seatKey(c.row_b, c.column_b)]))
  return room.positions.map(position => {
    const key = seatKey(position.row, position.column)
    const assignment = assignments.get(key)
    const candidate = candidatesById.value.get(assignment?.candidate_id)
    return { ...position, seat_no: seats.get(key), assignment, name: candidate?.student_name,
      class_name: candidate?.class_name, exam_no: candidate?.exam_no ?? '', conflict: conflicts.has(key) }
  })
})
const slotsByKey = computed(() => new Map(slots.value.map(cell => [seatKey(cell.row, cell.column), cell])))
const displayPodium = computed(() => teacher.value ? opposite[currentRoom.value?.podium] : currentRoom.value?.podium)
const rows = computed(() => coordinates(currentRoom.value?.rows ?? 0))
const columns = computed(() => coordinates(currentRoom.value?.columns ?? 0))

function coordinates(size) {
  return Array.from({ length: size }, (_, i) => teacher.value ? size - i : i + 1)
}

async function run(name, action) {
  if (concealed.value || busy.value) return
  const seq = ++requestSeq
  const current = () => seq === requestSeq
  operation.value = name
  error.value = ''
  try {
    await action(current)
  } catch (failure) {
    if (current()) error.value = typeof failure === 'string' ? failure : failure?.message ?? '操作失败'
  } finally {
    if (current()) operation.value = ''
  }
}

async function refreshList(current) {
  const result = await invoke('list_exam_arrangements', { expectedDbGeneration: dbGeneration })
  if (current()) list.value = result
}

function load() {
  return run('load', async current => {
    const templates = await invoke('list_exam_room_sources')
    if (!current()) return
    const plans = await invoke('list_exam_arrangements', { expectedDbGeneration: templates.db_generation })
    if (!current()) return
    sources.value = templates
    dbGeneration = templates.db_generation
    list.value = plans
    const pending = props.focus
    if (pending?.target === 'examRooms' && pending.arrangementId) {
      const targetId = String(pending.arrangementId)
      if (plans.some(item => String(item.id) === targetId)) {
        const result = await invoke('get_exam_arrangement', { id: targetId, expectedDbGeneration: dbGeneration })
        if (!current()) return
        resetEditor()
        install(result, { saved: true })
      }
      emit('focus-handled', pending.token)
    }
  })
}

function resetEditor() {
  draft.value = null
  evaluation.value = null
  previous.value = null
  baseline.value = ''
  classroomId.value = null
  roomId.value = null
  selection.value = null
  sealing.value = false
  search.value = ''
  teacher.value = false
  highlighted.value = null
  classForExport.value = null
  namesOnLabels.value = false
  unlockedStudentIds.value = []
  nextRoomId = -1
  nextCandidateId = -1
}

function install(result, { saved = false, preferredOrder = null } = {}) {
  const { evaluation: stats, db_generation: _generation, ...plan } = result
  draft.value = plan
  evaluation.value = stats
  if (saved) {
    baseline.value = JSON.stringify(plan)
    previous.value = null
    selection.value = null
    unlockedStudentIds.value = []
  }
  if (!plan.rooms.some(room => room.id === roomId.value)) {
    roomId.value = (plan.rooms.find(room => room.room_order === preferredOrder) ?? plan.rooms[0])?.id ?? null
  }
  if (!exportClasses.value.has(classForExport.value)) classForExport.value = null
  highlighted.value = null
}

function newPlan() {
  if (dbGeneration == null) return
  resetEditor()
  install({
    id: null, name: '', note: '', confirmed: false, revision: 0,
    strategy: 'spread_class', fill_mode: 'sequential', numbering_mode: 'snake_column',
    exam_no_prefix: '', next_exam_no: 1, seed: '0', source_class_ids: [],
    candidates: [], rooms: [], assignments: [],
    evaluation: { candidate_count: 0, excluded_count: 0, assigned_count: 0, capacity: 0,
      unassigned_candidate_ids: [], rooms: [], conflicts: [] },
  }, { saved: true })
}

function openPlan(id) {
  return run('open', async current => {
    const result = await invoke('get_exam_arrangement', { id, expectedDbGeneration: dbGeneration })
    if (!current()) return
    resetEditor()
    install(result, { saved: true })
  })
}

function returnToList() {
  if (preview.value) return closePreview()
  return run('return', async current => {
    if (dirty.value && !await confirmAction('有未保存的修改，确定放弃并返回方案列表吗？', {
      confirmText: '放弃并继续', cancelText: '留在当前页', danger: true,
    })) return
    if (!current() || concealed.value) return
    resetEditor()
    await refreshList(current)
  })
}

function change(edit, { undo = true, selectRoom = null, clearSelection = false } = {}) {
  if (!editable.value) return
  return run('edit', async current => {
    const before = draft.value
    const next = clone(before)
    if (edit(next) === false) return
    const stats = await invoke('validate_exam_arrangement', { arrangement: next, previousAssignments: before.assignments })
    if (!current()) return
    if (undo) previous.value = { ...clone(before), evaluation: clone(evaluation.value), unlocked: [...unlockedStudentIds.value] }
    if (selectRoom != null) roomId.value = selectRoom
    install({ ...next, evaluation: stats })
    if (clearSelection || !next.candidates.some(c => c.id === selection.value && !c.excluded)) selection.value = null
  })
}

function undo() {
  if (!previous.value || !editable.value) return
  const { unlocked, ...snapshot } = previous.value
  previous.value = null
  selection.value = null
  unlockedStudentIds.value = Array.isArray(unlocked) ? unlocked : []
  install(snapshot)
}

function setClasses(ids) {
  return change(next => {
    const wanted = new Set(ids)
    const prior = new Set(next.source_class_ids)
    next.source_class_ids = ids
    const removed = new Set(next.candidates.filter(c => prior.has(c.class_id) && !wanted.has(c.class_id)).map(c => c.id))
    const locked = next.assignments.find(a => removed.has(a.candidate_id) && a.locked)
    if (locked) throw new Error(lockedSeatMessage(locked))
    next.assignments = next.assignments.filter(a => !removed.has(a.candidate_id))
    next.candidates = next.candidates.filter(c => !removed.has(c.id) || c.exam_no)
    for (const candidate of next.candidates) {
      if (removed.has(candidate.id)) candidate.excluded = true
    }
    const existing = new Set(next.candidates.map(c => c.student_id))
    for (const item of sources.value.classes.filter(item => wanted.has(item.id) && !prior.has(item.id))) {
      for (const student of item.students) {
        if (existing.has(student.id)) {
          const candidate = next.candidates.find(c => c.student_id === student.id)
          candidate.excluded = false
        } else {
          next.candidates.push(candidateFrom(student))
        }
      }
    }
  })
}

function candidateFrom(student) {
  return { id: nextCandidateId--, student_id: student.id, class_id: student.class_id,
    class_name: student.class_name, student_no: student.student_no, student_name: student.name,
    excluded: false, exam_no: '' }
}

function addNewStudents() {
  return change(next => { next.candidates.push(...newStudents.value.map(candidateFrom)) })
}

function toggleExcluded(id) {
  return change(next => {
    const candidate = next.candidates.find(c => c.id === id)
    if (candidate.excluded && !next.source_class_ids.includes(candidate.class_id)) return false
    const assignment = next.assignments.find(a => a.candidate_id === id)
    if (assignment?.locked) throw new Error(lockedSeatMessage(assignment))
    candidate.excluded = !candidate.excluded
    next.assignments = next.assignments.filter(a => a.candidate_id !== id)
  })
}

function addRoom() {
  if (!editable.value) return
  const source = sources.value.classrooms.find(room => room.classroom_id === classroomId.value)
  if (!source) return
  const id = nextRoomId--
  return change(next => {
    const orders = next.rooms.map(room => room.room_order)
    if (orders.some(n => !Number.isSafeInteger(n) || n < 1 || n > 10000)) throw new Error('考场数量或顺序超出上限')
    const order = orders.length ? Math.max(...orders) + 1 : 1
    if (!Number.isSafeInteger(order) || order > 10000) throw new Error('考场数量或顺序超出上限')
    const usedCodes = new Set(next.rooms.map(room => room.room_code.trim()))
    let code = 1
    while (code <= 10000 && usedCodes.has(String(code).padStart(2, '0'))) code += 1
    if (code > 10000) throw new Error('考场数量或顺序超出上限')
    next.rooms.push({ id, room_order: order, room_code: String(code).padStart(2, '0'), room_name: source.name,
      source_class_id: source.class_id, source_classroom_id: source.classroom_id, source_classroom_name: source.name,
      rows: source.rows, columns: source.columns, podium: source.podium, positions: clone(source.positions) })
  }, { selectRoom: id })
}

async function updateRoom(field, value) {
  const active = roomId.value
  await change(next => {
    const room = next.rooms.find(room => room.id === roomId.value)
    const trimmed = value.trim()
    if (room[field] === trimmed) return false
    room[field] = trimmed
  })
  if (active === roomId.value && currentRoom.value) roomForm[field] = currentRoom.value[field]
}

function moveRoom(shift) {
  return change(next => {
    const index = next.rooms.findIndex(room => room.id === roomId.value)
    const other = next.rooms[index + shift]
    if (!other) return false
    const room = next.rooms[index]
    const order = room.room_order
    room.room_order = other.room_order
    other.room_order = order
    next.rooms.sort((a, b) => a.room_order - b.room_order)
  })
}

function removeRoom() {
  return change(next => {
    const locked = next.assignments.find(a => a.room_id === roomId.value && a.locked)
    if (locked) throw new Error(lockedSeatMessage(locked))
    next.rooms = next.rooms.filter(room => room.id !== roomId.value)
    next.assignments = next.assignments.filter(a => a.room_id !== roomId.value)
  })
}

function lockedSeatMessage(a) {
  const room = draft.value.rooms.find(room => room.id === a.room_id)
  const seat = statsById.value.get(a.room_id)?.seats.find(s => s.row === a.row && s.column === a.column)
  return t('请先解锁考场 {0} 的座位 {1}', room?.room_code ?? '', seat?.seat_no ?? '')
}

function clickSeat(cell) {
  if (!editable.value || cell?.kind !== 'seat') return
  if (sealing.value) {
    return change(next => {
      if (cell.assignment?.locked) throw new Error(lockedSeatMessage(cell.assignment))
      const room = next.rooms.find(room => room.id === roomId.value)
      room.positions.find(p => p.row === cell.row && p.column === cell.column).disabled = !cell.disabled
      if (cell.assignment) next.assignments = next.assignments.filter(a => a.candidate_id !== cell.assignment.candidate_id)
    }, { clearSelection: true })
  }
  if (cell.disabled) return
  if (selection.value == null || selection.value === cell.assignment?.candidate_id) {
    selection.value = selection.value == null ? cell.assignment?.candidate_id ?? null : null
    return
  }
  return change(next => {
    const first = next.assignments.find(a => a.candidate_id === selection.value)
    const second = next.assignments.find(a => a.candidate_id === cell.assignment?.candidate_id)
    const locked = [first, second].find(a => a?.locked)
    if (locked) throw new Error(lockedSeatMessage(locked))
    const target = { room_id: roomId.value, row: cell.row, column: cell.column }
    if (first) {
      if (second) Object.assign(second, { room_id: first.room_id, row: first.row, column: first.column })
      Object.assign(first, target)
    } else if (second) {
      throw new Error('请选择开放空座安置未排座考生')
    } else {
      next.assignments.push({ ...target, candidate_id: selection.value, locked: false })
    }
  }, { clearSelection: true })
}

function toggleLock() {
  let unlockedStudent = null
  return change(next => {
    const seat = next.assignments.find(a => a.candidate_id === selection.value)
    if (!seat) return false
    const wasLocked = seat.locked
    seat.locked = !seat.locked
    if (wasLocked) {
      unlockedStudent = next.candidates.find(c => c.id === seat.candidate_id)?.student_id ?? null
    }
  }).then(() => {
    if (unlockedStudent != null && !unlockedStudentIds.value.includes(unlockedStudent)) {
      unlockedStudentIds.value = [...unlockedStudentIds.value, unlockedStudent]
    }
  })
}

function locate(conflict) {
  roomId.value = conflict.room_id
  highlighted.value = seatKey(conflict.row_a, conflict.column_a)
  void nextTick(() => {
    const cell = gridRoot.value?.querySelector?.(`[data-seat="${highlighted.value}"]`)
    cell?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
    cell?.focus?.({ preventScroll: true })
  })
}

function setOption(key, value) {
  return change(next => { next[key] = value })
}

function generate() {
  if (!editable.value || capacityGap.value) return
  return run('generate', async current => {
    const result = await invoke('generate_exam_arrangement', { arrangement: draft.value })
    if (!current()) return
    previous.value = { ...clone(draft.value), evaluation: clone(evaluation.value), unlocked: [...unlockedStudentIds.value] }
    selection.value = null
    install(result)
  })
}

function save(confirm = false, issueNumbers = false) {
  if (!editable.value) return
  return run('save', async current => {
    if (confirm && !await confirmAction('确认后只读。需要调整时可复制为修订版，确定确认方案吗？')) return
    if (!current() || concealed.value) return
    const roomOrder = currentRoom.value?.room_order
    const result = await invoke('save_exam_arrangement', {
      arrangement: {
        ...draft.value,
        issue_exam_numbers: issueNumbers,
        unlocked_student_ids: unlockedStudentIds.value,
      },
      expectedRevision: draft.value.id == null ? null : draft.value.revision,
      expectedDbGeneration: dbGeneration,
      confirm,
    })
    if (!current()) return
    // Saved child IDs may be remapped by SQLite.
    roomId.value = null
    install(result, { saved: true, preferredOrder: roomOrder })
    if (confirm) sealing.value = false
    if (!concealed.value) notifySuccess(confirm ? '考场方案已确认' : '考场草稿已保存')
  })
}

function duplicate(plan) {
  return run('duplicate', async current => {
    if (dirty.value && !await confirmAction('复制已保存的版本并放弃未保存修改吗？', { danger: true })) return
    if (!current() || concealed.value) return
    const result = await invoke('duplicate_exam_arrangement', {
      id: plan.id,
      newName: t('{0}（修订版）', plan.name),
      expectedDbGeneration: dbGeneration,
    })
    if (!current()) return
    resetEditor()
    install(result, { saved: true })
  })
}

function remove(plan) {
  return run('delete', async current => {
    if (!await confirmAction(t('删除草稿「{0}」？', plan.name), { danger: true })) return
    if (!current() || concealed.value) return
    await invoke('delete_exam_arrangement', {
      id: plan.id,
      expectedRevision: plan.revision,
      expectedDbGeneration: dbGeneration,
    })
    if (current()) await refreshList(current)
  })
}

function exportWorkbook(singleClass) {
  return run('export', async current => {
    const arrangementId = draft.value.id
    const args = { arrangementId, expectedDbGeneration: dbGeneration, locale: locale.value }
    const saved = singleClass
      ? await invoke('export_exam_class_roster', { ...args, classId: classForExport.value })
      : await invoke('export_exam_workbook', { ...args, includeNamesOnDeskLabels: namesOnLabels.value })
    if (saved && current() && !concealed.value) notifySuccess('导出成功')
  })
}

function exportImage(extension) {
  const epoch = exportSeq
  const expectedDbGeneration = dbGeneration
  return run('export', async current => {
    const room = currentRoom.value
    const sheet = { room_code: room.room_code, room_name: room.room_name, rows: room.rows, columns: room.columns,
      podium: room.podium, teacher: teacher.value, cells: slots.value }
    const bytes = await renderExamRoom(sheet, extension, {
      title: t('考场平面图'), podium: t('讲台'), coordinates: t('排／列'), page: t('第 {0}／{1} 页'),
      seat: t('座号'), empty: t('空座'), aisle: t('过道'), unavailable: t('不可用'), closed: t('封座'),
      imageTooLarge: t('布局超出 PNG 尺寸限制，请使用 PDF 或 Excel'), pngFailed: t('无法生成 PNG'),
    })
    if (!current() || concealed.value || epoch !== exportSeq) return
    const saved = await invoke('export_exam_room_image', {
      bytes: Array.from(new Uint8Array(bytes)), extension, roomCode: sheet.room_code,
      expectedDbGeneration, locale: locale.value,
    })
    if (saved && current() && !concealed.value) notifySuccess('导出成功')
  })
}

async function exitNative(root) {
  if (root && document.fullscreenElement === root) {
    pendingFullscreenExit ??= (async () => {
      try { await document.exitFullscreen() } catch { /* Keep the overlay hidden while locked. */ }
    })()
    const request = pendingFullscreenExit
    await request
    if (pendingFullscreenExit === request) pendingFullscreenExit = undefined
  }
}

async function openPreview() {
  if (busy.value || concealed.value) return
  previewHidden.value = false
  preview.value = true
  await nextTick()
  const root = previewRoot.value
  if (!root || concealed.value || previewHidden.value || !preview.value) return
  root.focus()
  if (!root.requestFullscreen || document.fullscreenEnabled === false || document.fullscreenElement) return
  const request = (async () => {
    try { await root.requestFullscreen() } catch { /* The overlay works without native fullscreen. */ }
    if (concealed.value || previewHidden.value || !preview.value) await exitNative(root)
  })()
  pendingFullscreen = request
  await request
  if (pendingFullscreen === request) pendingFullscreen = undefined
}

async function closePreview() {
  if (!preview.value) return
  const root = previewRoot.value
  previewHidden.value = true
  await nextTick()
  await pendingFullscreen
  await exitNative(root)
  if (!root || document.fullscreenElement !== root) {
    preview.value = false
    if (!concealed.value) root?.querySelector?.('[data-exam-preview-open]')?.focus()
  }
}

function syncFullscreen() {
  const root = previewRoot.value
  if (document.fullscreenElement === root && root && (concealed.value || previewHidden.value)) {
    void nextTick(() => exitNative(root))
  } else if (preview.value && root && !document.fullscreenElement && !pendingFullscreen) {
    void closePreview()
  }
}

onMounted(() => globalThis.document?.addEventListener?.('fullscreenchange', syncFullscreen))

watch(currentRoom, room => {
  roomForm.room_code = room?.room_code ?? ''
  roomForm.room_name = room?.room_name ?? ''
}, { flush: 'sync' })

watch(concealed, hidden => {
  if (hidden) {
    exportSeq += 1
    void closePreview()
  } else if (!draft.value && !operation.value) {
    void load()
  }
}, { flush: 'sync' })

watch(
  () => props.focus,
  focus => {
    if (focus?.target === 'examRooms' && focus.arrangementId && dbGeneration != null && !busy.value) {
      const targetId = String(focus.arrangementId)
      if (list.value.some(item => String(item.id) === targetId)) {
        void openPlan(targetId)
      }
      emit('focus-handled', focus.token)
    }
  },
)

watch(() => props.recoveryVersion, () => {
  helpOpen.value = false
  requestSeq += 1
  exportSeq += 1
  dbGeneration = null
  void closePreview()
  resetEditor()
  error.value = ''
  operation.value = ''
  sources.value = { classes: [], classrooms: [] }
  list.value = []
  void load()
}, { immediate: true, flush: 'sync' })

onBeforeUnmount(() => {
  globalThis.document?.removeEventListener?.('fullscreenchange', syncFullscreen)
  requestSeq += 1
  exportSeq += 1
  void closePreview()
})

defineExpose({ isBusy: () => busy.value || preview.value, hasUnsavedChanges: () => dirty.value, returnToList })
</script>

<template>
  <section class="exam-workspace">
    <p v-if="error" class="exam-error" role="alert">{{ localizeMessage(error) }}</p>
    <template v-if="!draft">
      <div class="exam-panel">
        <div class="exam-toolbar">
          <h2>{{ t('考场方案') }}</h2>
          <div class="exam-actions">
            <ElButton :icon="QuestionFilled" aria-haspopup="dialog" @click="helpOpen = true">{{ t('帮助') }}</ElButton>
            <ElButton type="primary" :disabled="busy || !sources.db_generation" @click="newPlan">{{ t('新建考场方案') }}</ElButton>
          </div>
        </div>
        <p v-if="!list.length && !busy" class="exam-muted">{{ t('暂无考场方案') }}</p>
        <div v-else class="exam-scroll">
          <table class="exam-list">
            <thead>
              <tr>
                <th>{{ t('序号') }}</th>
                <th>{{ t('方案名称') }}</th><th>{{ t('状态') }}</th><th>{{ t('参考人数／容量') }}</th>
                <th>{{ t('考场数') }}</th><th>{{ t('同班冲突') }}</th><th>{{ t('更新时间') }}</th><th>{{ t('操作') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(plan, index) in list" :key="plan.id">
                <td>{{ index + 1 }}</td>
                <td><strong>{{ plan.name }}</strong><small v-if="plan.note">{{ plan.note }}</small></td>
                <td><ElTag :type="plan.confirmed ? 'success' : 'info'">{{ t(plan.confirmed ? '已确认' : '草稿') }}</ElTag></td>
                <td>{{ plan.candidate_count }} / {{ plan.capacity }}</td>
                <td>{{ plan.room_count }}</td><td>{{ plan.conflict_count }}</td><td>{{ formatLocalTime(plan.updated_at) }}</td>
                <td>
                  <ElButton text type="primary" :disabled="busy" @click="openPlan(plan.id)">{{ t(plan.confirmed ? '查看' : '继续编辑') }}</ElButton>
                  <ElButton text :disabled="busy" @click="duplicate(plan)">{{ t('复制为修订版') }}</ElButton>
                  <ElButton v-if="!plan.confirmed" text type="danger" :disabled="busy" @click="remove(plan)">{{ t('删除草稿') }}</ElButton>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </template>

    <template v-else>
      <div class="exam-panel">
        <div class="exam-toolbar">
          <div class="exam-actions">
            <ElButton :disabled="busy" @click="returnToList">{{ t('返回方案列表') }}</ElButton>
            <ElTag :type="draft.confirmed ? 'success' : 'info'" effect="light">{{ t(draft.confirmed ? '已确认' : '草稿') }}</ElTag>
            <span v-if="dirty" class="exam-muted">{{ t('未保存的修改') }}</span>
          </div>
          <div class="exam-actions">
            <ElButton :icon="QuestionFilled" aria-haspopup="dialog" @click="helpOpen = true">{{ t('帮助') }}</ElButton>
            <ElButton v-if="!draft.confirmed" :disabled="!editable" @click="save()">{{ t('保存草稿') }}</ElButton>
            <ElButton v-if="!draft.confirmed" type="primary" :disabled="!editable || !evaluation.candidate_count || !!evaluation.unassigned_candidate_ids.length" @click="save(true)">{{ t('确认方案') }}</ElButton>
            <ElButton v-if="draft.id != null" :disabled="busy" @click="duplicate(draft)">{{ t('复制为修订版') }}</ElButton>
          </div>
        </div>
        <p v-if="draft.confirmed" class="exam-info">{{ t('已确认方案不可直接修改，请复制为修订版调整') }}</p>
        <div class="exam-fields">
          <label>
            <span class="form-label" :class="{ 'is-required': !draft.confirmed }">{{ t('方案名称') }}</span>
            <ElInput v-model="draft.name" :disabled="!editable" :aria-required="!draft.confirmed || undefined" />
          </label>
          <label>{{ t('备注') }} <ElInput v-model="draft.note" :disabled="!editable" /></label>
        </div>
        <details class="exam-details">
          <summary>{{ t('导出考场文件') }}</summary>
          <div class="exam-export">
            <ElButton :disabled="busy || dirty || draft.id == null" @click="exportWorkbook(false)">{{ t('综合 Excel 工作簿') }}</ElButton>
            <label class="exam-check"><input v-model="namesOnLabels" type="checkbox" :disabled="busy"> {{ t('桌贴包含姓名') }}</label>
            <ElSelect v-model="classForExport" :placeholder="t('选择通知班级')" :disabled="busy">
              <ElOption v-for="[id, name] in exportClasses" :key="id" :value="id" :label="name" />
            </ElSelect>
            <ElButton :disabled="busy || dirty || draft.id == null || classForExport == null" @click="exportWorkbook(true)">{{ t('导出单班通知表') }}</ElButton>
            <ElButton :disabled="busy || !currentRoom" @click="exportImage('png')">{{ t('当前考场 PNG') }}</ElButton>
            <ElButton :disabled="busy || !currentRoom" @click="exportImage('pdf')">{{ t('当前考场 PDF') }}</ElButton>
          </div>
          <p v-if="dirty || draft.id == null" class="exam-muted">{{ t('导出 Excel 前请保存方案') }}</p>
        </details>
      </div>

      <div class="exam-panel">
        <div class="exam-toolbar">
          <h2>{{ t('参考考生') }}</h2>
          <span>{{ t('参考 {0} 人 · 排除 {1} 人 · 未排座 {2} 人', evaluation.candidate_count, evaluation.excluded_count, evaluation.unassigned_candidate_ids.length) }}</span>
        </div>
        <ElSelect :model-value="draft.source_class_ids" multiple filterable :disabled="!editable" :placeholder="t('选择参考班级')" @change="setClasses">
          <ElOption v-for="[id, name] in classChoices" :key="id" :value="id" :label="name" />
        </ElSelect>
        <ElButton v-if="editable && newStudents.length" class="exam-add-students" @click="addNewStudents">{{ t('补录 {0} 名新增考生', newStudents.length) }}</ElButton>
        <details class="exam-details" v-if="draft.candidates.length">
          <summary>{{ t('查看考生名单') }}</summary>
          <ElInput v-model="search" clearable :aria-label="t('搜索班级、学号或姓名')" :placeholder="t('搜索班级、学号或姓名')" />
          <ul class="exam-candidates">
            <li v-for="candidate in shownCandidates" :key="candidate.id">
              <span>{{ candidate.class_name }} · {{ candidate.student_no }} · {{ candidate.student_name }}<small v-if="candidate.exam_no">{{ t('考号') }} {{ candidate.exam_no }}</small></span>
              <ElTag v-if="candidate.excluded" size="small" type="info">{{ t('已排除') }}</ElTag>
              <ElButton v-if="editable && evaluation.unassigned_candidate_ids.includes(candidate.id)" text type="primary" @click="selection = candidate.id">{{ t('手动排座') }}</ElButton>
              <ElButton v-if="editable && draft.source_class_ids.includes(candidate.class_id)" text @click="toggleExcluded(candidate.id)">{{ t(candidate.excluded ? '恢复参考' : '排除考生') }}</ElButton>
            </li>
          </ul>
        </details>
      </div>

      <div class="exam-panel">
        <div class="exam-toolbar">
          <h2>{{ t('编排参数') }}</h2>
          <ElButton v-if="!draft.confirmed" type="primary" :disabled="!editable || !evaluation.candidate_count || !!capacityGap" @click="generate">{{ t('生成／重排座次') }}</ElButton>
        </div>
        <div class="exam-fields">
          <label>{{ t('分配模式') }}
            <ElSelect :model-value="draft.strategy" :disabled="!editable" @change="setOption('strategy', $event)">
              <ElOption value="spread_class" :label="t('按班级分散')" /><ElOption value="random" :label="t('随机混排')" />
            </ElSelect>
          </label>
          <label>{{ t('容量方式') }}
            <ElSelect :model-value="draft.fill_mode" :disabled="!editable" @change="setOption('fill_mode', $event)">
              <ElOption value="sequential" :label="t('按场序填满')" /><ElOption value="proportional" :label="t('按容量均衡')" />
            </ElSelect>
          </label>
          <label>{{ t('座号规则') }}
            <ElSelect :model-value="draft.numbering_mode" :disabled="!editable" @change="setOption('numbering_mode', $event)">
              <ElOption value="snake_column" :label="t('按列往返蛇形')" /><ElOption value="row_major" :label="t('按排顺序')" />
            </ElSelect>
          </label>
          <label>{{ t('考号前缀（可选）') }} <ElInput v-model="draft.exam_no_prefix" :disabled="!editable" /></label>
          <label>{{ t('随机种子') }} <ElInput v-model="draft.seed" :disabled="!editable" /></label>
          <ElButton v-if="!draft.confirmed" :disabled="!editable || !evaluation.candidate_count" @click="save(false, true)">{{ t('保存并补发考号') }}</ElButton>
        </div>
        <p v-if="capacityGap" class="exam-error" role="status">{{ t('参考 {0} 人、可用 {1} 座、缺 {2} 席', evaluation.candidate_count, evaluation.capacity, capacityGap) }}</p>
      </div>

      <div class="exam-panel">
        <div class="exam-toolbar">
          <h2>{{ t('考场平面图') }}</h2>
          <div v-if="!draft.confirmed" class="exam-actions">
            <ElSelect v-model="classroomId" filterable :disabled="!editable" :placeholder="t('选择教室模板')">
              <ElOption v-for="source in sources.classrooms" :key="source.classroom_id" :value="source.classroom_id"
                :label="`${source.class_name} · ${source.name} · ${t('{0} 座', source.seat_count)}`" />
            </ElSelect>
            <ElButton :disabled="!editable || classroomId == null" @click="addRoom">{{ t('添加考场') }}</ElButton>
            <ElButton :disabled="!editable || !previous" @click="undo">{{ t('撤销上一步') }}</ElButton>
          </div>
        </div>
        <div v-if="draft.rooms.length" class="exam-tabs" :aria-label="t('切换考场')">
          <button v-for="room in draft.rooms" :key="room.id" type="button" :aria-pressed="room.id === roomId"
            :disabled="busy" @click="roomId = room.id; highlighted = null">
            <strong>{{ room.room_code }} · {{ room.room_name }}</strong>
            <small>{{ statsById.get(room.id)?.assigned_count }} / {{ statsById.get(room.id)?.capacity }} · {{ t('{0} 对冲突', statsById.get(room.id)?.conflict_count) }}</small>
          </button>
        </div>
        <p v-else class="exam-muted">{{ t('请从教室模板添加考场') }}</p>
        <template v-if="currentRoom">
          <div v-if="!draft.confirmed" class="exam-fields exam-room-fields" :key="currentRoom.id">
            <label>
              <span class="form-label is-required">{{ t('考场编号') }}</span>
              <ElInput v-model="roomForm.room_code" :disabled="!editable" aria-required="true" @change="updateRoom('room_code', $event)" />
            </label>
            <label>
              <span class="form-label is-required">{{ t('考场名称') }}</span>
              <ElInput v-model="roomForm.room_name" :disabled="!editable" aria-required="true" @change="updateRoom('room_name', $event)" />
            </label>
            <div class="exam-actions">
              <ElButton :disabled="!editable || draft.rooms[0]?.id === roomId" @click="moveRoom(-1)">{{ t('考场前移') }}</ElButton>
              <ElButton :disabled="!editable || draft.rooms.at(-1)?.id === roomId" @click="moveRoom(1)">{{ t('考场后移') }}</ElButton>
              <ElButton type="danger" plain :disabled="!editable" @click="removeRoom">{{ t('移除考场') }}</ElButton>
            </div>
          </div>
          <div v-show="!preview || (!previewHidden && !concealed)" ref="previewRoot"
            :class="{ 'exam-preview': preview }" :inert="preview && (previewHidden || concealed)"
            :role="preview ? 'dialog' : undefined" :aria-modal="preview || undefined"
            :aria-label="preview ? t('考场平面图') : undefined" tabindex="-1" @keydown.esc.stop="closePreview">
            <div class="exam-toolbar exam-grid-tools">
              <div class="exam-actions">
                <ElButton :type="!teacher ? 'primary' : ''" @click="teacher = false">{{ t('学生视角') }}</ElButton>
                <ElButton :type="teacher ? 'primary' : ''" @click="teacher = true">{{ t('教师视角') }}</ElButton>
                <ElButton v-if="!preview" :disabled="busy" data-exam-preview-open @click="openPreview">{{ t('全屏预览') }}</ElButton>
                <ElButton v-else @click="closePreview">{{ t('退出预览') }}</ElButton>
              </div>
              <div v-if="!draft.confirmed && !preview" class="exam-actions">
                <ElButton :type="sealing ? 'warning' : ''" :disabled="!editable" @click="sealing = !sealing; selection = null">{{ t('封座设置') }}</ElButton>
                <ElButton :disabled="!editable || selection == null || !draft.assignments.some(a => a.candidate_id === selection)" @click="toggleLock">{{ t(selectedLocked ? '解锁座位' : '锁定座位') }}</ElButton>
              </div>
            </div>
            <h3 v-if="preview">{{ currentRoom.room_code }} · {{ currentRoom.room_name }}</h3>
            <p v-if="sealing && !preview" class="exam-info">{{ t('点击座位封座或恢复。封座后，未锁定考生回到未排座名单。') }}</p>
            <p v-else-if="selection != null && !preview" class="exam-info">
              {{ t('已选 {0}，点击目标座位移动或交换', candidatesById.get(selection)?.student_name) }}
              <button type="button" class="exam-link" @click="selection = null">{{ t('取消选择') }}</button>
            </p>
            <div class="exam-scroll" ref="gridRoot">
              <div class="exam-plan" :class="`podium-${displayPodium}`">
                <div class="exam-podium">{{ t('讲台') }}</div>
                <div class="exam-cell-grid" :style="{ gridTemplateColumns: `42px repeat(${columns.length}, minmax(105px, 1fr))` }">
                  <span class="exam-coordinate">{{ t('排／列') }}</span>
                  <span v-for="column in columns" :key="column" class="exam-coordinate">{{ column }}</span>
                  <template v-for="row in rows" :key="row">
                    <span class="exam-coordinate">{{ row }}</span>
                    <template v-for="column in columns" :key="column">
                      <button v-if="slotsByKey.has(seatKey(row, column))" type="button" class="exam-seat"
                        :data-seat="seatKey(row, column)"
                        :class="{ conflict: !preview && slotsByKey.get(seatKey(row, column)).conflict,
                          highlighted: !preview && highlighted === seatKey(row, column),
                          chosen: !preview && selection != null && slotsByKey.get(seatKey(row, column)).assignment?.candidate_id === selection,
                          unavailable: slotsByKey.get(seatKey(row, column)).kind !== 'seat' || slotsByKey.get(seatKey(row, column)).disabled }"
                        :disabled="preview || !editable || slotsByKey.get(seatKey(row, column)).kind !== 'seat' || (!sealing && slotsByKey.get(seatKey(row, column)).disabled)"
                        @click="clickSeat(slotsByKey.get(seatKey(row, column)))">
                        <template v-for="cell in [slotsByKey.get(seatKey(row, column))]" :key="seatKey(row, column)">
                          <template v-if="cell.seat_no">
                            <small>{{ t('座号') }} {{ cell.seat_no }}<span v-if="cell.assignment?.locked"> · {{ t('锁定') }}</span></small>
                            <strong>{{ cell.name || t('空座') }}</strong>
                            <small v-if="cell.class_name">{{ cell.class_name }}</small>
                            <small v-if="cell.exam_no">{{ cell.exam_no }}</small>
                          </template>
                          <small v-else>{{ t(cell.kind === 'aisle' ? '过道' : cell.disabled ? '封座' : '不可用') }}</small>
                        </template>
                      </button>
                      <span v-else class="exam-hole" aria-hidden="true"></span>
                    </template>
                  </template>
                </div>
              </div>
            </div>
          </div>
          <details v-if="evaluation.conflicts.length" class="exam-details">
            <summary>{{ t('同班四邻域冲突（{0} 对）', evaluation.conflicts.length) }}</summary>
            <ul class="exam-conflicts">
              <li v-for="conflict in evaluation.conflicts" :key="`${conflict.room_id}:${conflict.seat_a}:${conflict.seat_b}`">
                <button type="button" class="exam-link" :disabled="busy" @click="locate(conflict)">
                  {{ conflict.room_code }} · {{ conflict.class_name }} · {{ conflict.seat_a }} {{ conflict.student_a }} / {{ conflict.seat_b }} {{ conflict.student_b }}
                </button>
              </li>
            </ul>
          </details>
        </template>
      </div>
    </template>

    <WorkflowHelp v-model="helpOpen" title="考场编排帮助" :steps="helpSteps" :tip="helpTip" />
  </section>
</template>

<style scoped>
.exam-workspace {
  display: grid;
  gap: 16px;
  padding: 24px 28px 40px;
  color: var(--ink-primary);
  min-width: 0;
}
/* Preserve option label stacking without promoting the controls to separate 3D layers. */
.exam-workspace :deep(.el-input__wrapper),
.exam-workspace :deep(.el-select__wrapper) {
  isolation: isolate;
  transform: none;
}
.exam-panel {
  min-width: 0;
  padding: 18px 20px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  box-shadow: var(--card-shadow);
}
.exam-toolbar, .exam-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.exam-toolbar { justify-content: space-between; margin-bottom: 12px; }
.exam-toolbar h2 { margin: 0; font-size: var(--fs-body); font-weight: 600; color: var(--ink-primary); }
.exam-toolbar .el-button + .el-button, .exam-export .el-button + .el-button { margin-left: 0; }
.exam-fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 12px; align-items: end; }
.exam-fields label { display: grid; gap: 5px; font-size: var(--fs-meta); color: var(--ink-secondary); }
.exam-fields > .el-button { height: auto; min-height: 32px; padding-block: 6px; white-space: normal; line-height: 1.3; text-align: center; }
.exam-actions .el-select { width: 220px; flex: none; }
.exam-room-fields { margin: 14px 0; grid-template-columns: minmax(140px, 1fr) minmax(200px, 1.4fr) auto; }
@media (max-width: 960px) {
  .exam-room-fields { grid-template-columns: 1fr; }
}
.exam-details { margin-top: 12px; }
.exam-details summary { cursor: pointer; padding: 5px 0; font-size: var(--fs-body); font-weight: 500; color: var(--ink-primary); }
.exam-export { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; padding-top: 8px; }
.exam-export .el-select { width: 180px; }
.exam-check { font-size: var(--fs-meta); color: var(--ink-secondary); }
.exam-add-students { margin-top: 8px; }
.exam-scroll { overflow: auto; }
.exam-list { width: 100%; text-align: left; border-collapse: collapse; white-space: nowrap; font-size: var(--fs-body); }
.exam-list thead th { background: var(--bg-table-head); color: var(--ink-secondary); font-size: var(--fs-meta); font-weight: 600; }
.exam-list th, .exam-list td { padding: 10px 12px; border-bottom: 1px solid var(--border-hairline); }
.exam-list tbody tr:hover { background: var(--bg-subtle); }
.exam-list small, .exam-candidates small { display: block; font-size: var(--fs-meta); color: var(--ink-muted); }
.exam-info, .exam-error { padding: 10px 14px; border-radius: var(--radius-sm); margin: 8px 0; font-size: var(--fs-meta); }
.exam-info { background: var(--primary-tint); border: 1px solid var(--primary-border); color: var(--primary); }
.exam-error { color: var(--status-danger); background: var(--status-danger-bg); border: 1px solid var(--status-danger-border); }
.exam-muted { font-size: var(--fs-meta); color: var(--ink-muted); }
.exam-candidates, .exam-conflicts { list-style: none; margin: 8px 0 0; padding: 0; max-height: 240px; overflow: auto; }
.exam-candidates li { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; padding: 6px 4px; border-bottom: 1px solid var(--border-hairline); }
.exam-candidates li span:first-child { min-width: min(240px, 100%); }
.exam-tabs { display: flex; gap: 8px; overflow: auto; padding: 2px; }
.exam-tabs button {
  text-align: left;
  white-space: nowrap;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  padding: 8px 12px;
  background: var(--bg-subtle);
  color: var(--ink-primary);
  font: inherit;
  font-size: var(--fs-body);
  transition: border-color 140ms var(--ease), background-color 140ms var(--ease);
}
.exam-tabs button:hover:not(:disabled) { border-color: var(--border-strong); background: var(--bg-surface); }
.exam-tabs button[aria-pressed=true] { border-color: var(--primary); background: var(--primary-tint); color: var(--primary); }
.exam-tabs small { display: block; margin-top: 3px; font-size: var(--fs-meta); color: var(--ink-muted); }
.exam-grid-tools { margin: 12px 0; }
.exam-plan {
  display: grid;
  width: max-content;
  min-width: 100%;
  grid-template-areas: 'podium' 'cells';
  gap: 10px;
  padding: 16px 18px 18px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  background-color: var(--bg-canvas);
  background-image: radial-gradient(var(--canvas-dot) 1px, transparent 1px);
  background-size: 20px 20px;
}
.exam-plan.podium-back { grid-template-areas: 'cells' 'podium'; }
.exam-plan.podium-left { grid-template-areas: 'podium cells'; grid-template-columns: 56px auto; }
.exam-plan.podium-right { grid-template-areas: 'cells podium'; grid-template-columns: auto 56px; }
.exam-podium {
  grid-area: podium;
  display: grid;
  place-content: center;
  min-height: 32px;
  border: 1px solid var(--border-hairline);
  border-bottom: 2px solid var(--primary);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--ink-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
  letter-spacing: 3px;
  text-align: center;
  overflow-wrap: anywhere;
  box-shadow: var(--shadow-xs);
}
.exam-cell-grid { grid-area: cells; display: grid; gap: 6px; }
.exam-coordinate { display: grid; place-content: center; min-height: 24px; font-size: var(--fs-meta); color: var(--ink-muted); font-weight: 500; }
.exam-seat, .exam-hole { min-height: 72px; overflow-wrap: anywhere; }
.exam-seat {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 2px;
  padding: 6px 5px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--ink-primary);
  box-shadow: var(--shadow-xs);
  font: inherit;
  transition: border-color 140ms var(--ease), box-shadow 140ms var(--ease), background-color 140ms var(--ease);
}
.exam-seat:hover:not(:disabled) { border-color: var(--primary); box-shadow: var(--shadow-sm); }
.exam-seat strong { font-size: var(--fs-body); font-weight: 600; }
.exam-seat small { font-size: var(--fs-meta); color: var(--ink-muted); }
.exam-seat.unavailable { background: var(--bg-subtle); border-style: dashed; border-color: var(--border-strong); box-shadow: none; color: var(--ink-muted); }
.exam-seat.conflict { border-color: var(--status-warn); background: var(--status-warn-bg); }
.exam-seat.chosen, .exam-seat.highlighted { outline: 2px solid var(--primary); outline-offset: -2px; box-shadow: var(--focus-ring); }
.exam-seat:not(:disabled), .exam-tabs button:not(:disabled) { cursor: pointer; }
.exam-link { background: none; border: 0; color: var(--primary); cursor: pointer; text-align: left; font: inherit; font-size: var(--fs-meta); }
.exam-link:hover { color: var(--primary-hover); text-decoration: underline; }
.exam-preview { position: fixed; inset: 0; z-index: 5000; padding: 24px 28px; overflow: auto; background: var(--bg-canvas); color: var(--ink-primary); }

@media (max-width: 1020px) {
  .exam-workspace {
    padding: 16px 16px 28px;
  }
}
</style>
