<script setup>
import { computed, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { subjectLabel } from './classOptions.js'
import { t } from './i18n.js'
import { formatError } from './ui.js'
import { UiSelect } from './components/ui/index.js'

const props = defineProps({
  classId: Number,
  exams: { type: Array, required: true },
  currentExamId: Number,
  revision: Number,
  active: Boolean,
  focus: { type: Object, default: null },
})
const emit = defineEmits(['focus-handled'])

const view = ref('distribution')
const distributionId = ref(null)
const distributionSubjectId = ref(null)
const baseId = ref(null)
const targetId = ref(null)
const comparisonSubjectName = ref('')
const studentId = ref(null)
const trendSubjectName = ref('')
const search = ref('')
const sort = ref('student_no')

watch(() => props.classId, () => {
  distributionId.value = distributionSubjectId.value = baseId.value = targetId.value = studentId.value = null
  comparisonSubjectName.value = trendSubjectName.value = search.value = ''
})

function consumeFocus(focus) {
  if (!focus || !props.active) return
  if (focus.classId != null && focus.classId !== props.classId) return
  if (focus.reviewView === 'trend') {
    view.value = 'trend'
    if (focus.studentId != null) studentId.value = Number(focus.studentId)
    emit('focus-handled', focus.token)
  } else if (focus.reviewView === 'distribution') {
    view.value = 'distribution'
    if (focus.examId != null) distributionId.value = Number(focus.examId)
    emit('focus-handled', focus.token)
  }
}

watch(
  [() => props.focus, () => props.active, () => props.classId],
  ([focus]) => consumeFocus(focus),
  { immediate: true },
)

const classExams = computed(() => props.exams.filter(exam => exam.class_id === props.classId))

function dateOrder(value) {
  const match = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(value)
  if (!match) return Infinity
  const [year, month, day] = match.slice(1).map(Number)
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  return year > 0 && date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 && date.getUTCDate() === day ? date.getTime() : Infinity
}

const orderedExams = computed(() => [...classExams.value].sort((a, b) =>
  dateOrder(a.exam_date) - dateOrder(b.exam_date) || a.id - b.id,
))
const findExam = id => classExams.value.find(exam => exam.id === id)
const distributionExam = computed(() =>
  findExam(distributionId.value) ?? findExam(props.currentExamId) ?? orderedExams.value.at(-1),
)
const distributionSubject = computed(() => distributionExam.value?.subjects.find(subject => subject.id === distributionSubjectId.value))
const baseExam = computed(() => findExam(baseId.value) ?? orderedExams.value.at(-2))
const targetExam = computed(() => findExam(targetId.value) ?? orderedExams.value.at(-1))
const commonSubjects = computed(() => (baseExam.value?.subjects ?? []).map(subject => subject.name)
  .filter(name => targetExam.value?.subjects.some(subject => subject.name === name)))
const comparisonSubject = computed(() => commonSubjects.value.includes(comparisonSubjectName.value) ? comparisonSubjectName.value : '')
const trendSubjects = computed(() => [...new Set(orderedExams.value.flatMap(exam => exam.subjects.map(subject => subject.name)))])
const trendSubject = computed(() => trendSubjects.value.includes(trendSubjectName.value) ? trendSubjectName.value : '')
const visible = name => props.active && props.classId != null && view.value === name

function loadReview(command, request) {
  const value = ref(null)
  const loading = ref(false)
  const error = ref('')
  let sequence = 0
  watch([request, () => props.revision], async ([args, revision], _previous, onCleanup) => {
    const ticket = ++sequence
    const current = () => ticket === sequence && args === request.value && revision === props.revision
    onCleanup(() => { sequence += 1 })
    value.value = null
    error.value = ''
    loading.value = !!args
    if (!args) return
    try {
      const result = await invoke(command, args)
      if (current()) value.value = result
    } catch (failure) {
      if (current()) error.value = typeof failure === 'string' ? failure : failure?.message ?? '操作失败'
    } finally {
      if (current()) loading.value = false
    }
  }, { immediate: true })
  return { value, loading, error }
}

const { value: distribution, loading: distributionLoading, error: distributionError } = loadReview(
  'score_distribution', computed(() => visible('distribution') && distributionExam.value ? {
    examId: distributionExam.value.id, subjectId: distributionSubject.value?.id ?? null,
  } : null),
)
const { value: comparison, loading: comparisonLoading, error: comparisonError } = loadReview(
  'compare_exams', computed(() => visible('comparison') && baseExam.value && targetExam.value &&
    baseExam.value.id !== targetExam.value.id ? {
      classId: props.classId, baseExamId: baseExam.value.id, targetExamId: targetExam.value.id,
      subjectName: comparisonSubject.value || null,
    } : null),
)
const { value: roster, loading: rosterLoading, error: rosterError } = loadReview(
  'list_review_students', computed(() => visible('trend') ? { classId: props.classId } : null),
)
const trendStudent = computed(() => roster.value?.find(student => student.student_id === studentId.value) ?? roster.value?.[0])
const { value: trend, loading: trendLoading, error: trendError } = loadReview(
  'student_score_trend', computed(() => visible('trend') && trendStudent.value && orderedExams.value.length ? {
    classId: props.classId, studentId: trendStudent.value.student_id, subjectName: trendSubject.value || null,
  } : null),
)

const views = [
  ['distribution', '单科／总分分布'],
  ['comparison', '两场考试对比'],
  ['trend', '单生成绩趋势'],
]
const statuses = {
  scored: '已录入', absent: '缺考', unentered: '未录入', incomplete_total: '未形成总分',
  not_in_roster: '该场名单无记录', not_offered: '本场未开设该科目', not_applicable: '本场未设置计分科目',
}
const noValue = '—'
const formatScore = score => score == null ? noValue : (score / 100).toFixed(2).replace(/\.?0+$/, '')
const formatRate = bp => bp == null ? noValue : `${formatScore(bp)}%`
const signed = value => value > 0 ? '+' : ''
const scoreDelta = value => value == null ? noValue : signed(value) + formatScore(value)
const rankLabel = (rank, count) => rank == null ? noValue : `${rank} / ${count}`
const rateDelta = value => value == null ? noValue : t('{0} 个百分点', scoreDelta(value))
const statusLabel = status => t(statuses[status])
const incompleteReasons = (absent, unentered) => [
  absent && t('缺考'), unentered && t('未录入'),
].filter(Boolean).join(' · ')
const bandLabels = { 90: '[90%, 100%]', 80: '[80%, 90%)', 70: '[70%, 80%)', 60: '[60%, 70%)', 0: '<60%' }

const comparedRows = computed(() => {
  const query = search.value.trim().toLowerCase()
  const rows = (comparison.value?.rows ?? []).filter(row =>
    row.name.toLowerCase().includes(query) || row.student_no.toLowerCase().includes(query),
  )
  if (sort.value === 'student_no') return rows
  const field = sort.value
  return rows.sort((a, b) => {
    if (a[field] == null) return b[field] == null ? 0 : 1
    if (b[field] == null) return -1
    return field === 'target_rank' ? a[field] - b[field] : b[field] - a[field]
  })
})

const chartHeight = 198
const chartWidth = computed(() => Math.max(480, 72 + (trend.value?.points.length ?? 0) * 128))
const chartPoints = computed(() => {
  const points = trend.value?.points ?? []
  return points.map((point, index) => ({
    point,
    x: points.length === 1 ? chartWidth.value / 2 : 105 + index * (chartWidth.value - 181) / (points.length - 1),
  }))
})
const chartY = bp => 10 + (1 - bp / 10000) * chartHeight
function trendPath(field) {
  let hasPrevious = false
  return chartPoints.value.map(({ point, x }) => {
    const rate = point[field]
    if (rate == null) {
      hasPrevious = false
      return ''
    }
    const step = `${hasPrevious ? 'L' : 'M'} ${x} ${chartY(rate)}`
    hasPrevious = true
    return step
  }).filter(Boolean).join(' ')
}
const studentPath = computed(() => trendPath('score_rate_bp'))
const averagePath = computed(() => trendPath('class_average_rate_bp'))

const examSelectOptions = computed(() =>
  orderedExams.value.map(exam => ({ value: exam.id, label: exam.name })),
)
const distributionSubjectOptions = computed(() => [
  { value: '', label: t('总分') },
  ...(distributionExam.value?.subjects ?? []).map(subject => ({
    value: subject.id,
    label: subjectLabel(subject.name),
  })),
])
const baseExamOptions = computed(() =>
  orderedExams.value.map(exam => ({
    value: exam.id,
    label: exam.name,
    disabled: exam.id === targetExam.value?.id,
  })),
)
const targetExamOptions = computed(() =>
  orderedExams.value.map(exam => ({
    value: exam.id,
    label: exam.name,
    disabled: exam.id === baseExam.value?.id,
  })),
)
const comparisonSubjectOptions = computed(() => [
  { value: '', label: t('总分') },
  ...commonSubjects.value.map(name => ({ value: name, label: subjectLabel(name) })),
])
const sortOptions = computed(() => [
  { value: 'student_no', label: t('学号') },
  { value: 'score_delta', label: t('分差') },
  { value: 'rank_delta', label: t('名次变化') },
  { value: 'target_rank', label: t('对比考试名次') },
])
const trendStudentOptions = computed(() =>
  (roster.value ?? []).map(student => ({
    value: student.student_id,
    label: `${student.student_no} · ${student.name}${student.active ? '' : t('（停用）')}`,
  })),
)
const trendSubjectOptions = computed(() => [
  { value: '', label: t('总分') },
  ...trendSubjects.value.map(name => ({ value: name, label: subjectLabel(name) })),
])
</script>

<template>
  <section v-if="active" class="score-review">
    <div class="review-views" role="group" :aria-label="t('成绩复盘')">
      <button v-for="[id, label] in views" :key="id" type="button" :aria-pressed="view === id" @click="view = id">
        {{ t(label) }}
      </button>
    </div>

    <template v-if="view === 'distribution'">
      <div v-if="distributionExam" class="review-controls">
        <label class="review-field">
          <span>{{ t('考试') }}</span>
          <UiSelect
            :model-value="distributionExam.id"
            :options="examSelectOptions"
            :aria-label="t('考试')"
            @change="val => { distributionId = Number(val); distributionSubjectId = null }"
          />
        </label>
        <label class="review-field">
          <span>{{ t('科目') }}</span>
          <UiSelect
            :model-value="distributionSubject?.id ?? ''"
            :options="distributionSubjectOptions"
            :aria-label="t('科目')"
            @change="val => { distributionSubjectId = Number(val) || null }"
          />
        </label>
      </div>
      <p v-if="distributionLoading" role="status">{{ t('正在读取成绩复盘…') }}</p>
      <p v-else-if="distributionError" role="alert" class="review-alert">{{ formatError(distributionError) }}</p>
      <p v-else-if="!distributionExam" class="review-empty">{{ t('暂无考试，请先新建') }}</p>
      <template v-else-if="distribution">
        <div class="review-metrics">
          <div>
            <span>{{ t('名单人数') }}</span><strong>{{ distribution.roster_count }}</strong>
            <small>{{ t('含启用学生和本场有成绩记录的停用学生（{0} 人）', distribution.inactive_in_roster_count) }}</small>
          </div>
          <template v-if="distribution.status !== 'not_applicable'">
            <div>
              <span>{{ t('实考人数') }}</span><strong>{{ distribution.scored_count }}</strong>
              <small>{{ t('含有效零分 {0} 人、部分总分 {1} 人', distribution.zero_score_count, distribution.partial_total_count) }}</small>
            </div>
            <div><span>{{ t('缺考') }}</span><strong>{{ distribution.absent_count }}</strong></div>
            <div><span>{{ t('未录入') }}</span><strong>{{ distribution.unentered_count }}</strong></div>
            <div v-if="!distributionSubject"><span>{{ t('未形成总分') }}</span><strong>{{ distribution.incomplete_total_count }}</strong></div>
            <div><span>{{ t('均分') }}</span><strong>{{ formatScore(distribution.average) }}</strong></div>
            <div><span>{{ t('中位数') }}</span><strong>{{ formatScore(distribution.median) }}</strong></div>
            <div><span>{{ t('最高分／最低分') }}</span><strong>{{ formatScore(distribution.maximum) }} / {{ formatScore(distribution.minimum) }}</strong></div>
            <div><span>{{ t('达 60%') }}</span><strong>{{ distribution.reach_60_count }} · {{ formatRate(distribution.reach_60_bp) }}</strong></div>
            <div><span>{{ t('达 90%') }}</span><strong>{{ distribution.reach_90_count }} · {{ formatRate(distribution.reach_90_bp) }}</strong></div>
          </template>
        </div>
        <p v-if="distribution.status === 'not_applicable'" class="review-empty">{{ t('本场未设置计分科目') }}</p>
        <p v-else-if="!distribution.scored_count" class="review-empty">{{ t('所选维度暂无有效成绩') }}</p>
        <template v-else>
          <h2>{{ t('分数段分布') }}</h2>
          <ul class="review-bands">
            <li v-for="band in distribution.bands" :key="band.minimum_percent">
              <span>{{ bandLabels[band.minimum_percent] }}</span>
              <small>{{ band.maximum_score < band.minimum_score ? noValue : `${formatScore(band.minimum_score)}–${formatScore(band.maximum_score)}` }}</small>
              <div class="review-bar" aria-hidden="true"><div :style="{ width: formatRate(band.ratio_bp ?? 0) }"></div></div>
              <span>{{ t('{0} 人', band.count) }} · {{ formatRate(band.ratio_bp) }}</span>
            </li>
          </ul>
          <h2>{{ t('等级分布') }}</h2>
          <ul class="review-grades">
            <li v-for="(count, grade) in distribution.grade_counts" :key="grade">{{ grade }} · {{ t('{0} 人', count) }}</li>
          </ul>
        </template>
      </template>
    </template>

    <template v-else-if="view === 'comparison'">
      <p v-if="orderedExams.length < 2" class="review-empty">{{ t('请先为本班录入至少两场考试，再查看对比。') }}</p>
      <template v-else>
        <div class="review-controls">
          <label class="review-field">
            <span>{{ t('基准考试') }}</span>
            <UiSelect
              :model-value="baseExam.id"
              :options="baseExamOptions"
              :aria-label="t('基准考试')"
              @change="val => { baseId = Number(val) }"
            />
          </label>
          <label class="review-field">
            <span>{{ t('对比考试') }}</span>
            <UiSelect
              :model-value="targetExam.id"
              :options="targetExamOptions"
              :aria-label="t('对比考试')"
              @change="val => { targetId = Number(val) }"
            />
          </label>
          <label class="review-field">
            <span>{{ t('科目') }}</span>
            <UiSelect
              :model-value="comparisonSubject"
              :options="comparisonSubjectOptions"
              :aria-label="t('科目')"
              @change="val => { comparisonSubjectName = String(val) }"
            />
          </label>
        </div>
        <p v-if="comparisonLoading" role="status">{{ t('正在读取成绩复盘…') }}</p>
        <p v-else-if="comparisonError" role="alert" class="review-alert">{{ formatError(comparisonError) }}</p>
        <template v-else-if="comparison">
          <ul v-if="comparison.full_score_changed || comparison.scoring_subjects_changed || comparison.grading_mode_changed" class="review-alert">
            <li v-if="comparison.full_score_changed">{{ t('两场考试满分不同（{0} → {1}）', formatScore(comparison.base_full_score), formatScore(comparison.target_full_score)) }}</li>
            <li v-if="comparison.scoring_subjects_changed">{{ t('两场考试计分科目不同，进退步统计不可直接对比') }}</li>
            <li v-if="comparison.grading_mode_changed">{{ t('两场考试的等级评定方式不同') }}</li>
          </ul>
          <div class="review-metrics">
            <div><span>{{ t('基准考试均分') }}</span><strong>{{ formatScore(comparison.base_average) }}</strong><small>{{ t('{0} 人', comparison.base_scored_count) }}</small></div>
            <div><span>{{ t('对比考试均分') }}</span><strong>{{ formatScore(comparison.target_average) }}</strong><small>{{ t('{0} 人', comparison.target_scored_count) }}</small></div>
            <div>
              <span>{{ t('同批学生均分') }}</span>
              <strong>{{ formatScore(comparison.cohort_base_average) }} → {{ formatScore(comparison.cohort_target_average) }}</strong>
              <small>{{ t('{0} 人 · 分差 {1}', comparison.both_scored_count, scoreDelta(comparison.cohort_average_delta)) }}</small>
            </div>
            <div v-if="comparison.comparable_scale !== 'limited'">
              <span>{{ comparison.comparable_scale === 'rate_only' ? t('按得分率统计进退步') : t('按分差统计进退步') }}</span>
              <small>{{ t('进步 {0} · 退步 {1} · 持平 {2}', comparison.improved_count, comparison.declined_count, comparison.unchanged_count) }}</small>
            </div>
          </div>
          <div class="review-controls">
            <label class="review-field">
              <span>{{ t('搜索学号或姓名') }}</span>
              <input v-model="search" type="search" />
            </label>
            <label class="review-field">
              <span>{{ t('排序') }}</span>
              <UiSelect
                v-model="sort"
                :options="sortOptions"
                :aria-label="t('排序')"
              />
            </label>
          </div>
          <div class="review-scroll">
            <table>
              <thead><tr>
                <th scope="col">{{ t('序号') }}</th>
                <th scope="col">{{ t('学号') }}</th><th scope="col">{{ t('姓名') }}</th>
                <th scope="col">{{ baseExam.name }}</th><th scope="col">{{ targetExam.name }}</th>
                <th scope="col">{{ t('分差') }}</th><th scope="col">{{ t('得分率变化') }}</th><th scope="col">{{ t('名次变化') }}</th>
              </tr></thead>
              <tbody>
                <tr v-for="(row, index) in comparedRows" :key="row.student_id">
                  <td>{{ index + 1 }}</td>
                  <td>{{ row.student_no }}</td>
                  <th scope="row">{{ row.name }} <small v-if="!row.active">{{ t('停用') }}</small></th>
                  <td v-for="side in ['base', 'target']" :key="side">
                    <template v-if="row[side + '_status'] === 'scored'">
                      {{ formatScore(row[side + '_score']) }} · {{ formatRate(row[side + '_rate_bp']) }}
                      <small v-if="row[side + '_partial_total']">{{ t('部分总分') }}</small>
                      <small>{{ rankLabel(row[side + '_rank'], comparison[side + '_scored_count']) }} · {{ row[side + '_grade'] ?? noValue }}</small>
                    </template>
                    <template v-else>{{ statusLabel(row[side + '_status']) }}</template>
                    <small v-if="row[side + '_partial_total'] || row[side + '_status'] === 'incomplete_total'">
                      {{ incompleteReasons(row[side + '_has_absent'], row[side + '_has_unentered']) }}
                    </small>
                  </td>
                  <td>{{ scoreDelta(row.score_delta) }}</td><td>{{ rateDelta(row.rate_delta_bp) }}</td>
                  <td>{{ row.rank_delta == null ? noValue : signed(row.rank_delta) + row.rank_delta }}</td>
                </tr>
              </tbody>
            </table>
            <p v-if="!comparedRows.length" class="review-empty">{{ t('当前筛选条件下暂无学生记录') }}</p>
          </div>
        </template>
      </template>
    </template>

    <template v-else>
      <div class="review-controls">
        <label class="review-field">
          <span>{{ t('学生') }}</span>
          <UiSelect
            :model-value="trendStudent?.student_id ?? ''"
            :options="trendStudentOptions"
            :disabled="!roster?.length"
            :aria-label="t('学生')"
            @change="val => { studentId = Number(val) }"
          />
        </label>
        <label class="review-field">
          <span>{{ t('科目') }}</span>
          <UiSelect
            :model-value="trendSubject"
            :options="trendSubjectOptions"
            :aria-label="t('科目')"
            @change="val => { trendSubjectName = String(val) }"
          />
        </label>
      </div>
      <p v-if="rosterLoading || trendLoading" role="status">{{ t('正在读取成绩复盘…') }}</p>
      <p v-else-if="rosterError || trendError" role="alert" class="review-alert">{{ formatError(rosterError || trendError) }}</p>
      <p v-else-if="!orderedExams.length" class="review-empty">{{ t('暂无考试，请先新建') }}</p>
      <p v-else-if="!roster?.length" class="review-empty">{{ t('本班暂无可查看趋势的学生') }}</p>
      <template v-else-if="trend">
        <div class="review-legend"><span>{{ t('学生得分率') }}</span><span>{{ t('班级均分得分率') }}</span></div>
        <div class="review-scroll">
          <svg :width="chartWidth" height="252" role="img" :aria-label="t('历次考试学生与班级均分得分率折线图')">
            <g v-for="rate in [10000, 7500, 5000, 2500, 0]" :key="rate">
              <line x1="52" :x2="chartWidth - 15" :y1="chartY(rate)" :y2="chartY(rate)" stroke="var(--border-hairline)" />
              <text x="44" :y="chartY(rate) + 4" text-anchor="end">{{ formatRate(rate) }}</text>
            </g>
            <path :d="averagePath" class="class-rate" />
            <path :d="studentPath" class="student-rate" />
            <g v-for="{ point, x } in chartPoints" :key="point.exam_id">
              <circle v-if="point.class_average_rate_bp != null" :cx="x" :cy="chartY(point.class_average_rate_bp)" r="4" fill="var(--status-warn)" />
              <circle v-if="point.score_rate_bp != null" :cx="x" :cy="chartY(point.score_rate_bp)" r="5" fill="var(--primary)" stroke="var(--bg-surface)" stroke-width="1.5" />
              <text :x="x" y="227" text-anchor="middle">
                <title>{{ point.exam_name }} {{ point.exam_date }}</title>
                {{ point.exam_name.length > 9 ? point.exam_name.slice(0, 8) + '…' : point.exam_name }}
              </text>
              <text :x="x" y="245" text-anchor="middle">{{ point.exam_date || noValue }}</text>
            </g>
          </svg>
        </div>
        <div class="review-scroll">
          <table>
            <thead><tr>
              <th scope="col">{{ t('序号') }}</th>
              <th v-for="label in ['考试日期', '考试', '状态', '实得分／满分', '得分率', '班均分', '名次／参考人数', '等级']" :key="label" scope="col">{{ t(label) }}</th>
            </tr></thead>
            <tbody>
              <tr v-for="(point, index) in trend.points" :key="point.exam_id">
                <td>{{ index + 1 }}</td>
                <td>{{ point.exam_date || noValue }}</td><th scope="row">{{ point.exam_name }}</th>
                <td>
                  {{ statusLabel(point.status) }} <small v-if="point.is_partial_total">{{ t('部分总分') }}</small>
                  <small v-if="point.is_partial_total || point.status === 'incomplete_total'">
                    {{ incompleteReasons(point.has_absent, point.has_unentered) }}
                  </small>
                </td>
                <td>{{ formatScore(point.score) }} / {{ formatScore(point.full_score) }}</td>
                <td>{{ formatRate(point.score_rate_bp) }}</td><td>{{ formatScore(point.class_average) }}</td>
                <td>{{ rankLabel(point.rank, point.scored_count) }}</td><td>{{ point.grade ?? noValue }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </template>
  </section>
</template>

<style scoped>
.score-review { display: grid; gap: 16px; }
.review-views {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px;
  padding: 3px;
  width: fit-content;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
}
.review-controls, .review-legend { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; }
.review-controls input {
  height: 34px;
  padding: 0 12px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--ink-primary);
  font: inherit;
}
.review-controls input:focus {
  outline: none;
  border-color: var(--primary);
}
.review-views button {
  height: 30px;
  padding: 0 12px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ink-secondary);
  font: inherit;
  font-size: var(--fs-meta);
  cursor: pointer;
  transition: background-color 140ms var(--ease), color 140ms var(--ease), box-shadow 140ms var(--ease);
}
.review-views button:hover { color: var(--ink-primary); }
.review-views button[aria-pressed="true"] {
  background: var(--bg-surface);
  color: var(--primary);
  font-weight: 600;
  box-shadow: var(--shadow-xs);
}
.review-controls label,
.review-field { display: inline-flex; align-items: center; gap: 8px; font-size: var(--fs-meta); color: var(--ink-secondary); }
.review-field :deep(.ui-select) { min-width: 140px; max-width: 260px; }
.review-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(155px, 1fr)); gap: 10px; }
.review-metrics > div { display: grid; gap: 5px; align-content: start; padding: 12px 14px; background: var(--bg-subtle); border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); }
.review-metrics strong { font-size: var(--fs-display); font-weight: 600; letter-spacing: -0.02em; color: var(--ink-primary); }
.review-metrics small, .review-bands small, td small, th small { color: var(--ink-muted); }
.review-empty, .review-alert { padding: 12px 16px; margin: 0; border-radius: var(--radius-sm); }
.review-empty { background: var(--bg-subtle); }
.review-alert { background: var(--status-warn-bg); color: var(--status-warn); }
ul.review-alert { padding-inline-start: 32px; }
.score-review h2,
.score-review h3 { margin: 0; font-size: var(--fs-body); font-weight: 600; }
.review-bands, .review-grades { list-style: none; margin: 0; padding: 0; }
.review-bands li { display: grid; grid-template-columns: 100px 105px minmax(20px, 1fr) 145px; align-items: center; gap: 8px; margin-block: 6px; }
.review-grades { display: flex; gap: 8px; flex-wrap: wrap; }
.review-grades li { background: var(--primary-tint); color: var(--primary); border-radius: 6px; padding: 4px 10px; font-weight: 500; }
.review-bar { background: var(--bg-subtle); height: 10px; border-radius: 999px; overflow: hidden; }
.review-bar > div { background: var(--primary-grad); height: 100%; border-radius: 999px; }
.review-scroll { overflow-x: auto; }
.review-scroll table { width: 100%; border-collapse: collapse; white-space: nowrap; }
.review-scroll th, .review-scroll td { padding: 9px 10px; text-align: start; border-bottom: 1px solid var(--border-hairline); }
.review-scroll thead th { background: var(--bg-table-head); color: var(--ink-secondary); }
.review-scroll td small { display: block; }
.review-scroll svg text { font-size: var(--fs-meta); fill: var(--ink-secondary); }
.student-rate, .class-rate { fill: none; stroke-width: 2; }
.student-rate { stroke: var(--primary); }
.class-rate { stroke: var(--status-warn); stroke-dasharray: 6 4; }
.review-legend span::before { content: ''; display: inline-block; width: 20px; margin-right: 5px; vertical-align: middle; border-top: 2px solid var(--primary); }
.review-legend span + span::before { border-top: 2px dashed var(--status-warn); }
</style>
