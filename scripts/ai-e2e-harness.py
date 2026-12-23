#!/usr/bin/env python3
"""班伴 AI 实际操作测试底座（Playwright + Edge / WebView2 CDP）。

用法：
  # L2：真实 Edge 驱动本地 dist/ 产物执行核心流程实操并截图
  python scripts/ai-e2e-harness.py run --task release-0.1.12

  # L1：直连带远程调试端口的真实桌面端 WebView2（需隔离数据目录）
  python scripts/ai-e2e-harness.py run --task dev-check --cdp http://127.0.0.1:9222

  # 验收全部通过：彻底清理本次截图与临时目录
  python scripts/ai-e2e-harness.py cleanup --task release-0.1.12

  # 发现问题：仅保留指定问题截图到 issues/，清理其余无问题截图
  python scripts/ai-e2e-harness.py cleanup --task release-0.1.12 --keep 05-exam-rooms.png
"""

from __future__ import annotations

import argparse
import functools
import http.server
import json
import shutil
import socketserver
import sys
import threading
import time
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, sync_playwright

REPO_ROOT = Path(__file__).resolve().parent.parent
DIST_DIR = REPO_ROOT / "dist"
E2E_ROOT = REPO_ROOT / ".tmp" / "ai-e2e"


# 合成数据 Tauri IPC 桥（仅用于 L2 浏览器级交互与视觉实操，不触碰真实业务库）
MOCK_TAURI_BRIDGE_JS = r"""
(() => {
  if (window.__TAURI_INTERNALS__) return;

  const state = {
    lockEnabled: true,
    locked: false,
    idleTimeout: 15,
    exams: [
      {
        id: 101,
        class_id: 1,
        name: '2026 秋季期中考试',
        exam_date: '2026-11-12',
        is_current: true,
        rank_grading: true,
        remark: '合成样例',
        subjects: [
          { id: 10, exam_id: 101, name: '语文', full_score: 10000, count_in_total: true, sort_order: 1 },
          { id: 11, exam_id: 101, name: '数学', full_score: 10000, count_in_total: true, sort_order: 2 },
          { id: 12, exam_id: 101, name: '英语', full_score: 10000, count_in_total: true, sort_order: 3 },
        ],
      },
      {
        id: 102,
        class_id: 1,
        name: '2026 秋季月考一',
        exam_date: '2026-10-10',
        is_current: false,
        rank_grading: true,
        remark: '',
        subjects: [
          { id: 20, exam_id: 102, name: '语文', full_score: 10000, count_in_total: true, sort_order: 1 },
          { id: 21, exam_id: 102, name: '数学', full_score: 10000, count_in_total: true, sort_order: 2 },
          { id: 22, exam_id: 102, name: '英语', full_score: 10000, count_in_total: true, sort_order: 3 },
        ],
      },
    ],
    classes: [
      {
        id: 1, name: '七年级一班', school_stage: '初中', grade: '初中一年级',
        school_year: '2026-2027', term: '上学期', subjects: '语文,数学,英语', active: 1, remark: '合成测试班',
      },
      {
        id: 2, name: '七年级二班', school_stage: '初中', grade: '初中一年级',
        school_year: '2026-2027', term: '上学期', subjects: '语文,数学,英语', active: 1, remark: '合成对照班',
      },
    ],
    students: [
      { id: 1, class_id: 1, student_no: '20260101', name: '林知夏', gender: '女', height: 158, eyesight: '正常', score_level: 'A', discipline: '优秀', notes: '', sort_no: 1, active: 1, remark: '' },
      { id: 2, class_id: 1, student_no: '20260102', name: '周明远', gender: '男', height: 166, eyesight: '近视', score_level: 'B', discipline: '良好', notes: '前排需求', sort_no: 2, active: 1, remark: '' },
      { id: 3, class_id: 1, student_no: '20260103', name: '陈思齐', gender: '女', height: 161, eyesight: '正常', score_level: 'A', discipline: '良好', notes: '', sort_no: 3, active: 1, remark: '' },
      { id: 4, class_id: 1, student_no: '20260104', name: '许嘉禾', gender: '男', height: 171, eyesight: '正常', score_level: 'C', discipline: '重点关注', notes: '', sort_no: 4, active: 1, remark: '' },
      { id: 5, class_id: 1, student_no: '20260105', name: '沈清晏', gender: '女', height: 155, eyesight: '近视', score_level: 'B', discipline: '优秀', notes: '', sort_no: 5, active: 1, remark: '' },
      { id: 6, class_id: 1, student_no: '20260106', name: '陆景行', gender: '男', height: 169, eyesight: '正常', score_level: 'D', discipline: '一般', notes: '', sort_no: 6, active: 1, remark: '' },
    ],
    memos: [
      { id: 1, class_id: 1, student_id: 2, category: 'seating', content: '视力复查后优先安排前两排观察', created_at: '2026-12-10 10:15:00' },
    ],
    nextMemoId: 2,
  };

  const makePositions = () => {
    const out = [];
    let id = 1;
    for (let r = 1; r <= 3; r++) {
      for (let c = 1; c <= 4; c++) {
        out.push({
          id: id++,
          row_number: r,
          column_number: c,
          kind: c === 3 ? 'aisle' : 'seat',
          desk_group: c <= 2 ? `G${r}A` : `G${r}B`,
          active: 1,
        });
      }
    }
    return out;
  };

  const makeSnapshotPositions = () => makePositions().map(p => ({
    id: p.id,
    row: p.row_number,
    column: p.column_number,
    kind: p.kind,
    desk: p.desk_group,
  }));

  const snapshot = {
    snapshot_version: 1,
    engine_version: 1,
    class_id: 1,
    class_name: '七年级一班',
    classroom_id: 10,
    classroom_name: '一号标准教室',
    exam_id: 101,
    exam_name: '2026 秋季期中考试',
    rows: 3,
    columns: 4,
    podium_front: true,
    podium_side: null,
    use_score_levels: true,
    students: state.students.map((s, idx) => ({
      id: s.id,
      number: s.student_no,
      name: s.name,
      gender: s.gender === '男',
      height_tenths: s.height * 10,
      poor_vision: s.eyesight === '近视',
      discipline_attention: s.discipline === '重点关注',
      score_rank: idx + 1,
      score_level: idx < 2 ? 1 : (idx < 4 ? 2 : 3),
    })),
    positions: makeSnapshotPositions(),
    front_rules: [],
    soft_rules: [
      { name: '视力前排优先', kind: 'vision', weight: 60 },
      { name: '成绩均衡同桌', kind: 'score', weight: 50 },
    ],
    relations: [{ first: 2, second: 4, kind: 'not_deskmate', weight: 100 }],
    warnings: [],
  };

  const planAssignments = [
    { student_id: 2, position_id: 1, locked: true },
    { student_id: 5, position_id: 2, locked: false },
    { student_id: 1, position_id: 4, locked: false },
    { student_id: 3, position_id: 5, locked: false },
    { student_id: 4, position_id: 6, locked: false },
    { student_id: 6, position_id: 8, locked: false },
  ];

  const planDetail = {
    id: 501,
    name: '十一月启用方案',
    confirmed: true,
    archived: false,
    revision: 2,
    seed: 2026,
    source: 'offline',
    snapshot,
    assignments: planAssignments,
    ratings: [
      { label: '视力前排优先', score: 58, maximum: 60 },
      { label: '成绩均衡同桌', score: 44, maximum: 50 },
    ],
  };

  const examPositions = [
    { row: 1, column: 1, kind: 'seat', disabled: false },
    { row: 1, column: 2, kind: 'seat', disabled: false },
    { row: 1, column: 3, kind: 'aisle', disabled: false },
    { row: 1, column: 4, kind: 'seat', disabled: false },
    { row: 2, column: 1, kind: 'seat', disabled: false },
    { row: 2, column: 2, kind: 'seat', disabled: false },
    { row: 2, column: 3, kind: 'aisle', disabled: false },
    { row: 2, column: 4, kind: 'seat', disabled: false },
  ];

  const examStats = (plan) => {
    const active = plan.candidates.filter(c => !c.excluded);
    const rooms = plan.rooms.map(room => {
      const seats = room.positions
        .filter(p => p.kind === 'seat' && !p.disabled)
        .sort((a, b) => plan.numbering_mode === 'row_major'
          ? (a.row - b.row || a.column - b.column)
          : (a.column - b.column || (a.column % 2 ? a.row - b.row : b.row - a.row)))
        .map(({ row, column }, i) => ({ row, column, seat_no: String(i + 1).padStart(2, '0') }));
      return {
        room_id: room.id,
        assigned_count: plan.assignments.filter(a => a.room_id === room.id).length,
        capacity: seats.length,
        conflict_count: 0,
        seats,
      };
    });
    return {
      candidate_count: active.length,
      excluded_count: plan.candidates.length - active.length,
      assigned_count: plan.assignments.length,
      capacity: rooms.reduce((acc, r) => acc + r.capacity, 0),
      unassigned_candidate_ids: active.filter(c => !plan.assignments.some(a => a.candidate_id === c.id)).map(c => c.id),
      rooms,
      conflicts: [],
    };
  };

  let examPlan = {
    id: '9001',
    name: '2026 秋季期中联考编排',
    note: '合成考场验收方案',
    confirmed: false,
    revision: 1,
    strategy: 'spread_class',
    fill_mode: 'sequential',
    numbering_mode: 'snake_column',
    exam_no_prefix: 'EX',
    next_exam_no: 7,
    seed: '2026',
    source_class_ids: [1, 2],
    candidates: [
      { id: 1, student_id: 1, class_id: 1, student_no: '20260101', class_name: '七年级一班', student_name: '林知夏', excluded: false, exam_no: 'EX0001' },
      { id: 2, student_id: 2, class_id: 1, student_no: '20260102', class_name: '七年级一班', student_name: '周明远', excluded: false, exam_no: 'EX0002' },
      { id: 3, student_id: 3, class_id: 1, student_no: '20260103', class_name: '七年级一班', student_name: '陈思齐', excluded: false, exam_no: 'EX0003' },
      { id: 4, student_id: 21, class_id: 2, student_no: '20260201', class_name: '七年级二班', student_name: '苏晚晴', excluded: false, exam_no: 'EX0004' },
      { id: 5, student_id: 22, class_id: 2, student_no: '20260202', class_name: '七年级二班', student_name: '顾安然', excluded: false, exam_no: 'EX0005' },
      { id: 6, student_id: 23, class_id: 2, student_no: '20260203', class_name: '七年级二班', student_name: '韩子墨', excluded: false, exam_no: 'EX0006' },
    ],
    rooms: [
      { id: 1, room_order: 1, room_code: '01', room_name: '一号标准教室', rows: 2, columns: 4, podium: 'front', positions: JSON.parse(JSON.stringify(examPositions)) },
      { id: 2, room_order: 2, room_code: '02', room_name: '二号标准教室', rows: 2, columns: 4, podium: 'front', positions: JSON.parse(JSON.stringify(examPositions)) },
    ],
    assignments: [
      { candidate_id: 1, room_id: 1, row: 1, column: 1, locked: false },
      { candidate_id: 4, room_id: 1, row: 1, column: 2, locked: false },
      { candidate_id: 2, room_id: 1, row: 1, column: 4, locked: true },
      { candidate_id: 5, room_id: 1, row: 2, column: 1, locked: false },
      { candidate_id: 3, room_id: 2, row: 1, column: 1, locked: false },
      { candidate_id: 6, room_id: 2, row: 1, column: 2, locked: false },
    ],
  };

  const examSources = {
    db_generation: 3,
    classes: [
      { id: 1, name: '七年级一班', students: state.students.slice(0, 3).map(s => ({ id: s.id, class_id: 1, class_name: '七年级一班', student_no: s.student_no, name: s.name })) },
      {
        id: 2, name: '七年级二班',
        students: [
          { id: 21, class_id: 2, class_name: '七年级二班', student_no: '20260201', name: '苏晚晴' },
          { id: 22, class_id: 2, class_name: '七年级二班', student_no: '20260202', name: '顾安然' },
          { id: 23, class_id: 2, class_name: '七年级二班', student_no: '20260203', name: '韩子墨' },
        ],
      },
    ],
    classrooms: [
      { classroom_id: 10, class_id: 1, class_name: '七年级一班', name: '一号标准教室', rows: 2, columns: 4, podium: 'front', seat_count: 6, positions: examPositions },
    ],
  };

  const lockStatus = () => ({
    enabled: state.lockEnabled,
    locked: state.locked,
    idle_timeout_minutes: state.idleTimeout,
    cooldown_seconds: 0,
    corrupted: false,
    corrupted_detail: null,
  });

  const handleInvoke = async (cmd, args = {}) => {
    if (cmd.startsWith('plugin:')) {
      if (cmd === 'plugin:event|listen') return 1;
      if (cmd === 'plugin:event|unlisten') return null;
      return null;
    }
    if (cmd === 'app_lock_status') return lockStatus();
    if (cmd === 'lock_app') { state.locked = true; return lockStatus(); }
    if (cmd === 'unlock_app') {
      if (args.password !== 'test-pass-123') throw '密码错误';
      state.locked = false;
      return lockStatus();
    }
    if (state.locked) throw '应用已锁定，请先解锁';

    switch (cmd) {
      case 'desktop_status':
        return '本地服务已连接';
      case 'dashboard_summary':
        return [
          {
            id: 1, name: '七年级一班', school_year: '2026-2027', term: '上学期',
            students: 6, exams: 2, layouts: 1, max_seats: 9, rules: 3, plans: 1,
            draft_plans: 0, active_plan_name: '十一月启用方案', latest_exam_name: '2026 秋季期中考试',
          },
          {
            id: 2, name: '七年级二班', school_year: '2026-2027', term: '上学期',
            students: 3, exams: 0, layouts: 1, max_seats: 9, rules: 0, plans: 0,
            draft_plans: 0, active_plan_name: null, latest_exam_name: null,
          },
        ];
      case 'class_dashboard_insights':
        if (args.classId === 2) {
          return {
            db_generation: 3,
            class_id: 2,
            class_active: true,
            latest_exam_distribution: null,
            academic_alerts: {
              low_grade_students: [],
              declined_students: [],
              comparison_status: 'insufficient_exams',
              base_exam_name: null,
              target_exam_name: null,
            },
            profile_alerts: {
              discipline_students: [],
              vision_students: [],
              special_needs_students: [],
            },
            seating_gaps: {
              has_active_plan: false,
              active_plan_id: null,
              active_plan_name: null,
              uncovered_front_students: [],
              back_row_low_grade_students: [],
            },
            reminders: [
              {
                kind: 'exam_room_draft', level: 'info', count: 1, extra_count: null,
                target_page: 'examRooms', target_section: null,
                target_exam_id: null, target_plan_id: null,
                target_arrangement_id: '701', target_name: examPlan.name,
              },
            ],
          };
        }
        return {
          db_generation: 3,
          class_id: 1,
          class_active: true,
          latest_exam_distribution: {
            exam_id: 101,
            exam_name: '2026 秋季期中考试',
            exam_date: '2026-11-12',
            rank_grading: true,
            roster_count: 6,
            scored_count: 6,
            absent_count: 0,
            unentered_count: 0,
            grades: [
              { grade: 'A', count: 2, ratio_bp: 3333 },
              { grade: 'B', count: 2, ratio_bp: 3333 },
              { grade: 'C', count: 1, ratio_bp: 1667 },
              { grade: 'D', count: 1, ratio_bp: 1667 },
            ],
          },
          academic_alerts: {
            low_grade_students: [
              { student_id: 6, student_no: '20260106', name: '陆景行', grade: 'D', total_rank: 6, total_score: 21500 },
            ],
            declined_students: [
              { student_id: 5, student_no: '20260105', name: '沈清晏', base_rank: 2, target_rank: 5, rank_drop: 3, rate_delta_bp: -920, base_grade: 'A', target_grade: 'C' },
            ],
            comparison_status: 'comparable',
            base_exam_name: '2026 秋季月考一',
            target_exam_name: '2026 秋季期中考试',
          },
          profile_alerts: {
            discipline_students: [
              { student_id: 4, student_no: '20260104', name: '许嘉禾', detail: '重点关注' },
            ],
            vision_students: [
              { student_id: 2, student_no: '20260102', name: '周明远', detail: '近视' },
              { student_id: 5, student_no: '20260105', name: '沈清晏', detail: '近视' },
            ],
            special_needs_students: [
              { student_id: 2, student_no: '20260102', name: '周明远', detail: '前排需求' },
            ],
          },
          seating_gaps: {
            has_active_plan: true,
            active_plan_id: 501,
            active_plan_name: '十一月启用方案',
            uncovered_front_students: [
              { student_id: 2, student_no: '20260102', name: '周明远', reasons: ['视力关注', '特殊需求'], seated: true, current_depth: 3, max_depth: 3 },
            ],
            back_row_low_grade_students: [
              { student_id: 6, student_no: '20260106', name: '陆景行', grade: 'D', current_depth: 3, max_depth: 3 },
            ],
          },
          reminders: [
            {
              kind: 'score_level_unsynced', level: 'important', count: 2, extra_count: null,
              target_page: 'scores', target_section: null,
              target_exam_id: 101, target_plan_id: null, target_arrangement_id: null,
              target_name: '2026 秋季期中考试',
            },
            {
              kind: 'exam_room_draft', level: 'info', count: 1, extra_count: null,
              target_page: 'examRooms', target_section: null,
              target_exam_id: null, target_plan_id: null, target_arrangement_id: '701',
              target_name: examPlan.name,
            },
          ],
        };
      case 'global_search': {
        const q = String(args.query || '').trim().toLowerCase();
        const limit = args.limit || 8;
        if (!q) {
          return { db_generation: 3, query: '', students: [], classes: [], exams: [], seating_plans: [], exam_arrangements: [] };
        }
        return {
          db_generation: 3,
          query: q,
          students: state.students
            .filter(s =>
              s.name.toLowerCase().includes(q) ||
              s.student_no.toLowerCase().includes(q) ||
              (s.notes || '').toLowerCase().includes(q) ||
              (s.remark || '').toLowerCase().includes(q)
            )
            .slice(0, limit)
            .map(s => ({
              id: s.id, class_id: s.class_id, class_name: '七年级一班',
              student_no: s.student_no, name: s.name, active: !!s.active,
              score_level: s.score_level, notes: s.notes, remark: s.remark,
            })),
          classes: state.classes
            .filter(c => c.name.toLowerCase().includes(q) || c.grade.toLowerCase().includes(q) || c.school_year.toLowerCase().includes(q))
            .slice(0, limit)
            .map(c => ({ id: c.id, name: c.name, grade: c.grade, school_year: c.school_year, term: c.term, active: !!c.active })),
          exams: state.exams
            .filter(e => e.name.toLowerCase().includes(q))
            .slice(0, limit)
            .map(e => ({ id: e.id, class_id: e.class_id, class_name: '七年级一班', name: e.name, exam_date: e.exam_date, is_current: !!e.is_current })),
          seating_plans: [{ id: 501, class_id: 1, class_name: '七年级一班', name: '十一月启用方案', confirmed: true, archived: false }]
            .filter(p => p.name.toLowerCase().includes(q)),
          exam_arrangements: [{ id: '701', name: examPlan.name, confirmed: false }]
            .filter(a => a.name.toLowerCase().includes(q)),
        };
      }
      case 'list_records':
        if (args.resource === 'classes') return state.classes;
        if (args.resource === 'students') return state.students.filter(s => !args.classId || s.class_id === args.classId);
        if (args.resource === 'classrooms') return [{ id: 10, class_id: 1, name: '一号标准教室', rows: 3, columns: 4, podium: 'front', is_default: 1, active: 1, remark: '' }];
        if (args.resource === 'positions') return makePositions();
        if (args.resource === 'rules') return [{ id: 1, class_id: 1, name: '视力前排优先', kind: 'SOFT', weight: 60, enabled: 1, active: 1, config: '{"type":"EYESIGHT"}', remark: '' }];
        if (args.resource === 'relations') return [{ id: 1, class_id: 1, student_id: 2, other_student_id: 4, kind: 'NOT_DESKMATE', active: 1 }];
        return [];
      case 'list_exams':
        return args.classId === 1 ? state.exams : [];
      case 'list_scores':
        return state.students.map((s, idx) => ({
          student_id: s.id,
          student_no: s.student_no,
          name: s.name,
          active: true,
          total_score: (285 - idx * 14) * 100,
          total_rank: idx + 1,
          total_grade: ['A', 'A', 'B', 'B', 'C', 'D'][idx],
          remark: '',
          details: [
            { subject_id: 10, score: (95 - idx * 4) * 100, absent: false, rank: idx + 1, grade: 'A' },
            { subject_id: 11, score: (96 - idx * 5) * 100, absent: false, rank: idx + 1, grade: 'A' },
            { subject_id: 12, score: (94 - idx * 5) * 100, absent: false, rank: idx + 1, grade: 'A' },
          ],
        }));
      case 'list_subject_templates':
        return [];
      case 'list_review_students':
        return state.students.map(s => ({ student_id: s.id, student_no: s.student_no, name: s.name, active: true }));
      case 'score_distribution':
        return {
          status: 'scored',
          full_score: 30000,
          roster_count: 6,
          inactive_in_roster_count: 0,
          scored_count: 6,
          absent_count: 0,
          unentered_count: 0,
          incomplete_total_count: 0,
          zero_score_count: 0,
          partial_total_count: 0,
          average: 25000,
          median: 25000,
          maximum: 28500,
          minimum: 21500,
          reach_60_count: 6,
          reach_60_bp: 10000,
          reach_90_count: 2,
          reach_90_bp: 3333,
          bands: [
            { minimum_percent: 90, minimum_score: 27000, maximum_score: 30000, count: 2, ratio_bp: 3333 },
            { minimum_percent: 80, minimum_score: 24000, maximum_score: 26999, count: 2, ratio_bp: 3333 },
            { minimum_percent: 70, minimum_score: 21000, maximum_score: 23999, count: 2, ratio_bp: 3334 },
            { minimum_percent: 60, minimum_score: 18000, maximum_score: 20999, count: 0, ratio_bp: 0 },
            { minimum_percent: 0, minimum_score: 0, maximum_score: 17999, count: 0, ratio_bp: 0 },
          ],
          grade_counts: { A: 2, B: 2, C: 1, D: 1 },
        };
      case 'compare_exams':
        return {
          base_exam_id: 102,
          target_exam_id: 101,
          scale_mode: 'exact',
          base_full_score: 30000,
          target_full_score: 30000,
          base_average: 24200,
          target_average: 25000,
          cohort_count: 6,
          cohort_base_average: 24200,
          cohort_target_average: 25000,
          improved: 4,
          declined: 1,
          unchanged: 1,
          rows: state.students.map((s, i) => ({
            student_id: s.id, student_no: s.student_no, name: s.name,
            base_score: (278 - i * 14) * 100, target_score: (285 - i * 14) * 100,
            score_delta: i === 4 ? -300 : 700,
            base_rate: 9267 - i * 450, target_rate: 9500 - i * 450, rate_delta: 233,
            base_rank: i + 1, target_rank: i + 1, rank_delta: 0,
          })),
        };
      case 'student_score_trend':
        return {
          student_id: args.studentId || 1,
          student_no: '20260101',
          name: '林知夏',
          points: [
            { exam_id: 102, exam_name: '2026 秋季月考一', exam_date: '2026-10-10', score: 27800, full_score: 30000, rate: 9267, rank: 1, grade: 'A', status: 'scored' },
            { exam_id: 101, exam_name: '2026 秋季期中考试', exam_date: '2026-11-12', score: 28500, full_score: 30000, rate: 9500, rank: 1, grade: 'A', status: 'scored' },
          ],
        };
      case 'inspect_plan_inputs':
        return [];
      case 'list_plans':
        return [{
          id: 501, name: '十一月启用方案',
          classroom_id: 10, classroom_name: '一号标准教室',
          confirmed: true, archived: false, source: 'offline',
          updated_at: '2026-11-28 09:30:00',
        }];
      case 'open_plan':
        return planDetail;
      case 'list_group_inputs':
        return {
          students: state.students.map(s => ({
            id: s.id, name: s.name, student_no: s.student_no,
            gender: s.gender, score_level: s.score_level, discipline: s.discipline,
          })),
          relations: [{ first: 2, second: 4, kind: 'avoid_pair' }],
          avoid_pair_count: 1,
          prefer_pair_count: 0,
        };
      case 'generate_groups':
        return {
          groups: [
            { member_ids: [1, 2, 6], leader_id: null },
            { member_ids: [3, 4, 5], leader_id: null },
          ],
          max_group_size: null,
        };
      case 'list_exam_room_sources':
        return examSources;
      case 'list_exam_arrangements':
        return [{
          id: examPlan.id,
          name: examPlan.name,
          note: examPlan.note,
          confirmed: examPlan.confirmed,
          revision: examPlan.revision,
          candidate_count: examPlan.candidates.length,
          capacity: 12,
          room_count: examPlan.rooms.length,
          conflict_count: 0,
          updated_at: '2026-12-14 14:00:00',
        }];
      case 'get_exam_arrangement':
        return JSON.parse(JSON.stringify({ ...examPlan, evaluation: examStats(examPlan) }));
      case 'validate_exam_arrangement':
        return examStats(args.arrangement);
      case 'list_student_memos':
        return {
          db_generation: 3,
          items: state.memos.filter(m => m.class_id === args.classId && m.student_id === args.studentId),
        };
      case 'add_student_memo': {
        const created = {
          id: state.nextMemoId++,
          class_id: args.classId,
          student_id: args.studentId,
          category: args.category,
          content: String(args.content || '').trim(),
          created_at: '2026-12-15 09:15:00',
        };
        state.memos.unshift(created);
        return created;
      }
      case 'delete_student_memo':
        state.memos = state.memos.filter(m => m.id !== args.memoId);
        return null;
      case 'about_info':
        return {
          version: '0.2.0',
          os: 'Windows',
          arch: 'x86_64',
          sqlite_version: '3.49.1',
          sqlite_schema_version: 7,
          engine_version: 1,
          data_directory: '%APPDATA%\\com.classmatehub.desktop',
          repository_url: 'https://github.com/MeterYoug/ClassmateHub-Rust',
          releases_url: 'https://github.com/MeterYoug/ClassmateHub-Rust/releases',
          default_manifest_url: 'https://github.com/MeterYoug/ClassmateHub-Rust/releases/latest/download/latest.json',
        };
      case 'recovery_status':
        return { blocked: false, db_size: 81920, classes: 2, students: 9, exams: 2, plans: 1, exam_arrangements: 1 };
      case 'list_ai_profiles':
        return { profiles: [], default_id: null };
      default:
        return null;
    }
  };

  window.isTauri = true;
  window.__TAURI_INTERNALS__ = {
    invoke: handleInvoke,
    transformCallback: () => 1,
    convertFileSrc: (p) => p,
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { windowLabel: 'main', label: 'main' },
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };
})();
"""


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self) -> None:
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        super().do_GET()

    def log_message(self, format: str, *args: Any) -> None:
        pass


def start_dist_server(directory: Path) -> tuple[socketserver.TCPServer, str]:
    handler = functools.partial(QuietHandler, directory=str(directory))
    server = socketserver.TCPServer(("127.0.0.1", 0), handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, f"http://127.0.0.1:{port}/"


def check_readiness_contrast(page: Page) -> dict[str, float]:
    swatches = page.locator(".ui-theme-dock [data-theme-choice]")
    original = page.locator("html").get_attribute("data-theme") or "violet"
    ratios = {}
    for swatch in swatches.all():
        theme = swatch.get_attribute("data-theme-choice")
        swatch.click()
        page.wait_for_function("id => document.documentElement.dataset.theme === id", arg=theme)
        ratio = page.locator(".readiness-inline").evaluate(r"""node => {
            const luminance = color => color.match(/\d+/g).slice(0, 3)
                .map(v => Number(v) / 255)
                .map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
                .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0)
            const fg = luminance(getComputedStyle(node).color)
            const bg = luminance(getComputedStyle(node.closest('.workspace-masthead')).backgroundColor)
            return (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05)
        }""")
        if ratio < 4.5:
            raise AssertionError(f"{theme} readiness contrast {ratio:.4f} < 4.5")
        ratios[theme] = ratio
    if len(ratios) != 5:
        raise AssertionError(f"Expected five themes, got {ratios}")
    page.locator(f'.ui-theme-dock [data-theme-choice="{original}"]').click()
    return ratios


def check_classroom_shortcuts(page: Page) -> None:
    for shortcut in ["Control+k", "Control+f"]:
        page.locator(".classroom-mode-overlay").evaluate("node => node.focus()")
        page.wait_for_function("""() => !document.activeElement?.matches('.cm-controls input[type=text]')""", timeout=3000)
        page.keyboard.press(shortcut)
        page.wait_for_function("""() => document.activeElement?.matches('.cm-controls input[type=text]')""", timeout=3000)
        if page.locator(".global-search-backdrop").is_visible():
            raise AssertionError(f"{shortcut} opened global search during projection")


def run_smoke_suite(page: Page, shot_dir: Path, is_l2: bool) -> list[dict[str, Any]]:
    results: list[dict[str, Any]] = []

    def snap(name: str, detail: str) -> None:
        path = shot_dir / name
        page.screenshot(path=str(path), full_page=False)
        results.append({"step": name, "status": "ok", "detail": detail, "screenshot": str(path)})

    # 1. 工作台首页
    page.wait_for_selector("text=工作台", timeout=15000)
    page.wait_for_selector("text=已具备排座条件", timeout=10000)
    page.wait_for_timeout(300)
    snap("01-dashboard.png", "工作台加载与就绪卡片渲染")
    if is_l2:
        check_readiness_contrast(page)

    # 2. 考试与成绩 + 成绩复盘
    page.locator("aside button", has_text="考试与成绩").click()
    page.wait_for_selector("text=2026 秋季期中考试", timeout=10000)
    page.wait_for_timeout(300)
    review_tab = page.get_by_role("tab", name="成绩复盘")
    review_tab.click()
    page.wait_for_selector("text=最高分", timeout=10000)
    page.wait_for_timeout(350)
    snap("02-score-review.png", "考试与成绩 -> 成绩复盘分布图渲染")

    # 3. 智能排座 + 打开方案 + 课堂模式投屏 + 随机点名
    page.locator("aside button", has_text="智能排座").click()
    page.wait_for_selector("text=十一月启用方案", timeout=10000)
    page.get_by_role("button", name="打开").first.click()
    page.wait_for_selector("text=视力前排优先", timeout=10000)
    page.wait_for_timeout(350)
    snap("03-seating-canvas.png", "智能排座画布与右侧规则评分")

    page.get_by_role("button", name="课堂模式").click()
    page.wait_for_selector("text=随机点名", timeout=10000)
    check_classroom_shortcuts(page)
    page.get_by_role("button", name="随机点名").click()
    page.wait_for_timeout(300)
    snap("04-classroom-mode.png", "课堂模式全屏投屏与随机点名")
    page.keyboard.press("Escape")
    page.wait_for_timeout(250)

    # 4. 课堂分组 + 生成均衡分组 + 设为组长
    page.locator("aside button", has_text="课堂分组").click()
    page.wait_for_selector("text=生成分组", timeout=10000)
    page.get_by_role("button", name="生成分组").click()
    page.wait_for_selector("text=设为组长", timeout=10000)
    page.get_by_role("button", name="设为组长").first.click()
    page.wait_for_selector("text=取消组长", timeout=10000)
    page.wait_for_timeout(300)
    snap("05-classroom-groups.png", "课堂分组生成与设组长交互")

    # 5. 考场编排 + 打开跨班方案 + 帮助弹窗
    page.locator("aside button", has_text="考场编排").click()
    page.wait_for_selector("text=2026 秋季期中联考编排", timeout=10000)
    page.get_by_role("button", name="继续编辑").first.click()
    page.wait_for_selector("text=返回方案列表", timeout=10000)
    page.wait_for_timeout(350)
    snap("06-exam-rooms.png", "考场编排跨班多考场工作台")

    # 点击考场帮助按钮（若存在）
    help_btn = page.get_by_role("button", name="帮助").first
    if help_btn.count() > 0 and help_btn.is_visible():
        help_btn.click()
        page.wait_for_selector("text=考场编排帮助", timeout=10000)
        page.wait_for_timeout(250)
        snap("07-exam-rooms-help.png", "考场编排引导帮助弹窗")
        page.keyboard.press("Escape")
        page.wait_for_timeout(250)

    # 6. 多语言切换（English -> 校验无未翻译键 -> 切回简体中文）
    lang_picker = page.locator(".language-picker").first
    lang_picker.click()
    page.locator(".el-select-dropdown__item", has_text="English").click()
    page.wait_for_timeout(350)
    snap("08-i18n-english.png", "界面实时切换 English 渲染验收")
    lang_picker.click()
    page.locator(".el-select-dropdown__item", has_text="简体中文").click()
    page.wait_for_timeout(250)

    # 7. 应用锁：快捷键 Ctrl+Shift+L 锁屏遮蔽 + 密码解锁恢复
    if is_l2:
        page.keyboard.press("Control+Shift+L")
        page.wait_for_selector("input[type='password']", timeout=10000)
        page.wait_for_timeout(300)
        snap("09-lock-screen.png", "Ctrl+Shift+L 一键锁屏遮蔽态")
        page.locator("input[type='password']").fill("test-pass-123")
        page.get_by_role("button", name="解锁").click()
        page.wait_for_selector("text=返回方案列表", timeout=10000)
        page.wait_for_timeout(250)

    return results


def cmd_run(args: argparse.Namespace) -> int:
    task_dir = E2E_ROOT / args.task
    shot_dir = task_dir / "screenshots"
    if shot_dir.exists():
        shutil.rmtree(shot_dir)
    shot_dir.mkdir(parents=True, exist_ok=True)

    server = None
    is_l2 = not bool(args.cdp)
    if is_l2:
        if not DIST_DIR.exists():
            print(f"ERROR: dist directory not found: {DIST_DIR}", file=sys.stderr)
            return 2
        server, target_url = start_dist_server(DIST_DIR)
    else:
        target_url = args.cdp

    console_errors: list[str] = []
    page_errors: list[str] = []
    steps: list[dict[str, Any]] = []
    started = time.time()
    exit_code = 0

    try:
        with sync_playwright() as p:
            if is_l2:
                browser = p.chromium.launch(channel="msedge", headless=True)
                context = browser.new_context(viewport={"width": args.width, "height": args.height})
                context.add_init_script(MOCK_TAURI_BRIDGE_JS)
                page = context.new_page()
            else:
                browser = p.chromium.connect_over_cdp(target_url)
                page = browser.contexts[0].pages[0]

            page.on("console", lambda msg: console_errors.append(msg.text) if msg.type == "error" else None)
            page.on("pageerror", lambda err: page_errors.append(str(err)))

            if is_l2:
                page.goto(target_url, wait_until="networkidle")

            steps = run_smoke_suite(page, shot_dir, is_l2=is_l2)

            if is_l2:
                context.close()
                browser.close()
    except Exception as exc:
        exit_code = 1
        page_errors.append(f"Harness exception: {exc}")
    finally:
        if server is not None:
            server.shutdown()
            server.server_close()

    if console_errors or page_errors:
        exit_code = 1

    report = {
        "task": args.task,
        "level": "L2" if is_l2 else "L1",
        "viewport": f"{args.width}x{args.height}",
        "duration_seconds": round(time.time() - started, 2),
        "console_errors": console_errors,
        "page_errors": page_errors,
        "steps": steps,
        "passed": exit_code == 0,
    }
    report_path = task_dir / "report.json"
    report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return exit_code


def cmd_cleanup(args: argparse.Namespace) -> int:
    task_dir = E2E_ROOT / args.task
    if not task_dir.exists():
        print(f"Nothing to clean: {task_dir}")
        return 0

    keep_names = set(args.keep or [])
    if not keep_names:
        shutil.rmtree(task_dir)
        print(f"Cleaned all passed artifacts and screenshots: {task_dir}")
        return 0

    shot_dir = task_dir / "screenshots"
    issues_dir = task_dir / "issues"
    issues_dir.mkdir(parents=True, exist_ok=True)
    kept: list[str] = []
    removed: list[str] = []
    if shot_dir.exists():
        for file in shot_dir.iterdir():
            if file.name in keep_names:
                dest = issues_dir / file.name
                shutil.move(str(file), str(dest))
                kept.append(str(dest))
            elif file.is_file():
                file.unlink()
                removed.append(file.name)
        if not any(shot_dir.iterdir()):
            shot_dir.rmdir()
    print(json.dumps({"kept_issues": kept, "removed_ok_screenshots": removed}, ensure_ascii=False, indent=2))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="ClassmateHub AI E2E Verification Harness")
    sub = parser.add_subparsers(dest="command", required=True)

    p_run = sub.add_parser("run", help="Run AI real-interaction verification and capture screenshots")
    p_run.add_argument("--task", required=True, help="Task slug under .tmp/ai-e2e/<task>")
    p_run.add_argument("--cdp", default="", help="Optional CDP URL for L1 desktop WebView2 attachment")
    p_run.add_argument("--width", type=int, default=1440)
    p_run.add_argument("--height", type=int, default=900)
    p_run.set_defaults(func=cmd_run)

    p_clean = sub.add_parser("cleanup", help="Clean passed screenshots or keep only issue screenshots")
    p_clean.add_argument("--task", required=True, help="Task slug under .tmp/ai-e2e/<task>")
    p_clean.add_argument("--keep", nargs="*", default=[], help="Filenames of issue screenshots to keep")
    p_clean.set_defaults(func=cmd_cleanup)

    parsed = parser.parse_args()
    return parsed.func(parsed)


if __name__ == "__main__":
    raise SystemExit(main())
