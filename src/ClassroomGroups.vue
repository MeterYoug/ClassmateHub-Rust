<script setup>
import { computed, inject, onBeforeUnmount, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ElAlert, ElButton, ElCheckbox, ElEmpty, ElInput, ElInputNumber, ElRadioButton, ElRadioGroup, ElTag } from 'element-plus'
import { Download, FullScreen, Plus, Refresh } from '@element-plus/icons-vue'
import GroupProjection from './GroupProjection.vue'
import { UiSelect } from './components/ui/index.js'
import { locale, localizeMessage, t } from './i18n.js'
import { confirmAction, notifySuccess } from './ui.js'

const props = defineProps({
  classId: { type: Number, default: null },
  className: { type: String, default: '' },
  drafts: { type: Map, required: true },
})
const concealed = inject('workspaceConcealed', ref(false))
const inputs = ref(null)
const loadedClass = ref(null)
const error = ref('')
const rosterChanged = ref(false)
const loading = ref(false)
const operation = ref('')
const swapSelection = ref(null)
const projection = ref(null)
let requestSeq = 0

const state = computed(() => props.drafts.get(props.classId))
const draft = computed(() => state.value?.draft)
const groups = computed(() => draft.value?.groups ?? [])
const students = computed(() => new Map((inputs.value?.students ?? []).map(student => [student.id, student])))
const assigned = computed(() => new Map(groups.value.flatMap(group => group.member_ids.map(id => [id, group.id]))))
const unassigned = computed(() => [...students.value.keys()].filter(id => !assigned.value.has(id)))
const ready = computed(() => !concealed.value && props.classId != null && loadedClass.value === props.classId && !!inputs.value && !loading.value)
const busy = computed(() => !!operation.value || !!projection.value)
const configChanged = computed(() => draft.value && JSON.stringify(state.value.config) !== JSON.stringify(draft.value.config))
const sizeGap = computed(() => {
  if (!groups.value.length) return 0
  const counts = groups.value.map(group => group.member_ids.length)
  return Math.max(...counts) - Math.min(...counts)
})
const relationshipStats = computed(() => {
  if (!draft.value?.config.apply_relations || !inputs.value) return null
  const relations = inputs.value.relations
  const isAssigned = relation => assigned.value.has(relation.first) && assigned.value.has(relation.second)
  const sameGroup = relation => assigned.value.get(relation.first) === assigned.value.get(relation.second)
  const avoid = relations.filter(relation => relation.kind === 'avoid_pair')
  const prefer = relations.filter(relation => relation.kind === 'prefer_pair')
  return {
    separated: avoid.filter(relation => isAssigned(relation) && !sameGroup(relation)).length,
    avoid: avoid.length,
    together: prefer.filter(relation => isAssigned(relation) && sameGroup(relation)).length,
    prefer: prefer.length,
    violations: avoid.filter(relation => isAssigned(relation) && sameGroup(relation)).length,
  }
})

defineExpose({ isBusy: () => busy.value, hasUnsavedChanges: () => false })

function defaultState() {
  return {
    config: { mode: 'random', sizing: 'by_count', groupCount: 4, maxSize: 6, seed: '0', balance_gender: true, balance_score_level: true, spread_discipline: true, apply_relations: false },
    draft: null,
    original: null,
    previous: null,
  }
}

function copyDraft(value) {
  return value && JSON.parse(JSON.stringify(value))
}

function messageOf(failure) {
  return typeof failure === 'string' ? failure : failure?.message ?? '操作失败'
}

function remember() {
  state.value.previous = { draft: copyDraft(draft.value), original: copyDraft(state.value.original) }
}

function prune(value, ids) {
  if (!value) return false
  let changed = false
  for (const group of value.groups) {
    const filtered = group.member_ids.filter(id => ids.has(id))
    if (filtered.length !== group.member_ids.length) changed = true
    group.member_ids = filtered
    if (!filtered.includes(group.leader_id)) group.leader_id = null
  }
  for (const id of Object.keys(value.aliases)) {
    if (!ids.has(Number(id))) delete value.aliases[id]
  }
  return changed
}

async function loadInputs() {
  const seq = ++requestSeq
  loadedClass.value = null
  inputs.value = null
  error.value = ''
  rosterChanged.value = false
  operation.value = ''
  swapSelection.value = null
  projection.value = null
  const classId = props.classId
  if (classId == null || concealed.value) {
    loading.value = false
    return
  }
  const isNewDraft = !props.drafts.has(classId)
  if (isNewDraft) props.drafts.set(classId, defaultState())
  loading.value = true
  try {
    const result = await invoke('list_group_inputs', { classId })
    if (seq !== requestSeq || props.classId !== classId || concealed.value) return
    const cached = state.value
    if (isNewDraft) cached.config.groupCount = Math.max(1, Math.min(4, result.students.length))
    const ids = new Set(result.students.map(student => student.id))
    rosterChanged.value = prune(cached.draft, ids)
    prune(cached.original, ids)
    prune(cached.previous?.draft, ids)
    prune(cached.previous?.original, ids)
    inputs.value = result
    loadedClass.value = classId
  } catch (failure) {
    if (seq === requestSeq) error.value = messageOf(failure)
  } finally {
    if (seq === requestSeq) loading.value = false
  }
}

function nextSeed() {
  const values = globalThis.crypto.getRandomValues(new Uint32Array(2))
  return ((BigInt(values[0]) << 32n) | BigInt(values[1])).toString()
}

async function generate(changeSeed = false) {
  if (!ready.value || busy.value) return
  const config = { ...state.value.config }
  if (changeSeed) config.seed = nextSeed()
  error.value = ''
  if (!/^\d+$/.test(config.seed.trim()) || BigInt(config.seed.trim()) > 18446744073709551615n) {
    error.value = '随机种子须为 0 至 18446744073709551615 的整数'
    return
  }
  config.seed = BigInt(config.seed.trim()).toString()
  const size = config.sizing === 'by_count' ? config.groupCount : config.maxSize
  if (!Number.isSafeInteger(size) || size < 1) {
    error.value = '组数或每组人数必须为正整数'
    return
  }
  const seq = ++requestSeq
  const classId = props.classId
  operation.value = 'generate'
  const request = {
    class_id: classId,
    mode: config.mode,
    sizing: config.sizing === 'by_count' ? { kind: 'by_count', group_count: size } : { kind: 'by_max_size', max_size: size },
    seed: config.seed,
    balance_gender: config.balance_gender,
    balance_score_level: config.balance_score_level,
    spread_discipline: config.spread_discipline,
    apply_relations: config.apply_relations,
  }
  try {
    const result = await invoke('generate_groups', { request })
    if (seq !== requestSeq || !ready.value) return
    const members = result.groups.flatMap(group => group.member_ids)
    if (members.length !== students.value.size || members.some(id => !students.value.has(id))) {
      await loadInputs()
      rosterChanged.value = true
      return
    }
    remember()
    state.value.config = config
    state.value.draft = {
      config: { ...config }, maxSize: result.max_group_size, aliases: { ...draft.value?.aliases },
      groups: result.groups.map((group, index) => ({ ...group, id: index + 1, number: index + 1, name: '' })),
    }
    state.value.original = copyDraft(draft.value)
    rosterChanged.value = false
    swapSelection.value = null
  } catch (failure) {
    if (seq === requestSeq) error.value = messageOf(failure)
  } finally {
    if (seq === requestSeq) operation.value = ''
  }
}

function groupName(group) {
  return group.name || t('第 {0} 组', group.number)
}

function displayName(id) {
  return draft.value?.aliases[id] || students.value.get(id)?.name || ''
}

function editDraft(edit) {
  if (!ready.value || busy.value || !draft.value) return
  const candidate = copyDraft(draft.value)
  try {
    edit(candidate)
    if (JSON.stringify(candidate) === JSON.stringify(draft.value)) return
    remember()
    state.value.draft = candidate
    error.value = ''
    swapSelection.value = null
  } catch (failure) {
    error.value = messageOf(failure)
  }
}

function validatePlacement(candidate, moved) {
  const locations = new Map(candidate.groups.flatMap(group => group.member_ids.map(id => [id, group.id])))
  const destinations = new Set(moved.map(id => locations.get(id)).filter(id => id != null))
  if (candidate.maxSize != null && candidate.groups.some(group => destinations.has(group.id) && group.member_ids.length > candidate.maxSize)) {
    throw new Error('目标组已达到人数上限')
  }
  if (!candidate.config.apply_relations) return
  const conflict = inputs.value.relations.some(({ first, second, kind }) =>
    kind === 'avoid_pair' && (moved.includes(first) || moved.includes(second))
    && locations.has(first) && locations.get(first) === locations.get(second))
  if (conflict) throw new Error('这次移动或交换违反禁止同组关系')
}

function moveStudent(id, destination) {
  editDraft(candidate => {
    const from = candidate.groups.find(group => group.member_ids.includes(id))
    const to = candidate.groups.find(group => group.id === destination)
    if (from === to || !students.value.has(id)) return
    if (from) {
      from.member_ids = from.member_ids.filter(member => member !== id)
      if (from.leader_id === id) from.leader_id = null
    }
    if (to) to.member_ids.push(id)
    validatePlacement(candidate, [id])
  })
}

function selectSwap(id) {
  if (!ready.value || busy.value) return
  if (swapSelection.value == null || swapSelection.value === id) {
    swapSelection.value = swapSelection.value === id ? null : id
    return
  }
  const first = swapSelection.value
  swapSelection.value = null
  editDraft(candidate => {
    const a = candidate.groups.find(group => group.member_ids.includes(first))
    const b = candidate.groups.find(group => group.member_ids.includes(id))
    if (a === b) return
    for (const [group, outgoing, incoming] of [[a, first, id], [b, id, first]]) {
      if (!group) continue
      group.member_ids = group.member_ids.map(member => member === outgoing ? incoming : member)
      if (group.leader_id === outgoing) group.leader_id = null
    }
    validatePlacement(candidate, [first, id])
  })
}

function toggleLeader(groupId, id) {
  editDraft(candidate => {
    const group = candidate.groups.find(group => group.id === groupId)
    if (group.member_ids.includes(id)) group.leader_id = group.leader_id === id ? null : id
  })
}

function renameGroup(groupId, name) {
  editDraft(candidate => { candidate.groups.find(group => group.id === groupId).name = name.trim() })
}

function renameStudent(id, name) {
  editDraft(candidate => {
    const alias = name.trim()
    if (!alias || alias === students.value.get(id)?.name) delete candidate.aliases[id]
    else candidate.aliases[id] = alias
  })
}

function addGroup() {
  editDraft(candidate => {
    const number = candidate.groups.reduce((max, group) => Math.max(max, group.number), 0) + 1
    candidate.groups.push({ id: number, number, name: '', member_ids: [], leader_id: null })
  })
}

function removeGroup(id) {
  editDraft(candidate => {
    if (candidate.groups.find(group => group.id === id)?.member_ids.length) throw new Error('只能删除空组')
    candidate.groups = candidate.groups.filter(group => group.id !== id)
  })
}

function undo() {
  if (!ready.value || busy.value || !state.value?.previous) return
  const previous = state.value.previous
  state.value.draft = previous.draft
  state.value.original = previous.original
  state.value.previous = null
  swapSelection.value = null
  error.value = ''
}

function restoreGenerated() {
  if (!ready.value || busy.value || !state.value.original) return
  remember()
  state.value.draft = copyDraft(state.value.original)
  swapSelection.value = null
  error.value = ''
}

function groupStats(group) {
  return [
    ['性别', ['男', '女'], 'gender'],
    ['成绩等级', ['A', 'B', 'C', 'D', 'E'], 'score_level'],
    ['纪律等级', ['正常', '关注', '重点关注'], 'discipline'],
  ].map(([label, values, field]) => ({
    label,
    items: values.map(value => [value, group.member_ids.filter(id => students.value.get(id)?.[field] === value).length]),
  }))
}

function outputGroups() {
  return groups.value.map(group => ({
    name: groupName(group),
    members: group.member_ids.filter(id => students.value.has(id)).map(id => ({
      display_name: displayName(id),
      is_leader: id === group.leader_id,
    })),
  }))
}

async function share(action) {
  if (!ready.value || busy.value || !groups.value.length) return
  if (relationshipStats.value?.violations) {
    error.value = '当前分组违反禁止同组关系，请先调整分组'
    return
  }
  const seq = ++requestSeq
  operation.value = action
  error.value = ''
  try {
    if (unassigned.value.length && !(await confirmAction(t('还有 {0} 名学生未分组，确定排除这些学生并继续吗？', unassigned.value.length), {
      confirmText: '排除并继续', cancelText: '返回补齐',
    }))) return
    if (seq !== requestSeq || !ready.value) return
    const safeGroups = outputGroups()
    if (action === 'project') {
      projection.value = safeGroups
    } else {
      const saved = await invoke('export_groups', { className: props.className, groups: safeGroups, locale: locale.value })
      if (seq === requestSeq && ready.value && saved) notifySuccess('课堂分组已导出')
    }
  } catch (failure) {
    if (seq === requestSeq) error.value = messageOf(failure)
  } finally {
    if (seq === requestSeq) operation.value = ''
  }
}

watch(() => props.classId, loadInputs, { immediate: true, flush: 'sync' })
watch(concealed, hidden => {
  if (hidden) {
    requestSeq += 1
    operation.value = ''
  } else if (loadedClass.value !== props.classId) {
    void loadInputs()
  }
}, { flush: 'sync' })
onBeforeUnmount(() => { requestSeq += 1 })
const moveTargetOptions = computed(() => [
  ...groups.value.map(target => ({ value: target.id, label: groupName(target) })),
  { value: 0, label: t('未分组学生') },
])
const unassignedTargetOptions = computed(() => [
  { value: 0, label: t('未分组学生') },
  ...groups.value.map(target => ({ value: target.id, label: groupName(target) })),
])
</script>

<template>
  <section class="content group-page">
    <ElEmpty v-if="!classId" :description="t('请先选择班级')" />
    <template v-else>
      <ElAlert v-if="error" type="error" :title="localizeMessage(error)" :closable="false" show-icon />
      <p v-if="loading" role="status">{{ t('正在加载学生名单…') }}</p>
      <ElButton v-else-if="!ready" @click="loadInputs">{{ t('重新加载') }}</ElButton>
      <template v-else>
        <section class="group-panel">
          <div class="group-config">
            <div><span>{{ t('分组模式') }}</span>
              <ElRadioGroup v-model="state.config.mode" :disabled="busy">
                <ElRadioButton value="random">{{ t('随机分组') }}</ElRadioButton>
                <ElRadioButton value="balanced">{{ t('条件分组') }}</ElRadioButton>
              </ElRadioGroup>
            </div>
            <div><span>{{ t('分组方式') }}</span>
              <ElRadioGroup v-model="state.config.sizing" :disabled="busy">
                <ElRadioButton value="by_count">{{ t('按组数') }}</ElRadioButton>
                <ElRadioButton value="by_max_size">{{ t('按每组上限') }}</ElRadioButton>
              </ElRadioGroup>
            </div>
            <label v-if="state.config.sizing === 'by_count'">{{ t('组数') }}
              <ElInputNumber v-model="state.config.groupCount" :min="1" :step-strictly="true" :disabled="busy" />
            </label>
            <label v-else>{{ t('每组最多人数') }}
              <ElInputNumber v-model="state.config.maxSize" :min="1" :step-strictly="true" :disabled="busy" />
            </label>
            <label>{{ t('随机种子') }}
              <ElInput v-model="state.config.seed" inputmode="numeric" maxlength="20" :disabled="busy" />
            </label>
          </div>
          <div v-if="state.config.mode === 'balanced'" class="group-actions">
            <ElCheckbox v-model="state.config.balance_gender" :disabled="busy">{{ t('性别均衡') }}</ElCheckbox>
            <ElCheckbox v-model="state.config.balance_score_level" :disabled="busy">{{ t('档案成绩等级均衡') }}</ElCheckbox>
            <ElCheckbox v-model="state.config.spread_discipline" :disabled="busy">{{ t('分散纪律关注学生') }}</ElCheckbox>
          </div>
          <ElCheckbox v-model="state.config.apply_relations" :disabled="busy">{{ t('应用学生关系') }}</ElCheckbox>
          <p class="group-hint">{{ t('来自学生关系管理。不能同桌或相邻的学生禁止同组，优先同桌的学生尽量同组。') }}</p>
          <p v-if="state.config.apply_relations" class="group-hint">{{ t('禁止同组 {0} 对，尽量同组 {1} 对', inputs.avoid_pair_count, inputs.prefer_pair_count) }}</p>
          <div class="group-actions">
            <ElButton type="primary" :disabled="busy" :loading="operation === 'generate'" @click="generate()">{{ t('生成分组') }}</ElButton>
            <ElButton :icon="Refresh" :disabled="busy" @click="generate(true)">{{ t('换一批') }}</ElButton>
            <ElButton v-if="state.previous" :disabled="busy" @click="undo">{{ t('撤销上一步') }}</ElButton>
            <ElButton v-if="state.original" :disabled="busy" @click="restoreGenerated">{{ t('恢复本次生成结果') }}</ElButton>
          </div>
        </section>

        <ElAlert v-if="rosterChanged" type="warning" :title="t('学生名单已变化，已移除停用或不存在的成员。')" :closable="false" show-icon />
        <template v-if="draft">
          <ElAlert v-if="configChanged" type="info" :title="t('当前草稿沿用生成时的条件。重新生成后应用新条件。')" :closable="false" show-icon />
          <div class="group-toolbar">
            <div class="group-actions">
              <ElTag :type="sizeGap > 1 ? 'warning' : 'info'">{{ t('组间最多相差 {0} 人', sizeGap) }}</ElTag>
              <ElTag v-if="unassigned.length" type="warning">{{ t('未分组 {0} 人', unassigned.length) }}</ElTag>
              <ElTag v-if="relationshipStats">{{ t('禁止同组已满足 {0}/{1}，尽量同组已满足 {2}/{3}', relationshipStats.separated, relationshipStats.avoid, relationshipStats.together, relationshipStats.prefer) }}</ElTag>
            </div>
            <div class="group-actions">
              <ElButton :icon="Plus" :disabled="busy" @click="addGroup">{{ t('新增空组') }}</ElButton>
              <ElButton :icon="Download" :disabled="busy || !groups.length" :loading="operation === 'export'" @click="share('export')">{{ t('导出 Excel') }}</ElButton>
              <ElButton type="primary" :icon="FullScreen" :disabled="busy || !groups.length" @click="share('project')">{{ t('全屏投屏') }}</ElButton>
            </div>
          </div>
          <p v-if="swapSelection != null" role="status">{{ t('已选中 {0}，请选择另一名学生交换位置。', displayName(swapSelection)) }}</p>
          <div class="group-cards">
            <article v-for="group in groups" :key="group.id" class="group-panel">
              <header class="group-card-header">
                <ElInput :model-value="groupName(group)" :aria-label="t('小组名称')" maxlength="80" :disabled="busy" @change="name => renameGroup(group.id, name)" />
                <ElTag>{{ t('{0} 人', group.member_ids.length) }}</ElTag>
                <ElButton link type="danger" :disabled="busy" @click="removeGroup(group.id)">{{ t('删除组') }}</ElButton>
              </header>
              <details class="group-stats">
                <summary>{{ t('查看组内统计') }}</summary>
                <p v-for="stat in groupStats(group)" :key="stat.label">
                  {{ t(stat.label) }} <span v-for="[label, count] in stat.items" :key="label">{{ t(label) }} {{ count }}</span>
                </p>
              </details>
              <div v-for="id in group.member_ids" :key="id" class="group-member" v-show="students.has(id)">
                <ElInput :model-value="displayName(id)" :aria-label="t('展示称呼')" maxlength="80" :disabled="busy" @change="name => renameStudent(id, name)" />
                <div class="group-actions">
                  <ElButton link type="primary" :disabled="busy" @click="toggleLeader(group.id, id)">{{ t(group.leader_id === id ? '取消组长' : '设为组长') }}</ElButton>
                  <ElButton link :type="swapSelection === id ? 'primary' : 'info'" :aria-pressed="swapSelection === id" :disabled="busy" @click="selectSwap(id)">{{ t('交换') }}</ElButton>
                  <UiSelect
                    size="small"
                    :aria-label="t('移动学生')"
                    :model-value="group.id"
                    :options="moveTargetOptions"
                    :disabled="busy"
                    @change="val => moveStudent(id, Number(val))"
                  />
                </div>
              </div>
            </article>
            <article v-if="unassigned.length" class="group-panel group-pool">
              <h3>{{ t('未分组学生') }}</h3>
              <div v-for="id in unassigned" :key="id" class="group-member">
                <ElInput :model-value="displayName(id)" :aria-label="t('展示称呼')" maxlength="80" :disabled="busy" @change="name => renameStudent(id, name)" />
                <div class="group-actions">
                  <ElButton link :type="swapSelection === id ? 'primary' : 'info'" :aria-pressed="swapSelection === id" :disabled="busy" @click="selectSwap(id)">{{ t('交换') }}</ElButton>
                  <UiSelect
                    size="small"
                    :aria-label="t('移动学生')"
                    :model-value="0"
                    :options="unassignedTargetOptions"
                    :disabled="busy"
                    @change="val => moveStudent(id, Number(val))"
                  />
                </div>
              </div>
            </article>
          </div>
        </template>
      </template>
    </template>
    <GroupProjection v-if="projection" :groups="projection" @close="projection = null" />
  </section>
</template>

<style scoped>
.group-page { display: grid; gap: 14px; }
.group-panel { min-width: 0; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); padding: 14px; background: var(--bg-surface); box-shadow: var(--card-shadow); }
.group-config, .group-toolbar, .group-actions, .group-card-header { display: flex; align-items: center; gap: 8px 12px; flex-wrap: wrap; }
.group-config { align-items: end; }
.group-config > * { display: grid; gap: 5px; }
.group-config :deep(.el-input) { width: min(100%, 190px); }
.group-toolbar { justify-content: space-between; }
.group-actions :deep(.el-button), .group-actions :deep(.el-checkbox) { margin: 0; }
.group-hint, .group-stats { color: var(--ink-secondary); font-size: var(--fs-meta); margin: 6px 0 10px; }
.group-stats span { margin-inline-start: 8px; white-space: nowrap; }
.group-cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(300px, 100%), 1fr)); gap: 12px; align-items: start; }
.group-card-header :deep(.el-input) { width: auto; flex: 1 1 100px; }
.group-member { display: grid; gap: 5px; padding: 8px 0; border-top: 1px solid var(--border-hairline); }
.group-pool { background: var(--status-warn-bg); border-color: var(--status-warn-border); }
.group-pool h3 { margin: 0 0 10px; font-size: var(--fs-body); font-weight: 600; }
</style>
