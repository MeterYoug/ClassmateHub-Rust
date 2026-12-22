<script setup>
import { computed, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { ElButton, ElTag } from 'element-plus'
import { termLabel } from './classOptions.js'
import { localizeMessage, t } from './i18n.js'

const props = defineProps({
  classId: { type: Number, default: null },
  dashboard: { type: Array, default: () => [] },
  recoveryVersion: { type: Number, default: 0 },
  concealed: { type: Boolean, default: false },
  disabled: { type: Boolean, default: false },
})

const emit = defineEmits(['select-class', 'navigate-focus', 'generation-update'])

const insights = ref(null)
const loading = ref(false)
const loadError = ref('')
const activeAlertTab = ref('seating')
let requestSeq = 0

const activeDashboardClass = computed(() =>
  props.dashboard.find(item => item.id === props.classId) ?? null,
)

const gradeColors = {
  A: { fg: 'var(--grade-a)', bg: 'var(--grade-a-bg)', bar: 'var(--grade-a)' },
  B: { fg: 'var(--grade-b)', bg: 'var(--grade-b-bg)', bar: 'var(--grade-b)' },
  C: { fg: 'var(--grade-c)', bg: 'var(--grade-c-bg)', bar: 'var(--grade-c)' },
  D: { fg: 'var(--grade-d)', bg: 'var(--grade-d-bg)', bar: 'var(--grade-d)' },
  E: { fg: 'var(--grade-e)', bg: 'var(--grade-e-bg)', bar: 'var(--grade-e)' },
}

function gradeStyle(grade) {
  return gradeColors[grade] ?? { fg: 'var(--ink-secondary)', bg: 'var(--bg-subtle)', bar: 'var(--ink-secondary)' }
}

function formatRatio(ratioBp) {
  if (ratioBp == null) return '0%'
  return `${(ratioBp / 100).toFixed(1).replace(/\.0$/, '')}%`
}

function formatRateDelta(bp) {
  if (bp == null) return ''
  const pct = (Math.abs(bp) / 100).toFixed(1).replace(/\.0$/, '')
  return bp < 0 ? `-${pct}%` : `+${pct}%`
}

function classReadiness(item) {
  if (!item.students) return { type: 'warning', label: '缺少学生' }
  if (!item.layouts || item.max_seats < item.students) return { type: 'warning', label: '缺少座位' }
  return { type: 'success', label: '已就绪' }
}

const seatingRiskCount = computed(() => {
  const gaps = insights.value?.seating_gaps
  if (!gaps) return 0
  return gaps.uncovered_front_students.length + gaps.back_row_low_grade_students.length
})

const academicCount = computed(() => {
  const academic = insights.value?.academic_alerts
  if (!academic) return 0
  return academic.low_grade_students.length + academic.declined_students.length
})

const profileCount = computed(() => {
  const profile = insights.value?.profile_alerts
  if (!profile) return 0
  return (
    profile.vision_students.length +
    profile.discipline_students.length +
    profile.special_needs_students.length
  )
})

const totalAlertCount = computed(
  () => seatingRiskCount.value + academicCount.value + profileCount.value,
)

function pickDefaultAlertTab(data) {
  if (!data) return 'seating'
  if (
    data.seating_gaps.uncovered_front_students.length +
      data.seating_gaps.back_row_low_grade_students.length >
    0
  ) {
    return 'seating'
  }
  if (
    data.academic_alerts.low_grade_students.length +
      data.academic_alerts.declined_students.length >
    0
  ) {
    return 'academic'
  }
  return 'profile'
}

async function loadInsights() {
  const seq = ++requestSeq
  if (props.concealed || !props.classId || !activeDashboardClass.value) {
    insights.value = null
    loadError.value = ''
    loading.value = false
    return
  }
  loading.value = true
  loadError.value = ''
  try {
    const result = await invoke('class_dashboard_insights', { classId: Number(props.classId) })
    if (seq !== requestSeq || props.concealed) return
    insights.value = result
    if (result?.db_generation != null) emit('generation-update', result.db_generation)
    activeAlertTab.value = pickDefaultAlertTab(result)
  } catch (error) {
    if (seq !== requestSeq || props.concealed) return
    insights.value = null
    loadError.value = typeof error === 'string' ? error : error?.message ?? '加载学情数据失败'
  } finally {
    if (seq === requestSeq) loading.value = false
  }
}

watch(
  [() => props.classId, () => props.recoveryVersion, () => props.concealed, activeDashboardClass],
  () => {
    if (props.concealed) {
      requestSeq += 1
      insights.value = null
      loadError.value = ''
      loading.value = false
      return
    }
    void loadInsights()
  },
  { immediate: true },
)

function reminderLevelText(level) {
  if (level === 'warning') return t('警告')
  if (level === 'important') return t('重要')
  return t('提示')
}

function reminderTitle(item) {
  switch (item.kind) {
    case 'seat_capacity':
      return item.extra_count
        ? t('当前在用学生 {0} 人，超过最大可用座位数 {1}', item.count, item.extra_count)
        : t('当前班级尚无可用教室布局，请先配置座位')
    case 'score_level_unsynced':
      return t('「{0}」有 {1} 名学生的成绩等级尚未同步到学生档案', item.target_name ?? '', item.count)
    case 'plan_roster_drift':
      return t(
        '启用方案「{0}」与当前学生名单不一致（新增 {1} 人、停用 {2} 人）',
        item.target_name ?? '',
        item.count,
        item.extra_count ?? 0,
      )
    case 'seating_draft':
      return t('当前班级有 {0} 份排座草稿待确认', item.count)
    case 'exam_room_draft':
      return t('共有 {0} 份考场编排草稿待确认', item.count)
    case 'backup_overdue':
      return item.count > 0
        ? t('距上次导出整库备份已超过 {0} 天，建议及时备份', item.count)
        : t('尚未导出过整库备份，建议定期备份本地数据')
    default:
      return ''
  }
}

function reminderActionLabel(item) {
  switch (item.kind) {
    case 'seat_capacity':
      return t('去配置教室')
    case 'score_level_unsynced':
      return t('去同步等级')
    case 'plan_roster_drift':
      return t('去查看方案')
    case 'seating_draft':
      return t('查看排座草稿')
    case 'exam_room_draft':
      return t('查看考场草稿')
    case 'backup_overdue':
      return t('前往备份')
    default:
      return t('前往处理')
  }
}

function triggerReminder(item) {
  emit('navigate-focus', {
    target: item.target_page,
    section: item.target_section ?? undefined,
    classId: item.target_page === 'examRooms' || item.target_page === 'backup' ? undefined : props.classId,
    examId: item.target_exam_id ?? undefined,
    planId: item.target_plan_id ?? undefined,
    arrangementId: item.target_arrangement_id ?? undefined,
  })
}

function openDistributionReview() {
  const examId = insights.value?.latest_exam_distribution?.exam_id
  emit('navigate-focus', {
    target: 'scores',
    classId: props.classId,
    tab: 'review',
    reviewView: 'distribution',
    examId,
  })
}

function openStudentTrend(studentId) {
  emit('navigate-focus', {
    target: 'scores',
    classId: props.classId,
    tab: 'review',
    reviewView: 'trend',
    studentId,
  })
}

function openFrontRule(studentId) {
  emit('navigate-focus', {
    target: 'management',
    section: 'rules',
    classId: props.classId,
    openNewRule: true,
    studentId,
  })
}

function openStudentSeat(studentId) {
  emit('navigate-focus', {
    target: 'seating',
    classId: props.classId,
    planId: insights.value?.seating_gaps?.active_plan_id ?? undefined,
    studentId,
  })
}

function openStudentProfile(studentId) {
  emit('navigate-focus', {
    target: 'management',
    section: 'students',
    classId: props.classId,
    studentId,
  })
}
</script>

<template>
  <div class="dashboard-insights">
    <!-- 模块 2：数据驱动的智能待办提醒 -->
    <section v-if="insights?.reminders?.length" class="insights-reminders" aria-label="smart-reminders">
      <div class="section-heading compact-heading">
        <h2>{{ t('智能待办提醒') }}</h2>
        <span>{{ t('基于本地库实时推导，共 {0} 项待处理', insights.reminders.length) }}</span>
      </div>
      <div class="reminder-list">
        <div
          v-for="item in insights.reminders"
          :key="`${item.kind}-${item.target_exam_id ?? item.target_plan_id ?? item.target_arrangement_id ?? ''}`"
          class="reminder-item"
          :class="`level-${item.level}`"
        >
          <div class="reminder-main">
            <span class="reminder-level" :class="`level-${item.level}`">
              <i aria-hidden="true"></i>{{ reminderLevelText(item.level) }}
            </span>
            <span class="reminder-text">{{ reminderTitle(item) }}</span>
          </div>
          <ElButton
            size="small"
            :disabled="disabled"
            @click="triggerReminder(item)"
          >
            {{ reminderActionLabel(item) }}
          </ElButton>
        </div>
      </div>
    </section>

    <!-- 模块 3：跨班概览卡片区（>= 2 个在用班级时展示） -->
    <section v-if="dashboard.length >= 2" class="class-overview-section">
      <div class="section-heading compact-heading">
        <h2>{{ t('我的班级概览') }}</h2>
        <span>{{ t('点击班级卡片快速切换工作台视角') }}</span>
      </div>
      <div class="class-overview-grid">
        <button
          v-for="item in dashboard"
          :key="item.id"
          type="button"
          class="class-overview-card"
          :class="{ active: item.id === classId }"
          :disabled="disabled"
          @click="emit('select-class', item.id)"
        >
          <div class="class-card-top">
            <strong class="class-card-name">{{ item.name }}</strong>
            <span class="class-ready-dot" :class="`is-${classReadiness(item).type}`">
              <i aria-hidden="true"></i>{{ t(classReadiness(item).label) }}
            </span>
          </div>
          <div class="class-card-sub">
            <span v-if="item.school_year">{{ item.school_year }}</span>
            <span>{{ t(termLabel(item.term)) }}</span>
            <span>· {{ t('{0} 名学生', item.students) }}</span>
          </div>
          <div class="class-card-meta">
            <span>
              {{ item.active_plan_name ? t('启用方案：{0}', item.active_plan_name) : t('暂无启用方案') }}
            </span>
            <span v-if="item.draft_plans > 0" class="meta-accent">
              {{ t('{0} 份草稿', item.draft_plans) }}
            </span>
          </div>
          <div class="class-card-foot">
            <span>
              {{ item.latest_exam_name ? t('最新考试：{0}', item.latest_exam_name) : t('暂无考试记录') }}
            </span>
          </div>
        </button>
      </div>
    </section>

    <!-- 模块 1：当前班级学情分布与重点关注（两栏布局） -->
    <section v-if="activeDashboardClass" class="insights-main-section">
      <div class="section-heading compact-heading">
        <h2>{{ t('学情分布与重点关注') }}</h2>
        <span>{{ t('联动成绩复盘、规则配置与当前排座画布') }}</span>
      </div>

      <div v-if="loadError" class="insight-card insight-error-card">
        <span>{{ localizeMessage(loadError) }}</span>
        <ElButton size="small" @click="loadInsights">{{ t('重新加载') }}</ElButton>
      </div>

      <div v-else class="insights-two-col">
        <!-- 左卡：最新考试四档分布 -->
        <article class="insight-card distribution-card">
          <div class="insight-card-head">
            <div>
              <h3>{{ t('当前班级学情分布') }}</h3>
              <p v-if="insights?.latest_exam_distribution" class="insight-sub">
                {{ insights.latest_exam_distribution.exam_name }}
                <template v-if="insights.latest_exam_distribution.exam_date">
                  · {{ insights.latest_exam_distribution.exam_date }}
                </template>
              </p>
              <p v-else class="insight-sub">{{ t('尚未录入考试成绩') }}</p>
            </div>
            <div class="insight-head-actions">
              <ElTag
                v-if="insights?.latest_exam_distribution"
                size="small"
                :type="insights.latest_exam_distribution.rank_grading ? 'success' : 'info'"
                effect="plain"
              >
                {{ insights.latest_exam_distribution.rank_grading ? t('四档排名分级') : t('得分率分级') }}
              </ElTag>
              <ElButton
                size="small"
                link
                type="primary"
                :disabled="disabled || !insights?.latest_exam_distribution"
                @click="openDistributionReview"
              >
                {{ t('成绩复盘 →') }}
              </ElButton>
            </div>
          </div>

          <div v-if="loading && !insights" class="insight-empty">
            {{ t('正在统计班级学情…') }}
          </div>

          <template v-else-if="insights?.latest_exam_distribution && insights.latest_exam_distribution.scored_count > 0">
            <div class="grade-bars">
              <div
                v-for="bucket in insights.latest_exam_distribution.grades"
                :key="bucket.grade"
                class="grade-bar-row"
              >
                <span
                  class="grade-pill"
                  :style="{
                    color: gradeStyle(bucket.grade).fg,
                    background: gradeStyle(bucket.grade).bg,
                  }"
                >
                  {{ bucket.grade }}
                </span>
                <div class="grade-track">
                  <div
                    class="grade-fill"
                    :style="{
                      width: `${Math.min(100, (bucket.ratio_bp ?? 0) / 100)}%`,
                      background: gradeStyle(bucket.grade).bar,
                    }"
                  ></div>
                </div>
                <span class="grade-stat">
                  <strong>{{ bucket.count }}</strong>
                  <small>{{ formatRatio(bucket.ratio_bp) }}</small>
                </span>
              </div>
            </div>

            <div class="distribution-foot">
              <span>{{ t('计分 {0} 人', insights.latest_exam_distribution.scored_count) }}</span>
              <span>{{ t('缺考 {0} 人', insights.latest_exam_distribution.absent_count) }}</span>
              <span>{{ t('未录 {0} 人', insights.latest_exam_distribution.unentered_count) }}</span>
            </div>
          </template>

          <div v-else class="insight-empty">
            <p>{{ t('录入或导入一次考试成绩后，这里会自动呈现四档分布与退步提醒。') }}</p>
            <ElButton
              size="small"
              type="primary"
              plain
              :disabled="disabled"
              @click="emit('navigate-focus', { target: 'scores', classId })"
            >
              {{ t('前往录入成绩') }}
            </ElButton>
          </div>
        </article>

        <!-- 右卡：重点关注与排座联动 -->
        <article class="insight-card alerts-card">
          <div class="insight-card-head">
            <div>
              <h3>{{ t('重点关注与排座联动') }}</h3>
              <p class="insight-sub">
                {{
                  totalAlertCount
                    ? t('自动聚合 {0} 条在用学生关注项', totalAlertCount)
                    : t('当前班级暂无需要额外处理的关注项')
                }}
              </p>
            </div>
            <ElTag v-if="insights?.seating_gaps?.active_plan_name" size="small" type="success" effect="light">
              {{ t('启用方案：{0}', insights.seating_gaps.active_plan_name) }}
            </ElTag>
          </div>

          <div class="alert-tab-row" role="tablist">
            <button
              type="button"
              role="tab"
              class="alert-tab-btn"
              :class="{ active: activeAlertTab === 'seating', danger: seatingRiskCount > 0 }"
              :aria-selected="activeAlertTab === 'seating'"
              @click="activeAlertTab = 'seating'"
            >
              <span>{{ t('排座覆盖风险') }}</span>
              <strong>{{ seatingRiskCount }}</strong>
            </button>
            <button
              type="button"
              role="tab"
              class="alert-tab-btn"
              :class="{ active: activeAlertTab === 'academic', warning: academicCount > 0 }"
              :aria-selected="activeAlertTab === 'academic'"
              @click="activeAlertTab = 'academic'"
            >
              <span>{{ t('学业关注') }}</span>
              <strong>{{ academicCount }}</strong>
            </button>
            <button
              type="button"
              role="tab"
              class="alert-tab-btn"
              :class="{ active: activeAlertTab === 'profile' }"
              :aria-selected="activeAlertTab === 'profile'"
              @click="activeAlertTab = 'profile'"
            >
              <span>{{ t('档案特征') }}</span>
              <strong>{{ profileCount }}</strong>
            </button>
          </div>

          <div v-if="loading && !insights" class="insight-empty">
            {{ t('正在聚合重点关注清单…') }}
          </div>

          <!-- Tab 1: 排座覆盖风险 -->
          <div v-else-if="activeAlertTab === 'seating'" class="alert-list-body">
            <div v-if="!insights?.seating_gaps?.has_active_plan" class="insight-empty compact-empty">
              <p>{{ t('当前班级尚未确认启用排座方案，确认启用后将自动检查前排照顾与后排学业风险。') }}</p>
              <ElButton
                size="small"
                plain
                :disabled="disabled"
                @click="emit('navigate-focus', { target: 'seating', classId })"
              >
                {{ t('前往智能排座') }}
              </ElButton>
            </div>
            <template v-else-if="seatingRiskCount > 0">
              <div
                v-for="item in insights.seating_gaps.uncovered_front_students"
                :key="`front-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag v-for="reason in item.reasons" :key="reason" size="small" type="danger" effect="plain">
                    {{ t(reason) }}
                  </ElTag>
                  <span class="alert-reason-note">
                    {{
                      item.seated
                        ? t('无前排规则且当前在第 {0} 排', item.current_depth)
                        : t('无前排规则且当前未入座')
                    }}
                  </span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openFrontRule(item.student_id)">
                    {{ t('去配规则') }}
                  </ElButton>
                  <ElButton
                    v-if="item.seated"
                    size="small"
                    link
                    type="primary"
                    :disabled="disabled"
                    @click="openStudentSeat(item.student_id)"
                  >
                    {{ t('查看座位') }}
                  </ElButton>
                </div>
              </div>

              <div
                v-for="item in insights.seating_gaps.back_row_low_grade_students"
                :key="`back-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="warning" effect="plain">{{ t('{0} 档待提升', item.grade) }}</ElTag>
                  <span class="alert-reason-note">
                    {{ t('当前位于后排第 {0}/{1} 排', item.current_depth, item.max_depth) }}
                  </span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentSeat(item.student_id)">
                    {{ t('查看座位') }}
                  </ElButton>
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentTrend(item.student_id)">
                    {{ t('查看趋势') }}
                  </ElButton>
                </div>
              </div>
            </template>
            <div v-else class="insight-empty compact-empty">
              {{ t('当前启用方案已较好覆盖视力、特殊需求与待提升学生的座位照顾。') }}
            </div>
          </div>

          <!-- Tab 2: 学业关注 -->
          <div v-else-if="activeAlertTab === 'academic'" class="alert-list-body">
            <div
              v-if="insights?.academic_alerts?.comparison_status === 'limited'"
              class="comparison-notice"
            >
              {{ t('最近两场考试计分科目存在差异，暂无可比退步记录。') }}
            </div>
            <template v-if="academicCount > 0">
              <div
                v-for="item in insights.academic_alerts.declined_students"
                :key="`dec-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="danger" effect="plain">{{ t('明显退步') }}</ElTag>
                  <span class="alert-reason-note">
                    <template v-if="item.rank_drop">
                      {{ t('排名下降 {0} 名', item.rank_drop) }}
                    </template>
                    <template v-if="item.rank_drop && item.rate_delta_bp != null"> · </template>
                    <template v-if="item.rate_delta_bp != null">
                      {{ t('得分率 {0}', formatRateDelta(item.rate_delta_bp)) }}
                    </template>
                  </span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentTrend(item.student_id)">
                    {{ t('查看趋势') }}
                  </ElButton>
                  <ElButton
                    v-if="insights?.seating_gaps?.has_active_plan"
                    size="small"
                    link
                    type="primary"
                    :disabled="disabled"
                    @click="openStudentSeat(item.student_id)"
                  >
                    {{ t('查看座位') }}
                  </ElButton>
                </div>
              </div>

              <div
                v-for="item in insights.academic_alerts.low_grade_students"
                :key="`low-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="warning" effect="plain">{{ t('{0} 档待提升', item.grade) }}</ElTag>
                  <span v-if="item.total_rank" class="alert-reason-note">
                    {{ t('最新排名第 {0} 名', item.total_rank) }}
                  </span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentTrend(item.student_id)">
                    {{ t('查看趋势') }}
                  </ElButton>
                  <ElButton
                    v-if="insights?.seating_gaps?.has_active_plan"
                    size="small"
                    link
                    type="primary"
                    :disabled="disabled"
                    @click="openStudentSeat(item.student_id)"
                  >
                    {{ t('查看座位') }}
                  </ElButton>
                </div>
              </div>
            </template>
            <div v-else class="insight-empty compact-empty">
              {{ t('当前暂无待提升或明显退步的在用学生。') }}
            </div>
          </div>

          <!-- Tab 3: 档案特征 -->
          <div v-else class="alert-list-body">
            <template v-if="profileCount > 0">
              <div
                v-for="item in insights.profile_alerts.vision_students"
                :key="`vis-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="primary" effect="plain">{{ t('视力关注') }}</ElTag>
                  <span class="alert-reason-note">{{ item.detail }}</span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openFrontRule(item.student_id)">
                    {{ t('去配规则') }}
                  </ElButton>
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentProfile(item.student_id)">
                    {{ t('查看档案') }}
                  </ElButton>
                </div>
              </div>

              <div
                v-for="item in insights.profile_alerts.discipline_students"
                :key="`disc-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="warning" effect="plain">{{ t('纪律关注') }}</ElTag>
                  <span class="alert-reason-note">{{ item.detail }}</span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentProfile(item.student_id)">
                    {{ t('查看档案') }}
                  </ElButton>
                </div>
              </div>

              <div
                v-for="item in insights.profile_alerts.special_needs_students"
                :key="`note-${item.student_id}`"
                class="alert-student-row"
              >
                <div class="alert-student-info">
                  <strong>{{ item.name }}</strong>
                  <span class="student-no">{{ item.student_no }}</span>
                  <ElTag size="small" type="info" effect="plain">{{ t('特殊需求') }}</ElTag>
                  <span class="alert-reason-note">{{ item.detail }}</span>
                </div>
                <div class="alert-student-actions">
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openFrontRule(item.student_id)">
                    {{ t('去配规则') }}
                  </ElButton>
                  <ElButton size="small" link type="primary" :disabled="disabled" @click="openStudentProfile(item.student_id)">
                    {{ t('查看档案') }}
                  </ElButton>
                </div>
              </div>
            </template>
            <div v-else class="insight-empty compact-empty">
              {{ t('当前班级暂无视力、纪律或特殊需求标记学生。') }}
            </div>
          </div>
        </article>
      </div>
    </section>
  </div>
</template>
