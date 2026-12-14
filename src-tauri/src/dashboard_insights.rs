use crate::database;
use crate::plans;
use crate::recovery::Storage;
use crate::score_analytics::{self, ReviewData, Scale, Status};
use crate::seating::{self, CellKind, Snapshot};
use crate::{Database, DatabaseEpoch};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

const MAX_SEARCH_CHARS: usize = 64;
const DEFAULT_SEARCH_LIMIT: u32 = 8;
const MAX_SEARCH_LIMIT: u32 = 20;
const BACKUP_OVERDUE_SECS: u64 = 14 * 24 * 60 * 60;

fn db_error(error: rusqlite::Error) -> String {
    error.to_string()
}

#[derive(Debug, Serialize)]
pub struct GradeBucket {
    pub grade: String,
    pub count: usize,
    pub ratio_bp: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ExamGradeSummary {
    pub exam_id: i64,
    pub exam_name: String,
    pub exam_date: String,
    pub rank_grading: bool,
    pub roster_count: usize,
    pub scored_count: usize,
    pub absent_count: usize,
    pub unentered_count: usize,
    pub grades: Vec<GradeBucket>,
}

#[derive(Debug, Serialize)]
pub struct LowGradeStudent {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub grade: String,
    pub total_rank: Option<i64>,
    pub total_score: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct DeclinedStudent {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub base_rank: Option<i64>,
    pub target_rank: Option<i64>,
    pub rank_drop: Option<i64>,
    pub rate_delta_bp: Option<i64>,
    pub base_grade: Option<String>,
    pub target_grade: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AcademicAlerts {
    pub low_grade_students: Vec<LowGradeStudent>,
    pub declined_students: Vec<DeclinedStudent>,
    pub comparison_status: String,
    pub base_exam_name: Option<String>,
    pub target_exam_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProfileStudent {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct ProfileAlerts {
    pub discipline_students: Vec<ProfileStudent>,
    pub vision_students: Vec<ProfileStudent>,
    pub special_needs_students: Vec<ProfileStudent>,
}

#[derive(Debug, Serialize)]
pub struct FrontGapStudent {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub reasons: Vec<String>,
    pub seated: bool,
    pub current_depth: Option<u16>,
    pub max_depth: u16,
}

#[derive(Debug, Serialize)]
pub struct BackRowLowGradeStudent {
    pub student_id: i64,
    pub student_no: String,
    pub name: String,
    pub grade: String,
    pub current_depth: u16,
    pub max_depth: u16,
}

#[derive(Debug, Serialize)]
pub struct SeatingGaps {
    pub has_active_plan: bool,
    pub active_plan_id: Option<i64>,
    pub active_plan_name: Option<String>,
    pub uncovered_front_students: Vec<FrontGapStudent>,
    pub back_row_low_grade_students: Vec<BackRowLowGradeStudent>,
}

#[derive(Debug, Serialize)]
pub struct DashboardReminder {
    pub kind: String,
    pub level: String,
    pub count: usize,
    pub extra_count: Option<usize>,
    pub target_page: String,
    pub target_section: Option<String>,
    pub target_exam_id: Option<i64>,
    pub target_plan_id: Option<i64>,
    pub target_arrangement_id: Option<String>,
    pub target_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ClassDashboardInsights {
    pub db_generation: u64,
    pub class_id: i64,
    pub class_active: bool,
    pub latest_exam_distribution: Option<ExamGradeSummary>,
    pub academic_alerts: AcademicAlerts,
    pub profile_alerts: ProfileAlerts,
    pub seating_gaps: SeatingGaps,
    pub reminders: Vec<DashboardReminder>,
}

#[derive(Debug, Serialize)]
pub struct SearchStudentItem {
    pub id: i64,
    pub class_id: i64,
    pub class_name: String,
    pub student_no: String,
    pub name: String,
    pub active: bool,
    pub score_level: String,
    pub notes: String,
    pub remark: String,
}

#[derive(Debug, Serialize)]
pub struct SearchClassItem {
    pub id: i64,
    pub name: String,
    pub grade: String,
    pub school_year: String,
    pub term: String,
    pub active: bool,
}

#[derive(Debug, Serialize)]
pub struct SearchExamItem {
    pub id: i64,
    pub class_id: i64,
    pub class_name: String,
    pub name: String,
    pub exam_date: String,
    pub is_current: bool,
}

#[derive(Debug, Serialize)]
pub struct SearchSeatingPlanItem {
    pub id: i64,
    pub class_id: i64,
    pub class_name: String,
    pub name: String,
    pub confirmed: bool,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
pub struct SearchExamArrangementItem {
    pub id: String,
    pub name: String,
    pub confirmed: bool,
}

#[derive(Debug, Serialize)]
pub struct GlobalSearchResult {
    pub db_generation: u64,
    pub query: String,
    pub students: Vec<SearchStudentItem>,
    pub classes: Vec<SearchClassItem>,
    pub exams: Vec<SearchExamItem>,
    pub seating_plans: Vec<SearchSeatingPlanItem>,
    pub exam_arrangements: Vec<SearchExamArrangementItem>,
}

struct ActiveStudentRow {
    id: i64,
    student_no: String,
    name: String,
    eyesight: String,
    score_level: String,
    discipline: String,
    notes: String,
}

struct ExamMeta {
    id: i64,
    name: String,
    exam_date: String,
    is_current: bool,
    rank_grading: bool,
    has_scores: bool,
}

fn exam_order_key(exam: &ExamMeta) -> (u8, (u32, u32, u32), i64) {
    match score_analytics::exam_date(&exam.exam_date) {
        Some(date) => (0, date, exam.id),
        None => (1, (u32::MAX, u32::MAX, u32::MAX), exam.id),
    }
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn escape_like(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '%' => escaped.push_str("\\%"),
            '_' => escaped.push_str("\\_"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn empty_insights(db_generation: u64, class_id: i64, class_active: bool) -> ClassDashboardInsights {
    ClassDashboardInsights {
        db_generation,
        class_id,
        class_active,
        latest_exam_distribution: None,
        academic_alerts: AcademicAlerts {
            low_grade_students: Vec::new(),
            declined_students: Vec::new(),
            comparison_status: "insufficient_exams".into(),
            base_exam_name: None,
            target_exam_name: None,
        },
        profile_alerts: ProfileAlerts {
            discipline_students: Vec::new(),
            vision_students: Vec::new(),
            special_needs_students: Vec::new(),
        },
        seating_gaps: SeatingGaps {
            has_active_plan: false,
            active_plan_id: None,
            active_plan_name: None,
            uncovered_front_students: Vec::new(),
            back_row_low_grade_students: Vec::new(),
        },
        reminders: Vec::new(),
    }
}

pub(crate) fn compute_class_insights(
    db: &Connection,
    class_id: i64,
    db_generation: u64,
    last_backup_epoch_secs: Option<u64>,
    current_epoch_secs: u64,
) -> Result<ClassDashboardInsights, String> {
    let tx = db.unchecked_transaction().map_err(db_error)?;
    let class_active: Option<bool> = tx
        .query_row(
            "SELECT active=1 FROM seat_class WHERE id=?1",
            [class_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?;
    let Some(is_active) = class_active else {
        return Ok(empty_insights(db_generation, class_id, false));
    };
    if !is_active {
        return Ok(empty_insights(db_generation, class_id, false));
    }

    // 1. Load active students in class
    let mut student_stmt = tx
        .prepare(
            "SELECT id, student_no, name, eyesight, score_level, discipline, notes
             FROM seat_student
             WHERE class_id=?1 AND active=1
             ORDER BY sort_no, student_no, id",
        )
        .map_err(db_error)?;
    let active_students: Vec<ActiveStudentRow> = student_stmt
        .query_map([class_id], |row| {
            Ok(ActiveStudentRow {
                id: row.get(0)?,
                student_no: row.get(1)?,
                name: row.get(2)?,
                eyesight: row.get(3)?,
                score_level: row.get(4)?,
                discipline: row.get(5)?,
                notes: row.get(6)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let active_student_map: HashMap<i64, &ActiveStudentRow> =
        active_students.iter().map(|s| (s.id, s)).collect();

    // 2. Profile alerts
    let mut discipline_students = Vec::new();
    let mut vision_students = Vec::new();
    let mut special_needs_students = Vec::new();
    for student in &active_students {
        if plans::is_discipline_attention(&student.discipline) {
            discipline_students.push(ProfileStudent {
                student_id: student.id,
                student_no: student.student_no.clone(),
                name: student.name.clone(),
                detail: student.discipline.trim().to_string(),
            });
        }
        if plans::is_poor_vision(&student.eyesight) {
            vision_students.push(ProfileStudent {
                student_id: student.id,
                student_no: student.student_no.clone(),
                name: student.name.clone(),
                detail: student.eyesight.trim().to_string(),
            });
        }
        let notes = student.notes.trim();
        if !notes.is_empty() {
            special_needs_students.push(ProfileStudent {
                student_id: student.id,
                student_no: student.student_no.clone(),
                name: student.name.clone(),
                detail: notes.to_string(),
            });
        }
    }

    // 3. Select target exam and previous scored exam for comparison
    let mut exam_stmt = tx
        .prepare(
            "SELECT e.id, e.name, e.exam_date, e.is_current=1, e.rank_grading=1,
                    EXISTS(SELECT 1 FROM seat_student_score s WHERE s.exam_id=e.id AND s.total_score IS NOT NULL)
             FROM seat_exam e
             WHERE e.class_id=?1",
        )
        .map_err(db_error)?;
    let mut exams: Vec<ExamMeta> = exam_stmt
        .query_map([class_id], |row| {
            Ok(ExamMeta {
                id: row.get(0)?,
                name: row.get(1)?,
                exam_date: row.get(2)?,
                is_current: row.get(3)?,
                rank_grading: row.get(4)?,
                has_scores: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;
    exams.sort_by_key(exam_order_key);

    let target_exam = exams
        .iter()
        .find(|exam| exam.is_current)
        .or_else(|| exams.iter().rev().find(|exam| exam.has_scores))
        .or_else(|| exams.last());

    let base_exam = target_exam.and_then(|target| {
        if !target.has_scores {
            return None;
        }
        let scored_exams: Vec<&ExamMeta> = exams.iter().filter(|exam| exam.has_scores).collect();
        let target_pos = scored_exams.iter().position(|exam| exam.id == target.id)?;
        if target_pos > 0 {
            Some(scored_exams[target_pos - 1])
        } else {
            None
        }
    });

    let mut latest_exam_distribution = None;
    let mut low_grade_students = Vec::new();
    let mut declined_students = Vec::new();
    let mut comparison_status = "insufficient_exams".to_string();
    let mut base_exam_name = None;
    let mut target_exam_name = None;
    let mut unsynced_level_count: usize = 0;

    if let Some(target) = target_exam {
        let pair = [base_exam.map_or(target.id, |base| base.id), target.id];
        let review_data = ReviewData::load_in_tx(&tx, class_id, Some(pair))?;
        let distribution = score_analytics::compute_distribution(&review_data, target.id, None)?;

        let mut grades = Vec::new();
        for grade in ["A", "B", "C", "D"] {
            let count = distribution.grade_counts.get(grade).copied().unwrap_or(0);
            grades.push(GradeBucket {
                grade: grade.into(),
                count,
                ratio_bp: score_analytics::ratio_bp(count as i128, distribution.scored_count as i128),
            });
        }
        let e_count = distribution.grade_counts.get("E").copied().unwrap_or(0);
        if e_count > 0 {
            grades.push(GradeBucket {
                grade: "E".into(),
                count: e_count,
                ratio_bp: score_analytics::ratio_bp(
                    e_count as i128,
                    distribution.scored_count as i128,
                ),
            });
        }

        for row in &distribution.rows {
            if !row.student.active {
                continue;
            }
            if let Some(grade) = &row.mark.grade {
                if matches!(grade.as_str(), "D" | "E") {
                    low_grade_students.push(LowGradeStudent {
                        student_id: row.student.student_id,
                        student_no: row.student.student_no.clone(),
                        name: row.student.name.clone(),
                        grade: grade.clone(),
                        total_rank: row.mark.rank,
                        total_score: row.mark.score,
                    });
                }
                if let Some(student_row) = active_student_map.get(&row.student.student_id) {
                    if student_row.score_level.trim() != grade.as_str() {
                        unsynced_level_count += 1;
                    }
                }
            }
        }
        low_grade_students.sort_by(|a, b| {
            b.total_rank
                .unwrap_or(0)
                .cmp(&a.total_rank.unwrap_or(0))
                .then_with(|| a.student_no.cmp(&b.student_no))
        });

        latest_exam_distribution = Some(ExamGradeSummary {
            exam_id: target.id,
            exam_name: target.name.clone(),
            exam_date: target.exam_date.clone(),
            rank_grading: target.rank_grading,
            roster_count: distribution.roster_count,
            scored_count: distribution.scored_count,
            absent_count: distribution.absent_count,
            unentered_count: distribution.unentered_count,
            grades,
        });

        if let Some(base) = base_exam {
            base_exam_name = Some(base.name.clone());
            target_exam_name = Some(target.name.clone());
            let comparison =
                score_analytics::compute_comparison(&review_data, base.id, target.id, None)?;
            if comparison.comparable_scale == Scale::Limited {
                comparison_status = "limited".into();
            } else {
                comparison_status = "comparable".into();
                let scored_total = comparison.target_scored_count.max(1);
                for row in &comparison.rows {
                    if !row.student.active
                        || row.base_status != Status::Scored
                        || row.target_status != Status::Scored
                    {
                        continue;
                    }
                    let rank_drop = match (row.base_rank, row.target_rank) {
                        (Some(b), Some(t)) if t > b => Some(t - b),
                        _ => None,
                    };
                    let significant_rank_drop = rank_drop
                        .is_some_and(|drop| drop >= 5 && (drop as usize) * 10 >= scored_total);
                    let significant_rate_drop =
                        row.rate_delta_bp.is_some_and(|delta| delta <= -800);
                    if significant_rank_drop || significant_rate_drop {
                        declined_students.push(DeclinedStudent {
                            student_id: row.student.student_id,
                            student_no: row.student.student_no.clone(),
                            name: row.student.name.clone(),
                            base_rank: row.base_rank,
                            target_rank: row.target_rank,
                            rank_drop,
                            rate_delta_bp: row.rate_delta_bp,
                            base_grade: row.base_grade.clone(),
                            target_grade: row.target_grade.clone(),
                        });
                    }
                }
                declined_students.sort_by(|a, b| {
                    a.rate_delta_bp
                        .unwrap_or(0)
                        .cmp(&b.rate_delta_bp.unwrap_or(0))
                        .then_with(|| b.rank_drop.unwrap_or(0).cmp(&a.rank_drop.unwrap_or(0)))
                        .then_with(|| a.student_no.cmp(&b.student_no))
                });
            }
        }
    }

    // 4. Active plan, FRONT_ROW rules, seating gaps & roster drift
    let mut front_rule_students: HashSet<i64> = HashSet::new();
    let mut rule_stmt = tx
        .prepare(
            "SELECT config FROM seat_rule
             WHERE class_id=?1 AND active=1 AND enabled=1 AND kind='HARD'",
        )
        .map_err(db_error)?;
    let rule_configs: Vec<String> = rule_stmt
        .query_map([class_id], |row| row.get(0))
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;
    for raw in rule_configs {
        if let Ok(config) = serde_json::from_str::<Value>(&raw) {
            if config.get("type").and_then(Value::as_str) == Some("FRONT_ROW") {
                if let Some(ids) = database::rule_students(&config) {
                    front_rule_students.extend(ids);
                }
            }
        }
    }

    let active_plan_row: Option<(i64, String, String)> = tx
        .query_row(
            "SELECT id, name, snapshot FROM seat_plan
             WHERE class_id=?1 AND status='confirmed' AND archived=0
             ORDER BY id DESC LIMIT 1",
            [class_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(db_error)?;

    let mut uncovered_front_students = Vec::new();
    let mut back_row_low_grade_students = Vec::new();
    let mut active_plan_id = None;
    let mut active_plan_name = None;
    let mut drift_added = 0usize;
    let mut drift_removed = 0usize;

    if let Some((plan_id, plan_name, snapshot_json)) = active_plan_row {
        active_plan_id = Some(plan_id);
        active_plan_name = Some(plan_name);
        if let Ok(snapshot) = serde_json::from_str::<Snapshot>(&snapshot_json) {
            // Drift check between snapshot students and current active students
            let snapshot_student_ids: HashSet<i64> =
                snapshot.students.iter().map(|s| s.id).collect();
            let current_student_ids: HashSet<i64> = active_students.iter().map(|s| s.id).collect();
            drift_added = current_student_ids.difference(&snapshot_student_ids).count();
            drift_removed = snapshot_student_ids.difference(&current_student_ids).count();

            let mut assignment_stmt = tx
                .prepare("SELECT student_id, position_id FROM seat_assignment WHERE plan_id=?1")
                .map_err(db_error)?;
            let assignments: HashMap<i64, i64> = assignment_stmt
                .query_map([plan_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(db_error)?
                .collect::<Result<_, _>>()
                .map_err(db_error)?;

            let position_depths: HashMap<i64, u16> = snapshot
                .positions
                .iter()
                .filter(|p| p.kind == CellKind::Seat)
                .map(|p| (p.id, snapshot.depth(p)))
                .collect();
            let seat_depths: BTreeSet<u16> = position_depths.values().copied().collect();
            let max_depth = seat_depths
                .iter()
                .next_back()
                .copied()
                .unwrap_or_else(|| snapshot.maximum_depth());
            let front_depths: BTreeSet<u16> = seat_depths.iter().copied().take(2).collect();
            let back_depths: BTreeSet<u16> = if seat_depths.len() <= 2 {
                BTreeSet::new()
            } else {
                let mut rotation_back = seating::back_row_depths(&snapshot);
                let target_count = 2.min(seat_depths.len() - 2);
                if rotation_back.len() < target_count {
                    rotation_back = seat_depths
                        .iter()
                        .rev()
                        .copied()
                        .take(target_count)
                        .collect();
                }
                rotation_back
            };

            // Front coverage risk for poor vision / special needs
            for student in &active_students {
                let mut reasons = Vec::new();
                if plans::is_poor_vision(&student.eyesight) {
                    reasons.push("视力关注".into());
                }
                if !student.notes.trim().is_empty() {
                    reasons.push("特殊需求".into());
                }
                if reasons.is_empty() || front_rule_students.contains(&student.id) {
                    continue;
                }
                let current_depth = assignments
                    .get(&student.id)
                    .and_then(|pos_id| position_depths.get(pos_id).copied());
                let seated = current_depth.is_some();
                let in_front = current_depth.is_some_and(|depth| front_depths.contains(&depth));
                if !in_front {
                    uncovered_front_students.push(FrontGapStudent {
                        student_id: student.id,
                        student_no: student.student_no.clone(),
                        name: student.name.clone(),
                        reasons,
                        seated,
                        current_depth,
                        max_depth,
                    });
                }
            }

            // Back-row low-grade risk
            if !back_depths.is_empty() {
                for student in &low_grade_students {
                    if let Some(depth) = assignments
                        .get(&student.student_id)
                        .and_then(|pos_id| position_depths.get(pos_id).copied())
                    {
                        if back_depths.contains(&depth) {
                            back_row_low_grade_students.push(BackRowLowGradeStudent {
                                student_id: student.student_id,
                                student_no: student.student_no.clone(),
                                name: student.name.clone(),
                                grade: student.grade.clone(),
                                current_depth: depth,
                                max_depth,
                            });
                        }
                    }
                }
            }
        }
    }

    // 5. Data-driven reminders (Module 2)
    let mut reminders = Vec::new();

    // 5.1 Seat capacity check
    let (layout_count, max_seats): (i64, i64) = tx
        .query_row(
            "SELECT
                (SELECT count(*) FROM seat_classroom room WHERE room.class_id=?1 AND room.active=1 AND
                    EXISTS(SELECT 1 FROM seat_position WHERE classroom_id=room.id AND active=1 AND kind='seat')),
                (SELECT coalesce(max((SELECT count(*) FROM seat_position WHERE classroom_id=room.id AND active=1 AND
                    kind='seat' AND row_number<=room.rows AND column_number<=room.columns)), 0)
                    FROM seat_classroom room WHERE room.class_id=?1 AND room.active=1)",
            [class_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db_error)?;
    let student_count = active_students.len();
    if layout_count == 0 || (student_count as i64) > max_seats {
        reminders.push(DashboardReminder {
            kind: "seat_capacity".into(),
            level: "warning".into(),
            count: student_count,
            extra_count: Some(max_seats.max(0) as usize),
            target_page: "management".into(),
            target_section: Some("classrooms".into()),
            target_exam_id: None,
            target_plan_id: None,
            target_arrangement_id: None,
            target_name: None,
        });
    }

    // 5.2 Score level unsynced
    if unsynced_level_count > 0 {
        if let Some(target) = target_exam {
            reminders.push(DashboardReminder {
                kind: "score_level_unsynced".into(),
                level: "important".into(),
                count: unsynced_level_count,
                extra_count: None,
                target_page: "scores".into(),
                target_section: None,
                target_exam_id: Some(target.id),
                target_plan_id: None,
                target_arrangement_id: None,
                target_name: Some(target.name.clone()),
            });
        }
    }

    // 5.3 Active plan roster drift
    if drift_added > 0 || drift_removed > 0 {
        reminders.push(DashboardReminder {
            kind: "plan_roster_drift".into(),
            level: "important".into(),
            count: drift_added,
            extra_count: Some(drift_removed),
            target_page: "seating".into(),
            target_section: None,
            target_exam_id: None,
            target_plan_id: active_plan_id,
            target_arrangement_id: None,
            target_name: active_plan_name.clone(),
        });
    }

    // 5.4 Unconfirmed seating plan drafts in current class
    let seating_draft_count: i64 = tx
        .query_row(
            "SELECT count(*) FROM seat_plan WHERE class_id=?1 AND status='draft'",
            [class_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if seating_draft_count > 0 {
        let latest_draft: Option<(i64, String)> = tx
            .query_row(
                "SELECT id, name FROM seat_plan WHERE class_id=?1 AND status='draft' ORDER BY updated_at DESC, id DESC LIMIT 1",
                [class_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        reminders.push(DashboardReminder {
            kind: "seating_draft".into(),
            level: "info".into(),
            count: seating_draft_count as usize,
            extra_count: None,
            target_page: "seating".into(),
            target_section: None,
            target_exam_id: None,
            target_plan_id: latest_draft.as_ref().map(|(id, _)| *id),
            target_arrangement_id: None,
            target_name: latest_draft.map(|(_, name)| name),
        });
    }

    // 5.5 Unconfirmed exam arrangement drafts (global)
    let exam_draft_count: i64 = tx
        .query_row(
            "SELECT count(*) FROM exam_arrangement WHERE confirmed=0",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if exam_draft_count > 0 {
        let latest_exam_draft: Option<(i64, String)> = tx
            .query_row(
                "SELECT id, name FROM exam_arrangement WHERE confirmed=0 ORDER BY updated_at DESC, id DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        reminders.push(DashboardReminder {
            kind: "exam_room_draft".into(),
            level: "info".into(),
            count: exam_draft_count as usize,
            extra_count: None,
            target_page: "examRooms".into(),
            target_section: None,
            target_exam_id: None,
            target_plan_id: None,
            target_arrangement_id: latest_exam_draft.as_ref().map(|(id, _)| id.to_string()),
            target_name: latest_exam_draft.map(|(_, name)| name),
        });
    }

    // 5.6 Backup overdue reminder (> 14 days or never backed up while business data exists)
    let has_business_data: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM seat_student WHERE active=1)
                 OR EXISTS(SELECT 1 FROM seat_exam)
                 OR EXISTS(SELECT 1 FROM seat_plan)
                 OR EXISTS(SELECT 1 FROM exam_arrangement)",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if has_business_data {
        let overdue_days = match last_backup_epoch_secs {
            None => Some(0usize),
            Some(last_secs) => {
                let elapsed = current_epoch_secs.saturating_sub(last_secs);
                if elapsed >= BACKUP_OVERDUE_SECS {
                    Some((elapsed / (24 * 60 * 60)) as usize)
                } else {
                    None
                }
            }
        };
        if let Some(days) = overdue_days {
            reminders.push(DashboardReminder {
                kind: "backup_overdue".into(),
                level: "info".into(),
                count: days,
                extra_count: None,
                target_page: "backup".into(),
                target_section: None,
                target_exam_id: None,
                target_plan_id: None,
                target_arrangement_id: None,
                target_name: None,
            });
        }
    }

    Ok(ClassDashboardInsights {
        db_generation,
        class_id,
        class_active: true,
        latest_exam_distribution,
        academic_alerts: AcademicAlerts {
            low_grade_students,
            declined_students,
            comparison_status,
            base_exam_name,
            target_exam_name,
        },
        profile_alerts: ProfileAlerts {
            discipline_students,
            vision_students,
            special_needs_students,
        },
        seating_gaps: SeatingGaps {
            has_active_plan: active_plan_id.is_some(),
            active_plan_id,
            active_plan_name,
            uncovered_front_students,
            back_row_low_grade_students,
        },
        reminders,
    })
}

pub(crate) fn compute_global_search(
    db: &Connection,
    query: &str,
    limit: Option<u32>,
    db_generation: u64,
) -> Result<GlobalSearchResult, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(GlobalSearchResult {
            db_generation,
            query: String::new(),
            students: Vec::new(),
            classes: Vec::new(),
            exams: Vec::new(),
            seating_plans: Vec::new(),
            exam_arrangements: Vec::new(),
        });
    }
    if trimmed.chars().count() > MAX_SEARCH_CHARS {
        return Err("搜索关键字不能超过 64 个字符".into());
    }
    let limit = i64::from(limit.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT));
    let pattern = format!("%{}%", escape_like(&trimmed.to_lowercase()));

    let tx = db.unchecked_transaction().map_err(db_error)?;

    let mut student_stmt = tx
        .prepare(
            "SELECT s.id, s.class_id, c.name, s.student_no, s.name, s.active=1, s.score_level, s.notes, s.remark
             FROM seat_student s
             JOIN seat_class c ON c.id = s.class_id
             WHERE lower(s.name) LIKE ?1 ESCAPE '\\'
                OR lower(s.student_no) LIKE ?1 ESCAPE '\\'
                OR lower(s.notes) LIKE ?1 ESCAPE '\\'
                OR lower(s.remark) LIKE ?1 ESCAPE '\\'
             ORDER BY s.active DESC, c.active DESC, s.class_id, s.sort_no, s.student_no, s.id
             LIMIT ?2",
        )
        .map_err(db_error)?;
    let students: Vec<SearchStudentItem> = student_stmt
        .query_map(params![&pattern, limit], |row| {
            Ok(SearchStudentItem {
                id: row.get(0)?,
                class_id: row.get(1)?,
                class_name: row.get(2)?,
                student_no: row.get(3)?,
                name: row.get(4)?,
                active: row.get(5)?,
                score_level: row.get(6)?,
                notes: row.get(7)?,
                remark: row.get(8)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut class_stmt = tx
        .prepare(
            "SELECT id, name, grade, school_year, term, active=1
             FROM seat_class
             WHERE lower(name) LIKE ?1 ESCAPE '\\'
                OR lower(grade) LIKE ?1 ESCAPE '\\'
                OR lower(school_year) LIKE ?1 ESCAPE '\\'
             ORDER BY active DESC, id
             LIMIT ?2",
        )
        .map_err(db_error)?;
    let classes: Vec<SearchClassItem> = class_stmt
        .query_map(params![&pattern, limit], |row| {
            Ok(SearchClassItem {
                id: row.get(0)?,
                name: row.get(1)?,
                grade: row.get(2)?,
                school_year: row.get(3)?,
                term: row.get(4)?,
                active: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut exam_stmt = tx
        .prepare(
            "SELECT e.id, e.class_id, c.name, e.name, e.exam_date, e.is_current=1
             FROM seat_exam e
             JOIN seat_class c ON c.id = e.class_id
             WHERE lower(e.name) LIKE ?1 ESCAPE '\\'
             ORDER BY e.is_current DESC, e.exam_date DESC, e.id DESC
             LIMIT ?2",
        )
        .map_err(db_error)?;
    let exams: Vec<SearchExamItem> = exam_stmt
        .query_map(params![&pattern, limit], |row| {
            Ok(SearchExamItem {
                id: row.get(0)?,
                class_id: row.get(1)?,
                class_name: row.get(2)?,
                name: row.get(3)?,
                exam_date: row.get(4)?,
                is_current: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut seating_stmt = tx
        .prepare(
            "SELECT p.id, p.class_id, c.name, p.name, p.status='confirmed', p.archived=1
             FROM seat_plan p
             JOIN seat_class c ON c.id = p.class_id
             WHERE lower(p.name) LIKE ?1 ESCAPE '\\'
             ORDER BY (p.status='confirmed' AND p.archived=0) DESC, p.updated_at DESC, p.id DESC
             LIMIT ?2",
        )
        .map_err(db_error)?;
    let seating_plans: Vec<SearchSeatingPlanItem> = seating_stmt
        .query_map(params![&pattern, limit], |row| {
            Ok(SearchSeatingPlanItem {
                id: row.get(0)?,
                class_id: row.get(1)?,
                class_name: row.get(2)?,
                name: row.get(3)?,
                confirmed: row.get(4)?,
                archived: row.get(5)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    let mut arrangement_stmt = tx
        .prepare(
            "SELECT id, name, confirmed=1
             FROM exam_arrangement
             WHERE lower(name) LIKE ?1 ESCAPE '\\'
             ORDER BY confirmed ASC, updated_at DESC, id DESC
             LIMIT ?2",
        )
        .map_err(db_error)?;
    let exam_arrangements: Vec<SearchExamArrangementItem> = arrangement_stmt
        .query_map(params![&pattern, limit], |row| {
            let id: i64 = row.get(0)?;
            Ok(SearchExamArrangementItem {
                id: id.to_string(),
                name: row.get(1)?,
                confirmed: row.get(2)?,
            })
        })
        .map_err(db_error)?
        .collect::<Result<_, _>>()
        .map_err(db_error)?;

    Ok(GlobalSearchResult {
        db_generation,
        query: trimmed.to_string(),
        students,
        classes,
        exams,
        seating_plans,
        exam_arrangements,
    })
}

#[tauri::command]
pub fn class_dashboard_insights(
    database: State<'_, Database>,
    storage: State<'_, Storage>,
    epoch: State<'_, DatabaseEpoch>,
    class_id: i64,
    expected_db_generation: Option<u64>,
) -> Result<ClassDashboardInsights, String> {
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    let db = database.connection()?;
    let generation = epoch.current();
    if let Some(expected) = expected_db_generation {
        if generation != expected {
            return Err(crate::DB_RESTORED.into());
        }
    }
    compute_class_insights(
        &db,
        class_id,
        generation,
        storage.last_backup_epoch_secs(),
        now_epoch_secs(),
    )
}

#[tauri::command]
pub fn global_search(
    database: State<'_, Database>,
    epoch: State<'_, DatabaseEpoch>,
    query: String,
    limit: Option<u32>,
    expected_db_generation: Option<u64>,
) -> Result<GlobalSearchResult, String> {
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    let db = database.connection()?;
    let generation = epoch.current();
    if let Some(expected) = expected_db_generation {
        if generation != expected {
            return Err(crate::DB_RESTORED.into());
        }
    }
    compute_global_search(&db, &query, limit, generation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scores::{self, Exam, ScoreInput, Subject};

    fn fresh_db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        database::initialize(&mut db).unwrap();
        db
    }

    fn seed_class_and_students(db: &mut Connection) -> (i64, i64) {
        db.execute(
            "INSERT INTO seat_class(id, name, school_stage, grade, school_year, term, subjects, active)
             VALUES (1, '七年级一班', '初中', '初中一年级', '2026-2027', '上学期', '语文,数学', 1)",
            [],
        )
        .unwrap();
        // 6 active students + 1 inactive student
        for (id, no, name, vision, disc, notes, level, active) in [
            (1, "0001", "林知夏", "正常", "正常", "", "A", 1),
            (2, "0002", "周明远", "近视", "正常", "需靠前", "B", 1),
            (3, "0003", "陈思齐", "正常", "重点关注", "", "B", 1),
            (4, "0004", "许嘉禾", "视力较差", "正常", "", "C", 1),
            (5, "0005", "沈清晏", "正常", "正常", "左耳听力弱", "C", 1),
            (6, "0006", "陆景行", "正常", "正常", "", "C", 1),
            (7, "0007", "旧同学", "近视", "重点关注", "已转学", "D", 0),
        ] {
            db.execute(
                "INSERT INTO seat_student(id, class_id, student_no, name, gender, height, eyesight, score_level, discipline, notes, sort_no, active)
                 VALUES (?1, 1, ?2, ?3, '男', 165, ?4, ?5, ?6, ?7, ?1, ?8)",
                params![id, no, name, vision, level, disc, notes, active],
            )
            .unwrap();
        }
        // Classroom: 4 rows x 2 cols = 8 seats, podium = 'right' to test four-way podium depth
        db.execute(
            "INSERT INTO seat_classroom(id, class_id, name, rows, columns, podium, is_default, active)
             VALUES (10, 1, '东侧讲台教室', 2, 4, 'right', 1, 1)",
            [],
        )
        .unwrap();
        let mut pos_id = 1;
        for row in 1..=2 {
            for col in 1..=4 {
                db.execute(
                    "INSERT INTO seat_position(id, class_id, classroom_id, row_number, column_number, kind, desk_group, active)
                     VALUES (?1, 1, 10, ?2, ?3, 'seat', '', 1)",
                    params![pos_id, row, col],
                )
                .unwrap();
                pos_id += 1;
            }
        }
        (1, 10)
    }

    #[test]
    fn handles_empty_database_and_inactive_class_safely() {
        let db = fresh_db();
        let insights = compute_class_insights(&db, 999, 1, None, 100_000).unwrap();
        assert!(!insights.class_active);
        assert!(insights.latest_exam_distribution.is_none());
        assert!(insights.reminders.is_empty());

        let search = compute_global_search(&db, "七年级", None, 1).unwrap();
        assert!(search.students.is_empty());
        assert!(search.classes.is_empty());
    }

    #[test]
    fn computes_distribution_decline_profile_seating_gaps_and_reminders() {
        let mut db = fresh_db();
        let (class_id, classroom_id) = seed_class_and_students(&mut db);

        // Two comparable exams
        let exam1_id = scores::save_exam(
            &mut db,
            Exam {
                id: 0,
                class_id,
                name: "月考一".into(),
                exam_date: "2026-10-10".into(),
                is_current: false,
                rank_grading: false,
                thresholds: [90, 80, 70, 60],
                remark: String::new(),
                subjects: vec![Subject {
                    id: 0,
                    name: "数学".into(),
                    full_score: 10000,
                    counts_toward_total: true,
                }],
            },
            None,
        )
        .unwrap();
        let subj1: i64 = db
            .query_row(
                "SELECT id FROM seat_exam_subject WHERE exam_id=?1",
                [exam1_id],
                |r| r.get(0),
            )
            .unwrap();
        scores::save_scores(
            &mut db,
            exam1_id,
            vec![
                ScoreInput { student_id: 1, subject_id: subj1, value: "95".into() },
                ScoreInput { student_id: 2, subject_id: subj1, value: "85".into() },
                ScoreInput { student_id: 3, subject_id: subj1, value: "82".into() },
                ScoreInput { student_id: 4, subject_id: subj1, value: "78".into() },
                ScoreInput { student_id: 5, subject_id: subj1, value: "75".into() },
                ScoreInput { student_id: 6, subject_id: subj1, value: "88".into() },
            ],
            None,
        )
        .unwrap();

        let exam2_id = scores::save_exam(
            &mut db,
            Exam {
                id: 0,
                class_id,
                name: "期中考试".into(),
                exam_date: "2026-11-12".into(),
                is_current: true,
                rank_grading: false,
                thresholds: [90, 80, 70, 60],
                remark: String::new(),
                subjects: vec![Subject {
                    id: 0,
                    name: "数学".into(),
                    full_score: 10000,
                    counts_toward_total: true,
                }],
            },
            None,
        )
        .unwrap();
        let subj2: i64 = db
            .query_row(
                "SELECT id FROM seat_exam_subject WHERE exam_id=?1",
                [exam2_id],
                |r| r.get(0),
            )
            .unwrap();
        // Student 7 takes exam 2 while active, then becomes inactive (transferred out)
        db.execute("UPDATE seat_student SET active=1 WHERE id=7", []).unwrap();
        // Student 6 drops from 88 to 62 (rate drop -26% and grade D -> unsynced vs 'C')
        scores::save_scores(
            &mut db,
            exam2_id,
            vec![
                ScoreInput { student_id: 1, subject_id: subj2, value: "96".into() },
                ScoreInput { student_id: 2, subject_id: subj2, value: "84".into() },
                ScoreInput { student_id: 3, subject_id: subj2, value: "81".into() },
                ScoreInput { student_id: 4, subject_id: subj2, value: "76".into() },
                ScoreInput { student_id: 5, subject_id: subj2, value: "72".into() },
                ScoreInput { student_id: 6, subject_id: subj2, value: "62".into() },
                ScoreInput { student_id: 7, subject_id: subj2, value: "50".into() },
            ],
            None,
        )
        .unwrap();
        db.execute("UPDATE seat_student SET active=0 WHERE id=7", []).unwrap();

        // Build confirmed active plan with podium = 'right' (columns 4,3 = front depths 1,2; columns 2,1 = back depths 3,4)
        let snap = plans::snapshot(&db, class_id, classroom_id, Some(exam2_id)).unwrap();
        let mut plan = plans::new_draft(snap, 1);
        plan.name = "期中启用方案".into();
        // Position mapping: row 1 cols 1..4 => pos 1..4; row 2 cols 1..4 => pos 5..8
        // Podium right => col 4 (pos 4,8) depth=1; col 3 (pos 3,7) depth=2; col 2 (pos 2,6) depth=3; col 1 (pos 1,5) depth=4
        plan.assignments = vec![
            crate::seating::Assignment { student_id: 1, position_id: 4, locked: false }, // depth 1
            crate::seating::Assignment { student_id: 2, position_id: 2, locked: false }, // depth 3, later covered by FRONT_ROW rule
            crate::seating::Assignment { student_id: 3, position_id: 3, locked: false }, // depth 2
            crate::seating::Assignment { student_id: 4, position_id: 1, locked: false }, // poor vision, depth 4 (uncovered!)
            crate::seating::Assignment { student_id: 5, position_id: 7, locked: false }, // special needs, depth 2 (already in front 2!)
            crate::seating::Assignment { student_id: 6, position_id: 5, locked: false }, // grade D, depth 4 (back row risk!)
        ];
        plans::save(&mut db, plan, true).unwrap();

        // Add FRONT_ROW hard rule for student 2 only (so student 4 & 5 have no front rule)
        db.execute(
            "INSERT INTO seat_rule(class_id, name, kind, weight, config, enabled, active)
             VALUES (?1, '前排照顾', 'HARD', 100, '{\"type\":\"FRONT_ROW\",\"student_ids\":[2],\"max_row\":2}', 1, 1)",
            [class_id],
        )
        .unwrap();

        // Add a new active student after plan saved -> roster drift
        db.execute(
            "INSERT INTO seat_student(id, class_id, student_no, name, eyesight, score_level, discipline, notes, sort_no, active)
             VALUES (8, 1, '0008', '新转入', '正常', '', '正常', '', 8, 1)",
            [],
        )
        .unwrap();

        let insights = compute_class_insights(&db, class_id, 7, None, 200_000).unwrap();
        assert_eq!(insights.db_generation, 7);
        assert!(insights.class_active);

        let dist = insights.latest_exam_distribution.as_ref().unwrap();
        assert_eq!(dist.exam_id, exam2_id);
        assert_eq!(dist.scored_count, 7);

        // Inactive student 7 must be filtered out of alerts
        assert_eq!(insights.academic_alerts.low_grade_students.len(), 1);
        assert_eq!(insights.academic_alerts.low_grade_students[0].student_id, 6);

        assert_eq!(insights.academic_alerts.comparison_status, "comparable");
        assert_eq!(insights.academic_alerts.declined_students.len(), 1);
        assert_eq!(insights.academic_alerts.declined_students[0].student_id, 6);

        assert_eq!(insights.profile_alerts.discipline_students.len(), 1);
        assert_eq!(insights.profile_alerts.discipline_students[0].student_id, 3);
        assert_eq!(insights.profile_alerts.vision_students.len(), 2);
        assert_eq!(insights.profile_alerts.special_needs_students.len(), 2);

        // Student 2 is covered by FRONT_ROW rule, student 5 is at depth 2, only student 4 is uncovered
        assert!(insights.seating_gaps.has_active_plan);
        assert_eq!(insights.seating_gaps.uncovered_front_students.len(), 1);
        assert_eq!(insights.seating_gaps.uncovered_front_students[0].student_id, 4);
        assert_eq!(insights.seating_gaps.uncovered_front_students[0].current_depth, Some(4));

        // Student 6 is D grade at depth 4 (back row)
        assert_eq!(insights.seating_gaps.back_row_low_grade_students.len(), 1);
        assert_eq!(insights.seating_gaps.back_row_low_grade_students[0].student_id, 6);

        // Reminders: score_level_unsynced, plan_roster_drift (1 added), backup_overdue
        let kinds: Vec<&str> = insights.reminders.iter().map(|r| r.kind.as_str()).collect();
        assert!(kinds.contains(&"score_level_unsynced"));
        assert!(kinds.contains(&"plan_roster_drift"));
        assert!(kinds.contains(&"backup_overdue"));
        let drift = insights.reminders.iter().find(|r| r.kind == "plan_roster_drift").unwrap();
        assert_eq!(drift.count, 1);
        assert_eq!(drift.extra_count, Some(0));

        // Fresh backup within 14 days suppresses backup_overdue
        let fresh = compute_class_insights(&db, class_id, 7, Some(200_000 - 3600), 200_000).unwrap();
        assert!(!fresh.reminders.iter().any(|r| r.kind == "backup_overdue"));
    }

    #[test]
    fn skips_decline_alert_when_exams_are_not_comparable() {
        let mut db = fresh_db();
        let (class_id, _) = seed_class_and_students(&mut db);

        let e1 = scores::save_exam(
            &mut db,
            Exam {
                id: 0,
                class_id,
                name: "语数考".into(),
                exam_date: "2026-10-01".into(),
                is_current: false,
                rank_grading: false,
                thresholds: [90, 80, 70, 60],
                remark: String::new(),
                subjects: vec![Subject {
                    id: 0,
                    name: "语文".into(),
                    full_score: 10000,
                    counts_toward_total: true,
                }],
            },
            None,
        )
        .unwrap();
        let s1: i64 = db.query_row("SELECT id FROM seat_exam_subject WHERE exam_id=?1", [e1], |r| r.get(0)).unwrap();
        scores::save_scores(
            &mut db,
            e1,
            vec![ScoreInput { student_id: 1, subject_id: s1, value: "95".into() }],
            None,
        )
        .unwrap();

        let e2 = scores::save_exam(
            &mut db,
            Exam {
                id: 0,
                class_id,
                name: "纯数考".into(),
                exam_date: "2026-11-01".into(),
                is_current: true,
                rank_grading: false,
                thresholds: [90, 80, 70, 60],
                remark: String::new(),
                subjects: vec![Subject {
                    id: 0,
                    name: "数学".into(),
                    full_score: 10000,
                    counts_toward_total: true,
                }],
            },
            None,
        )
        .unwrap();
        let s2: i64 = db.query_row("SELECT id FROM seat_exam_subject WHERE exam_id=?1", [e2], |r| r.get(0)).unwrap();
        scores::save_scores(
            &mut db,
            e2,
            vec![ScoreInput { student_id: 1, subject_id: s2, value: "50".into() }],
            None,
        )
        .unwrap();

        let insights = compute_class_insights(&db, class_id, 1, Some(100), 200).unwrap();
        assert_eq!(insights.academic_alerts.comparison_status, "limited");
        assert!(insights.academic_alerts.declined_students.is_empty());
    }

    #[test]
    fn global_search_escapes_wildcards_matches_leading_zeros_and_respects_limits() {
        let mut db = fresh_db();
        let (class_id, _) = seed_class_and_students(&mut db);
        db.execute(
            "UPDATE seat_student SET notes='100%_测试\\备注' WHERE id=1",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO exam_arrangement(id, name, confirmed, revision, strategy, fill_mode, numbering_mode, seed)
             VALUES (9007199254740993, '期中%统考_考场', 0, 1, 'spread_class', 'sequential', 'snake_column', '1')",
            [],
        )
        .unwrap();

        // Wildcard literal matching: '%' must not match all rows
        let wild = compute_global_search(&db, "100%_", None, 3).unwrap();
        assert_eq!(wild.db_generation, 3);
        assert_eq!(wild.students.len(), 1);
        assert_eq!(wild.students[0].id, 1);

        // Backslash literal
        let slash = compute_global_search(&db, "\\备注", None, 3).unwrap();
        assert_eq!(slash.students.len(), 1);
        assert_eq!(slash.students[0].id, 1);

        // Leading-zero student_no & inactive student included with active=false
        let inactive = compute_global_search(&db, "0007", None, 3).unwrap();
        assert_eq!(inactive.students.len(), 1);
        assert!(!inactive.students[0].active);

        // Large 64-bit arrangement ID serialized as exact decimal string
        let exam_arr = compute_global_search(&db, "期中%统考", None, 3).unwrap();
        assert_eq!(exam_arr.exam_arrangements.len(), 1);
        assert_eq!(exam_arr.exam_arrangements[0].id, "9007199254740993");

        // Limit enforcement
        let limited = compute_global_search(&db, "000", Some(2), 3).unwrap();
        assert_eq!(limited.students.len(), 2);

        // Query length guard (> 64 chars)
        let too_long = "a".repeat(65);
        assert!(compute_global_search(&db, &too_long, None, 3).is_err());

        // Blank query returns empty without error
        let blank = compute_global_search(&db, "   ", None, 3).unwrap();
        assert!(blank.students.is_empty() && blank.classes.is_empty());
        let _ = class_id;
    }
}
