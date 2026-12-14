use crate::{
    database, scores,
    seating::{
        self, Assignment, CellKind, FrontRule, PodiumSide, Position, Rating, Relation, RelationKind, RuleKind,
        Snapshot, SoftRule, Student,
    },
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Offline,
    Ai,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Ai => "ai",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub id: Option<i64>,
    pub name: String,
    pub confirmed: bool,
    #[serde(default)]
    pub archived: bool,
    pub revision: u32,
    pub seed: u32,
    #[serde(default)]
    pub source: Source,
    pub snapshot: Snapshot,
    pub assignments: Vec<Assignment>,
    pub ratings: Vec<Rating>,
}

#[derive(Serialize)]
pub struct PlanEntry {
    pub id: i64,
    pub name: String,
    pub classroom_id: Option<i64>,
    pub classroom_name: Option<String>,
    pub confirmed: bool,
    pub archived: bool,
    pub source: Source,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationContext {
    pub base_plan_id: i64,
    pub base_plan_revision: u32,
    pub base_plan_name: String,
    pub reference_plan_ids: Vec<i64>,
    pub reference_plan_names: Vec<String>,
    #[serde(flatten)]
    pub reference: seating::RotationReference,
}

#[derive(Serialize)]
pub struct RotationDraft {
    pub plan: Plan,
    pub context: RotationContext,
    pub report: seating::RotationReport,
    pub skipped_locks: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ExpectedActivePlan {
    pub id: i64,
    pub revision: u32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Adjustment {
    Move { from: i64, to: i64 },
    Lock { position: i64 },
    BatchLock { positions: Vec<i64>, locked: bool },
    Place { student_id: i64, position: i64 },
    Clear { position: i64 },
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(crate) fn is_poor_vision(value: &str) -> bool {
    matches!(
        value.trim(),
        "1" | "2" | "3" | "轻度" | "中度" | "重度" | "较差" | "差" | "视力较差" | "近视" | "视力障碍"
    )
}

pub(crate) fn is_discipline_attention(value: &str) -> bool {
    matches!(
        value.trim(),
        "1" | "2" | "关注" | "需关注" | "需要关注" | "重点关注" | "较差" | "差"
    )
}

pub fn snapshot(
    db: &Connection,
    class_id: i64,
    classroom_id: i64,
    exam_id: Option<i64>,
) -> Result<Snapshot, String> {
    let class_name = db
        .query_row(
            "SELECT name FROM seat_class WHERE id=? AND active=1",
            [class_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(error)?
        .ok_or("请选择在用班级")?;
    let (classroom_name, rows, columns, podium): (String,u16,u16,String) = db.query_row(
        "SELECT name,rows,columns,podium FROM seat_classroom WHERE id=? AND class_id=? AND active=1",
        params![classroom_id,class_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
        .optional().map_err(error)?.ok_or("请选择该班级的在用教室")?;
    let exam: Option<(String, bool)> = match exam_id {
        Some(id) => Some(
            db.query_row(
                "SELECT name,rank_grading FROM seat_exam WHERE id=? AND class_id=?",
                params![id, class_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(error)?
            .ok_or("考试不属于当前班级")?,
        ),
        None => None,
    };
    let use_score_levels = exam.as_ref().is_none_or(|(_, rank_grading)| *rank_grading);
    let ranks: std::collections::HashMap<_, _> = match exam_id.filter(|_| !use_score_levels) {
        Some(id) => scores::score_rows(db, id)?
            .into_iter()
            .filter(|s| s.active)
            .filter_map(|s| Some((s.student_id, u32::try_from(s.total_rank?).ok()?)))
            .collect(),
        None => Default::default(),
    };
    let records = database::list(db, "students", Some(class_id))?;
    let mut students = Vec::new();
    let mut unknown_vision = 0;
    let mut unknown_discipline = 0;
    for record in records.iter().filter(|s| s["active"] == 1) {
        let id = record["id"].as_i64().ok_or("学生编号无效")?;
        let vision = record["eyesight"].as_str().unwrap_or("").trim();
        let discipline = record["discipline"].as_str().unwrap_or("").trim();
        let poor_vision = is_poor_vision(vision);
        let discipline_attention = is_discipline_attention(discipline);
        if !poor_vision && !matches!(vision, "0" | "正常" | "良好" | "好") {
            unknown_vision += 1;
        }
        if !discipline_attention && !matches!(discipline, "0" | "正常" | "良好" | "好") {
            unknown_discipline += 1;
        }
        students.push(Student {
            id,
            number: record["student_no"].as_str().unwrap_or("").into(),
            name: record["name"].as_str().unwrap_or("").into(),
            gender: match record["gender"].as_str() {
                Some("男") => Some(true),
                Some("女") => Some(false),
                _ => None,
            },
            height_tenths: record["height"]
                .as_f64()
                .and_then(|n| ((0.1..=1000.0).contains(&n)).then_some((n * 10.0).round() as u32)),
            poor_vision,
            discipline_attention,
            score_rank: ranks.get(&id).copied(),
            score_level: match record["score_level"].as_str() {
                Some("A") => Some(0), Some("B") => Some(1), Some("C") => Some(2),
                Some("D") => Some(3), Some("E") => Some(4), _ => None,
            },
        });
    }
    students.sort_by_key(|s| s.id);
    let mut stmt = db.prepare("SELECT id,row_number,column_number,kind,desk_group FROM seat_position WHERE classroom_id=? AND class_id=? AND active=1 AND row_number BETWEEN 1 AND ? AND column_number BETWEEN 1 AND ? ORDER BY row_number,column_number").map_err(error)?;
    let mut positions: Vec<Position> = stmt
        .query_map(params![classroom_id, class_id, rows, columns], |r| {
            let kind = match r.get::<_, String>(3)?.as_str() {
                "seat" => CellKind::Seat,
                "aisle" => CellKind::Aisle,
                _ => CellKind::Unavailable,
            };
            Ok(Position {
                id: r.get(0)?,
                row: r.get(1)?,
                column: r.get(2)?,
                kind,
                desk: r.get(4)?,
            })
        })
        .map_err(error)?
        .collect::<Result<_, _>>()
        .map_err(error)?;
    let mut used_groups: std::collections::HashSet<_> = positions.iter().filter(|p| !p.desk.is_empty())
        .map(|p| p.desk.clone()).collect();
    let mut pending: Option<usize> = None;
    for index in 0..positions.len() {
        let seat = &positions[index];
        if seat.kind != CellKind::Seat || !seat.desk.is_empty() {
            pending = None;
            continue;
        }
        if let Some(first) = pending.filter(|&i| positions[i].row == seat.row && positions[i].column + 1 == seat.column) {
            let mut group = format!("自动同桌 {}-{}", seat.row, positions[first].column);
            while !used_groups.insert(group.clone()) { group.push('_'); }
            positions[first].desk = group.clone();
            positions[index].desk = group;
            pending = None;
        } else {
            pending = Some(index);
        }
    }
    let mut warnings = Vec::new();
    let mut front_rules = Vec::new();
    let mut soft_rules = Vec::new();
    let mut relations = Vec::new();
    for rule in database::list(db, "rules", Some(class_id))?
        .iter()
        .filter(|r| r["active"] == 1 && r["enabled"] == 1)
    {
        let name = rule["name"].as_str().unwrap_or("未命名规则").to_string();
        let config = serde_json::from_str::<Value>(rule["config"].as_str().unwrap_or(""))
            .unwrap_or(Value::Null);
        let kind = config["type"].as_str().unwrap_or("");
        match (rule["kind"].as_str(), kind) {
            (Some("HARD"), "FRONT_ROW") => {
                let ids = database::rule_students(&config);
                let rows = config["max_row"].as_u64().filter(|n| (1..=50).contains(n));
                match (ids, rows) {
                    (Some(ids), Some(rows)) => for student in ids.into_iter().filter(|id| students.iter().any(|item| item.id == *id)) {
                        front_rules.push(FrontRule { name: name.clone(), student, rows: rows as u16 });
                    },
                    _ => return Err(format!("硬规则「{name}」的学生或前排范围无效")),
                }
            }
            (Some("HARD"), "NOT_DESKMATE" | "NOT_ADJACENT") | (Some("SOFT"), "PREFER_DESKMATE") => {
                let ids = database::rule_students(&config).filter(|ids| ids.len() >= 2)
                    .ok_or_else(|| format!("规则「{name}」至少需要两名学生"))?;
                let ids: Vec<_> = ids.into_iter().filter(|id| students.iter().any(|item| item.id == *id)).collect();
                let relation_kind = match kind {
                    "NOT_DESKMATE" => RelationKind::NotDeskmate,
                    "NOT_ADJACENT" => RelationKind::NotAdjacent,
                    _ => RelationKind::PreferDeskmate,
                };
                let weight = rule["weight"].as_u64().unwrap_or(100) as u32;
                for (index, &first) in ids.iter().enumerate() {
                    for &second in &ids[index + 1..] {
                        relations.push(Relation { first, second, kind: relation_kind, weight });
                    }
                }
            }
            (Some("HARD"), _) => {
                return Err(format!(
                    "无法执行启用的硬规则「{name}」，请检查或停用该规则"
                ))
            }
            _ => {
                let (rule_kind, missing) = match kind {
                    "VISION_FRONT" => (RuleKind::Vision, unknown_vision),
                    "HEIGHT_BACK" => (
                        RuleKind::Height,
                        students
                            .iter()
                            .filter(|s| s.height_tenths.is_none())
                            .count(),
                    ),
                    "GENDER_BALANCE" => (
                        RuleKind::Gender,
                        students.iter().filter(|s| s.gender.is_none()).count(),
                    ),
                    "SCORE_BALANCE" => (
                        RuleKind::Score,
                        students.iter().filter(|s| if use_score_levels { s.score_level.is_none() } else { s.score_rank.is_none() }).count(),
                    ),
                    "DISCIPLINE_SCATTER" => (RuleKind::Discipline, unknown_discipline),
                    _ => {
                        warnings.push(format!("软规则「{name}」无法识别，未参与评分"));
                        continue;
                    }
                };
                let weight = rule["weight"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&w| w <= 1000);
                let Some(weight) = weight else {
                    warnings.push(format!("软规则「{name}」权重无效，未参与评分"));
                    continue;
                };
                if kind == "SCORE_BALANCE" && missing == students.len() {
                    warnings.push(format!("缺少成绩等级，请先在考试与成绩中同步等级。软规则「{name}」未参与评分"));
                    continue;
                }
                if missing > 0 {
                    warnings.push(format!(
                        "「{name}」有 {missing} 名学生缺少可识别数据，该项对这些学生不计分"
                    ));
                }
                soft_rules.push(SoftRule {
                    name,
                    kind: rule_kind,
                    weight,
                });
            }
        }
    }
    for relation in database::list(db, "relations", Some(class_id))?
        .iter()
        .filter(|r| r["active"] == 1)
    {
        let first = relation["student_id"].as_i64().ok_or("学生关系数据无效")?;
        let second = relation["other_student_id"]
            .as_i64()
            .ok_or("学生关系数据无效")?;
        if !students.iter().any(|s| s.id == first) || !students.iter().any(|s| s.id == second) {
            continue;
        }
        let kind = match relation["kind"].as_str() {
            Some("NOT_DESKMATE") => RelationKind::NotDeskmate,
            Some("NOT_ADJACENT") => RelationKind::NotAdjacent,
            Some("PREFER_DESKMATE") => RelationKind::PreferDeskmate,
            _ => return Err("存在不支持的启用学生关系".into()),
        };
        relations.push(Relation {
            first,
            second,
            kind,
            weight: 100,
        });
    }
    Ok(Snapshot {
        snapshot_version: 1,
        engine_version: seating::ENGINE_VERSION,
        class_id,
        class_name,
        classroom_id,
        classroom_name,
        exam_id,
        exam_name: exam.map(|(name, _)| name),
        rows,
        columns,
        podium_front: podium == "front",
        podium_side: match podium.as_str() { "left" => Some(PodiumSide::Left), "right" => Some(PodiumSide::Right), _ => None },
        use_score_levels,
        students,
        positions,
        front_rules,
        soft_rules,
        relations,
        warnings,
    })
}

pub fn generate(snapshot: Snapshot, seed: u32) -> Result<Plan, String> {
    regenerate(new_draft(snapshot, seed), seed)
}

pub fn new_draft(snapshot: Snapshot, seed: u32) -> Plan {
    Plan {
        id: None,
        name: "排座方案".into(),
        confirmed: false,
        archived: false,
        revision: 0,
        seed,
        source: Source::Offline,
        snapshot,
        assignments: Vec::new(),
        ratings: Vec::new(),
    }
}

pub fn regenerate(mut plan: Plan, seed: u32) -> Result<Plan, String> {
    if plan.confirmed {
        return Err("请先复制为草稿".into());
    }
    let (assignments, ratings) = seating::generate(&plan.snapshot, &plan.assignments, seed)?;
    plan.assignments = assignments;
    plan.ratings = ratings;
    plan.seed = seed;
    plan.source = Source::Offline;
    Ok(plan)
}

pub fn prepare_rotation(
    db: &Connection,
    base_plan_id: i64,
    history_plan_ids: Vec<i64>,
    exam_id: Option<i64>,
    keep_locks: bool,
    seed: u32,
) -> Result<(Plan, RotationContext, Vec<String>), String> {
    let base = read(db, base_plan_id)?;
    if !base.confirmed || base.archived {
        return Err("请基于当前已启用的方案生成轮换草稿".into());
    }
    let class_id = base.snapshot.class_id;
    let classroom_id = base.snapshot.classroom_id;
    let reference_ids: BTreeSet<_> = history_plan_ids.into_iter().chain([base_plan_id]).collect();
    let mut reference_plan_names = Vec::with_capacity(reference_ids.len());
    let mut counts = BTreeMap::<_, u32>::new();
    for &id in &reference_ids {
        let extra;
        let reference = if id == base_plan_id {
            &base
        } else {
            extra = read(db, id)?;
            &extra
        };
        if !reference.confirmed || reference.snapshot.class_id != class_id || reference.snapshot.classroom_id != classroom_id {
            return Err("轮换参考方案须为同班、同教室的已确认方案".into());
        }
        reference_plan_names.push(reference.name.clone());
        for pair in seating::deskmate_pairs(&reference.snapshot, &reference.assignments) {
            *counts.entry(pair).or_default() += 1;
        }
    }
    let back_depths = seating::back_row_depths(&base.snapshot);
    let back_positions: HashSet<_> = base.snapshot.positions.iter().filter(|position| {
        position.kind == CellKind::Seat && back_depths.contains(&base.snapshot.depth(position))
    }).map(|position| position.id).collect();
    let previous_back_student_ids: BTreeSet<_> = base.assignments.iter()
        .filter(|item| back_positions.contains(&item.position_id)).map(|item| item.student_id).collect();
    let mut plan = new_draft(snapshot(db, class_id, classroom_id, exam_id)?, seed);
    let suffix = " · 轮换草稿";
    let prefix: String = base.name.chars().take(100 - suffix.chars().count()).collect();
    plan.name = format!("{prefix}{suffix}");
    let mut skipped_locks = Vec::new();
    if keep_locks {
        let students: HashSet<_> = plan.snapshot.students.iter().map(|student| student.id).collect();
        let old_names: HashMap<_, _> = base.snapshot.students.iter()
            .map(|student| (student.id, student.name.as_str())).collect();
        let seats: HashSet<_> = plan.snapshot.positions.iter().filter(|p| p.kind == CellKind::Seat).map(|p| p.id).collect();
        for item in base.assignments.iter().filter(|item| item.locked) {
            let name = old_names.get(&item.student_id).map_or_else(|| item.student_id.to_string(), |name| (*name).to_owned());
            if !students.contains(&item.student_id) {
                skipped_locks.push(format!("已跳过「{name}」的锁座：学生不在当前名单中"));
            } else if !seats.contains(&item.position_id) {
                skipped_locks.push(format!("已跳过「{name}」的锁座：原座位不可用"));
            } else {
                plan.assignments.push(*item);
            }
        }
    }
    let context = RotationContext {
        base_plan_id,
        base_plan_revision: base.revision,
        base_plan_name: base.name,
        reference_plan_ids: reference_ids.into_iter().collect(),
        reference_plan_names,
        reference: seating::RotationReference {
            previous_assignments: base.assignments,
            previous_back_student_ids: previous_back_student_ids.into_iter().collect(),
            deskmate_history: counts.into_iter().map(|((first, second), count)| seating::DeskmateHistory {
                first, second, count,
            }).collect(),
        },
    };
    Ok((plan, context, skipped_locks))
}

pub fn regenerate_rotation(
    mut plan: Plan,
    context: RotationContext,
    skipped_locks: Vec<String>,
    seed: u32,
) -> Result<RotationDraft, String> {
    if plan.confirmed {
        return Err("请先复制为草稿".into());
    }
    let (assignments, ratings, report) =
        seating::generate_rotation(&plan.snapshot, &plan.assignments, &context.reference, seed)?;
    plan.assignments = assignments;
    plan.ratings = ratings;
    plan.seed = seed;
    plan.source = Source::Offline;
    Ok(RotationDraft { plan, context, report, skipped_locks })
}

pub fn adjust(plan: Plan, action: Adjustment) -> Result<Plan, String> {
    adjust_with_state(plan, action, false)
}

pub fn adjust_with_state(mut plan: Plan, action: Adjustment, editing_active: bool) -> Result<Plan, String> {
    if plan.confirmed && (!editing_active || plan.archived) {
        return Err("请先复制为草稿".into());
    }
    match action {
        Adjustment::Move { from, to } if from != to => {
            let source = plan
                .assignments
                .iter()
                .position(|a| a.position_id == from)
                .ok_or("原座位没有学生")?;
            let target = plan.assignments.iter().position(|a| a.position_id == to);
            if plan.assignments[source].locked || target.is_some_and(|i| plan.assignments[i].locked)
            {
                return Err("请先解除相关座位的锁定".into());
            }
            plan.assignments[source].position_id = to;
            if let Some(index) = target {
                plan.assignments[index].position_id = from;
            }
        }
        Adjustment::Move { .. } => {}
        Adjustment::Lock { position } => {
            let assignment = plan
                .assignments
                .iter_mut()
                .find(|a| a.position_id == position)
                .ok_or("只能锁定已分配学生的座位")?;
            assignment.locked = !assignment.locked;
        }
        Adjustment::BatchLock { positions, locked } => {
            let positions: std::collections::HashSet<_> = positions.into_iter().collect();
            for assignment in plan.assignments.iter_mut().filter(|a| positions.contains(&a.position_id)) {
                assignment.locked = locked;
            }
        }
        Adjustment::Place { student_id, position } => {
            if plan.assignments.iter().any(|a| a.student_id == student_id || a.position_id == position) {
                return Err("学生已入座或目标座位已占用".into());
            }
            plan.assignments.push(Assignment { student_id, position_id: position, locked: false });
        }
        Adjustment::Clear { position } => {
            if plan.assignments.iter().any(|a| a.position_id == position && a.locked) { return Err("请先解除座位锁定".into()); }
            plan.assignments.retain(|a| a.position_id != position);
        }
    }
    plan.ratings = seating::validate_placements(&plan.snapshot, &plan.assignments, false)?;
    Ok(plan)
}

pub fn entries(db: &Connection, class_id: i64) -> Result<Vec<PlanEntry>, String> {
    let mut stmt = db
        .prepare("SELECT id,name,status,archived,source,updated_at,
            json_extract(snapshot, '$.classroom_id'), json_extract(snapshot, '$.classroom_name')
            FROM seat_plan WHERE class_id=? ORDER BY id DESC")
        .map_err(error)?;
    let rows = stmt
        .query_map([class_id], |r| {
            let source: String = r.get(4)?;
            Ok(PlanEntry {
                id: r.get(0)?,
                name: r.get(1)?,
                confirmed: r.get::<_, String>(2)? == "confirmed",
                archived: r.get(3)?,
                source: if source == "ai" {
                    Source::Ai
                } else {
                    Source::Offline
                },
                updated_at: r.get(5)?,
                classroom_id: r.get(6)?,
                classroom_name: r.get(7)?,
            })
        })
        .map_err(error)?;
    rows.collect::<Result<_, _>>().map_err(error)
}

pub fn read(db: &Connection, id: i64) -> Result<Plan, String> {
    let (name, status, revision, seed, stored, source, archived): (String, String, u32, u32, String, String, bool) =
        db.query_row(
            "SELECT name,status,revision,seed,snapshot,source,archived FROM seat_plan WHERE id=?",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(error)?
        .ok_or("方案不存在")?;
    let snapshot = serde_json::from_str(&stored).map_err(error)?;
    let mut stmt = db.prepare("SELECT student_id,position_id,locked FROM seat_assignment WHERE plan_id=? ORDER BY student_id").map_err(error)?;
    let assignments = stmt
        .query_map([id], |r| {
            Ok(Assignment {
                student_id: r.get(0)?,
                position_id: r.get(1)?,
                locked: r.get(2)?,
            })
        })
        .map_err(error)?
        .collect::<Result<_, _>>()
        .map_err(error)?;
    let mut stmt = db
        .prepare(
            "SELECT label,score,maximum FROM seat_plan_score WHERE plan_id=? ORDER BY rule_order",
        )
        .map_err(error)?;
    let ratings = stmt
        .query_map([id], |r| {
            Ok(Rating {
                label: r.get(0)?,
                score: r.get(1)?,
                maximum: r.get(2)?,
            })
        })
        .map_err(error)?
        .collect::<Result<_, _>>()
        .map_err(error)?;
    Ok(Plan {
        id: Some(id),
        name,
        confirmed: status == "confirmed",
        archived,
        revision,
        seed,
        source: if source == "ai" {
            Source::Ai
        } else {
            Source::Offline
        },
        snapshot,
        assignments,
        ratings,
    })
}

pub fn save(db: &mut Connection, plan: Plan, confirm: bool) -> Result<Plan, String> {
    persist(db, plan, confirm, false, None)
}

pub fn confirm_rotation(db: &mut Connection, plan: Plan, expected_active: ExpectedActivePlan) -> Result<Plan, String> {
    persist(db, plan, true, false, Some(expected_active))
}

pub fn save_active(db: &mut Connection, plan: Plan) -> Result<Plan, String> {
    persist(db, plan, true, true, None)
}

fn persist(
    db: &mut Connection,
    mut plan: Plan,
    confirm: bool,
    editing_active: bool,
    expected_active: Option<ExpectedActivePlan>,
) -> Result<Plan, String> {
    if editing_active && (plan.id.is_none() || !plan.confirmed || plan.archived) {
        return Err("请打开当前启用的方案后修改".into());
    }
    if plan.confirmed && !editing_active {
        return Err("请先复制为草稿".into());
    }
    plan.name = plan.name.trim().to_string();
    if !(1..=100).contains(&plan.name.chars().count()) {
        return Err("方案名称须为 1 至 100 个字符".into());
    }
    if confirm && plan.assignments.is_empty() { return Err("方案没有座位分配，不能确认".into()); }
    plan.ratings = seating::validate_placements(&plan.snapshot, &plan.assignments, false)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    if let Some(expected) = expected_active {
        let active = tx.query_row(
            "SELECT id,revision,count(*) OVER () FROM seat_plan
             WHERE class_id=? AND status='confirmed' AND archived=0 LIMIT 1",
            [plan.snapshot.class_id],
            |row| Ok((ExpectedActivePlan { id: row.get(0)?, revision: row.get(1)? }, row.get::<_, i64>(2)?)),
        ).optional().map_err(error)?;
        if active != Some((expected, 1)) {
            return Err("当前启用方案已变更，请重新生成轮换草稿后再确认启用".into());
        }
        let current = snapshot(&tx, plan.snapshot.class_id, plan.snapshot.classroom_id, plan.snapshot.exam_id);
        if current.as_ref().ok() != Some(&plan.snapshot) {
            return Err("排座资料已变化，请重新生成轮换草稿".into());
        }
    }
    let status = if confirm { "confirmed" } else { "draft" };
    let id = if let Some(id) = plan.id {
        let old = read(&tx, id)?;
        if old.confirmed != editing_active || old.archived || old.revision != plan.revision || old.snapshot != plan.snapshot {
            return Err("方案已确认或已被其他操作修改，请重新打开".into());
        }
        tx.execute("UPDATE seat_plan SET name=?,status=?,revision=revision+1,seed=?,source=?,updated_at=CURRENT_TIMESTAMP WHERE id=?",
            params![plan.name,status,plan.seed,plan.source.as_str(),id]).map_err(error)?;
        tx.execute("DELETE FROM seat_assignment WHERE plan_id=?", [id])
            .map_err(error)?;
        tx.execute("DELETE FROM seat_plan_score WHERE plan_id=?", [id])
            .map_err(error)?;
        id
    } else if expected_active.is_some() {
        insert(&tx, &plan, status)?
    } else {
        let current = snapshot(
            &tx,
            plan.snapshot.class_id,
            plan.snapshot.classroom_id,
            plan.snapshot.exam_id,
        )?;
        if current != plan.snapshot {
            return Err("排座资料已变化，请重新生成方案".into());
        }
        insert(&tx, &plan, status)?
    };
    write_items(&tx, id, &plan)?;
    if confirm && !editing_active {
        activate(&tx, plan.snapshot.class_id, id)?;
    }
    let stored = read(&tx, id)?;
    tx.commit().map_err(error)?;
    Ok(stored)
}

fn activate(db: &Connection, class_id: i64, id: i64) -> Result<(), String> {
    db.execute("UPDATE seat_plan SET archived=(id<>?2) WHERE class_id=?1 AND status='confirmed' AND (archived<>(id<>?2))",
        params![class_id, id]).map_err(error)?;
    Ok(())
}

pub fn activate_archived(db: &mut Connection, id: i64) -> Result<Plan, String> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
    let plan = read(&tx, id)?;
    if !plan.confirmed || plan.assignments.is_empty() { return Err("只有已确认且有座位分配的方案可以启用".into()); }
    activate(&tx, plan.snapshot.class_id, id)?;
    let stored = read(&tx, id)?;
    tx.commit().map_err(error)?;
    Ok(stored)
}

fn insert(db: &Connection, plan: &Plan, status: &str) -> Result<i64, String> {
    db.execute(
        "INSERT INTO seat_plan(class_id,name,status,revision,snapshot,seed,source) VALUES(?,?,?,1,?,?,?)",
        params![
            plan.snapshot.class_id,
            plan.name,
            status,
            serde_json::to_string(&plan.snapshot).map_err(error)?,
            plan.seed,
            plan.source.as_str()
        ],
    )
    .map_err(error)?;
    Ok(db.last_insert_rowid())
}

fn write_items(db: &Connection, id: i64, plan: &Plan) -> Result<(), String> {
    let mut stmt = db
        .prepare(
            "INSERT INTO seat_assignment(plan_id,student_id,position_id,locked) VALUES(?,?,?,?)",
        )
        .map_err(error)?;
    for a in &plan.assignments {
        stmt.execute(params![id, a.student_id, a.position_id, a.locked])
            .map_err(error)?;
    }
    let mut stmt = db
        .prepare(
            "INSERT INTO seat_plan_score(plan_id,rule_order,label,score,maximum) VALUES(?,?,?,?,?)",
        )
        .map_err(error)?;
    for (index, r) in plan.ratings.iter().enumerate() {
        stmt.execute(params![id, index as i64, r.label, r.score, r.maximum])
            .map_err(error)?;
    }
    Ok(())
}

pub fn copy(db: &mut Connection, id: i64) -> Result<Plan, String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let mut plan = read(&tx, id)?;
    seating::validate_placements(&plan.snapshot, &plan.assignments, false)?;
    plan.name = format!("{}（副本）", plan.name.chars().take(96).collect::<String>());
    let id = insert(&tx, &plan, "draft")?;
    write_items(&tx, id, &plan)?;
    let stored = read(&tx, id)?;
    tx.commit().map_err(error)?;
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        database::initialize(&mut db).unwrap();
        db.execute_batch(r#"INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES(1,'快照班','','','');
            INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(1,1,'测试教室',2,3,'back');
            INSERT INTO seat_student(id,class_id,student_no,name,eyesight) VALUES(1,1,'TEST-001','测试甲','近视'),(2,1,'TEST-002','测试乙','正常');
            INSERT INTO seat_position(id,class_id,classroom_id,row_number,column_number,kind,desk_group)
              VALUES(1,1,1,1,1,'seat','一组'),(2,1,1,1,2,'aisle',''),(3,1,1,1,3,'seat',''),
                    (4,1,1,2,1,'seat','一组'),(5,1,1,2,2,'seat',''),(6,1,1,2,3,'seat','');
            INSERT INTO seat_rule(class_id,name,kind,weight,config) VALUES
              (1,'前排优先','HARD',1,'{"type":"FRONT_ROW","student_id":1,"max_row":1}'),
              (1,'视力规则','SOFT',2,'{"type":"VISION_FRONT"}');
            INSERT INTO seat_student_relation(class_id,student_id,other_student_id,kind) VALUES(1,1,2,'NOT_ADJACENT');"#).unwrap();
        db
    }

    #[test]
    fn rotation_history_is_scoped_deduplicated_and_measured_on_each_snapshot() {
        let mut db = fixture();
        db.execute_batch("UPDATE seat_rule SET active=0;
            UPDATE seat_student_relation SET active=0;
            INSERT INTO seat_student(id,class_id,student_no,name) VALUES(3,1,'TEST-003','测试丙');
            UPDATE seat_position SET desk_group='旧组' WHERE id IN (1,4,5)").unwrap();
        let with_deskmates = |db: &Connection, name: &str| {
            let mut plan = new_draft(snapshot(db, 1, 1, None).unwrap(), 2);
            plan.name = name.into();
            plan.assignments = [1, 4, 5].into_iter().enumerate().map(|(i, position_id)| Assignment {
                student_id: i as i64 + 1, position_id, locked: false,
            }).collect();
            plan
        };
        let prior = with_deskmates(&db, "历史");
        let prior = save(&mut db, prior, true).unwrap();
        let prior_id = prior.id.unwrap();
        db.execute_batch("UPDATE seat_position SET desk_group='新组' WHERE id IN (1,4,5)").unwrap();
        let base = with_deskmates(&db, "当前");
        let base = save(&mut db, base, true).unwrap();
        let base_id = base.id.unwrap();
        let draft = copy(&mut db, base_id).unwrap();
        let mut other_room = base.clone();
        other_room.snapshot.classroom_id = 2;
        other_room.snapshot.classroom_name = "其他教室".into();
        let other_room = insert(&db, &other_room, "confirmed").unwrap();
        db.execute("UPDATE seat_plan SET archived=1 WHERE id=?", [other_room]).unwrap();
        let mut other_class = base;
        other_class.snapshot.class_id = 2;
        let other_class = insert(&db, &other_class, "confirmed").unwrap();

        let mixed = prepare_rotation(&db, base_id, vec![base_id, prior_id, prior_id], None, false, 5).unwrap();
        let reordered = prepare_rotation(&db, base_id, vec![prior_id, base_id], None, false, 5).unwrap();
        assert_eq!(mixed.1, reordered.1);
        assert_eq!(mixed.1.reference_plan_ids, [prior_id, base_id]);
        assert_eq!(mixed.1.reference_plan_names, ["历史", "当前"]);
        assert_eq!(mixed.1.reference.deskmate_history, vec![
            seating::DeskmateHistory { first: 1, second: 2, count: 2 },
            seating::DeskmateHistory { first: 1, second: 3, count: 2 },
            seating::DeskmateHistory { first: 2, second: 3, count: 2 },
        ]);
        let result = regenerate_rotation(mixed.0, mixed.1, mixed.2, 5).unwrap();
        let repeated = regenerate_rotation(reordered.0, reordered.1, reordered.2, 5).unwrap();
        assert_eq!(result.plan.assignments, repeated.plan.assignments);
        assert_eq!(result.report, repeated.report);
        for id in [other_room, other_class, draft.id.unwrap()] {
            assert_eq!(prepare_rotation(&db, base_id, vec![id], None, false, 5).unwrap_err(),
                "轮换参考方案须为同班、同教室的已确认方案");
        }
        assert_eq!(prepare_rotation(&db, prior_id, vec![], None, false, 5).unwrap_err(),
            "请基于当前已启用的方案生成轮换草稿");
        let listed = entries(&db, 1).unwrap();
        let item = listed.iter().find(|item| item.id == base_id).unwrap();
        assert_eq!((item.classroom_id, item.classroom_name.as_deref()), (Some(1), Some("测试教室")));
        assert!(listed.iter().any(|item| item.id == prior_id && item.archived));
        db.execute(
            "INSERT INTO seat_plan(class_id,name,status,revision,snapshot,seed,source) VALUES(1,'异常快照','draft',1,'{}',1,'offline')",
            [],
        ).unwrap();
        let with_legacy = entries(&db, 1).unwrap();
        assert!(with_legacy.iter().any(|entry| entry.name == "异常快照" && entry.classroom_id.is_none() && entry.classroom_name.is_none()));
    }

    #[test]
    fn rotation_skips_only_obsolete_locks_and_reports_valid_lock_conflicts() {
        let mut db = fixture();
        let mut base = new_draft(snapshot(&db, 1, 1, None).unwrap(), 1);
        base.assignments = vec![
            Assignment { student_id: 1, position_id: 4, locked: true },
            Assignment { student_id: 2, position_id: 6, locked: true },
        ];
        let base_id = save(&mut db, base, true).unwrap().id.unwrap();
        db.execute("UPDATE seat_classroom SET podium='front'", []).unwrap();
        let input = prepare_rotation(&db, base_id, vec![], None, true, 5).unwrap();
        assert!(input.2.is_empty());
        assert!(regenerate_rotation(input.0, input.1, input.2, 5).err().unwrap().starts_with("锁座冲突："));
        db.execute_batch("UPDATE seat_position SET kind='unavailable' WHERE id=4;
            UPDATE seat_student SET active=0 WHERE id=2").unwrap();
        let (plan, context, skipped) = prepare_rotation(&db, base_id, vec![], None, true, 5).unwrap();
        assert!(plan.assignments.is_empty());
        assert_eq!(skipped, [
            "已跳过「测试甲」的锁座：原座位不可用",
            "已跳过「测试乙」的锁座：学生不在当前名单中",
        ]);
        let result = regenerate_rotation(plan, context, skipped, 5).unwrap();
        assert_eq!(serde_json::to_value(result.report).unwrap()["comparison_status"], "not_comparable");
        assert_eq!(result.skipped_locks.len(), 2);
    }

    #[test]
    fn rotation_confirmation_guards_base_revision_replacement_and_saved_draft_data() {
        let mut db = fixture();
        let base = generate(snapshot(&db, 1, 1, None).unwrap(), 1).unwrap();
        let base = save(&mut db, base, true).unwrap();
        let base_id = base.id.unwrap();
        let rotation = |db: &Connection| {
            let (plan, context, skipped) = prepare_rotation(db, base_id, vec![], None, true, 4).unwrap();
            let expected = ExpectedActivePlan { id: context.base_plan_id, revision: context.base_plan_revision };
            (regenerate_rotation(plan, context, skipped, 4).unwrap().plan, expected)
        };
        let (plan, expected) = rotation(&db);
        let saved_draft = save(&mut db, plan, false).unwrap();
        let mut updated = base;
        updated.name = "教师在原地调整".into();
        save_active(&mut db, updated).unwrap();
        let stale_base = "当前启用方案已变更，请重新生成轮换草稿后再确认启用";
        assert_eq!(confirm_rotation(&mut db, saved_draft.clone(), expected).unwrap_err(), stale_base);
        assert!(!read(&db, base_id).unwrap().archived);

        let (plan, expected) = rotation(&db);
        let saved = save(&mut db, plan.clone(), false).unwrap();
        db.execute("UPDATE seat_student SET name='新名称' WHERE id=1", []).unwrap();
        let stale_data = "排座资料已变化，请重新生成轮换草稿";
        assert_eq!(confirm_rotation(&mut db, saved.clone(), expected).unwrap_err(), stale_data);
        assert_eq!(confirm_rotation(&mut db, plan, expected).unwrap_err(), stale_data);
        assert!(!read(&db, base_id).unwrap().archived);
        assert!(!read(&db, saved.id.unwrap()).unwrap().confirmed);

        let (plan, expected) = rotation(&db);
        let replacement = generate(snapshot(&db, 1, 1, None).unwrap(), 3).unwrap();
        let duplicate_id = insert(&db, &replacement, "confirmed").unwrap();
        assert_eq!(confirm_rotation(&mut db, plan.clone(), expected).unwrap_err(), stale_base);
        assert!(!read(&db, duplicate_id).unwrap().archived);
        let replacement_id = save(&mut db, replacement, true).unwrap().id.unwrap();
        assert_eq!(confirm_rotation(&mut db, plan, expected).unwrap_err(), stale_base);
        assert!(!read(&db, replacement_id).unwrap().archived);

        let (plan, context, skipped) = prepare_rotation(&db, replacement_id, vec![], None, true, 4).unwrap();
        let expected = ExpectedActivePlan { id: context.base_plan_id, revision: context.base_plan_revision };
        let new_plan = regenerate_rotation(plan, context, skipped, 4).unwrap().plan;
        let activated = confirm_rotation(&mut db, new_plan, expected).unwrap();
        assert!(activated.confirmed && !activated.archived);
        assert!(read(&db, replacement_id).unwrap().archived);
    }

    #[test]
    fn automatic_desks_restart_at_aisles_gaps_rows_and_custom_groups() {
        let db = fixture();
        db.execute_batch("UPDATE seat_classroom SET columns=9;
            UPDATE seat_rule SET active=0;
            UPDATE seat_student_relation SET kind='NOT_DESKMATE';
            UPDATE seat_position SET desk_group='' WHERE id=1;
            INSERT INTO seat_position(id,class_id,classroom_id,row_number,column_number,kind,desk_group,active) VALUES
            (7,1,1,1,4,'seat','',1),(8,1,1,1,5,'seat','',0),(9,1,1,1,6,'seat','',1),
            (10,1,1,1,7,'seat','手工',1),(11,1,1,1,8,'seat','',1),(12,1,1,1,9,'seat','',1)").unwrap();
        let snap = snapshot(&db, 1, 1, None).unwrap();
        let group = |id| snap.positions.iter().find(|p| p.id == id).unwrap().desk.as_str();
        assert_ne!(group(3), "");
        assert_eq!(group(3), group(7));
        assert_eq!(group(1), "");
        assert_eq!(group(9), "");
        assert_eq!(group(10), "手工");
        assert_ne!(group(11), "");
        assert_eq!(group(11), group(12));
        assert_ne!(group(5), "");
        assert_eq!(group(5), group(6));
        let draft = adjust(new_draft(snap.clone(), 1), Adjustment::Place { student_id: 1, position: 3 }).unwrap();
        assert!(adjust(draft, Adjustment::Place { student_id: 2, position: 7 }).unwrap_err().contains("不能同桌"));
        for seed in 0..20 {
            let (assignments, _) = seating::generate(&snap, &[], seed).unwrap();
            let a = group(assignments[0].position_id);
            assert!(a.is_empty() || a != group(assignments[1].position_id));
        }
    }

    #[test]
    fn hard_constraints_use_podium_and_direct_neighbors() {
        let db = fixture();
        let snap = snapshot(&db, 1, 1, None).unwrap();
        let assignments = |a, b| {
            vec![
                Assignment {
                    student_id: 1,
                    position_id: a,
                    locked: false,
                },
                Assignment {
                    student_id: 2,
                    position_id: b,
                    locked: false,
                },
            ]
        };
        assert!(seating::validate(&snap, &assignments(1, 3))
            .unwrap_err()
            .contains("前 1 排"));
        assert!(seating::validate(&snap, &assignments(4, 1))
            .unwrap_err()
            .contains("不能相邻"));
        assert!(seating::validate(&snap, &assignments(4, 5))
            .unwrap_err()
            .contains("不能相邻"));
        assert!(seating::validate(&snap, &assignments(5, 1)).is_ok());
        assert!(seating::validate(&snap, &assignments(4, 6)).is_ok());
        let placed = seating::generate(&snap, &[], 17).unwrap();
        assert_eq!(placed, seating::generate(&snap, &[], 17).unwrap());
        let mut locked = placed.0;
        locked[0].locked = true;
        assert_eq!(
            seating::generate(&snap, &locked, 19).unwrap().0[0],
            locked[0]
        );
        locked[0].position_id = 1;
        assert!(seating::generate(&snap, &locked, 19)
            .unwrap_err()
            .contains("锁座冲突"));
        let mut same_desk = snap.clone();
        same_desk.relations[0].kind = RelationKind::NotDeskmate;
        assert!(seating::validate(&same_desk, &assignments(4, 1))
            .unwrap_err()
            .contains("不能同桌"));
        assert!(seating::validate(&same_desk, &assignments(4, 5)).is_ok());
        same_desk.positions.retain(|position| position.id == 4);
        assert!(seating::generate(&same_desk, &[], 17)
            .unwrap_err()
            .contains("可用座位不足"));
    }

    #[test]
    fn history_copy_and_failed_write_preserve_the_original() {
        let mut db = fixture();
        let preview = generate(snapshot(&db, 1, 1, None).unwrap(), 1).unwrap();
        let draft = save(&mut db, preview, false).unwrap();
        let id = draft.id.unwrap();
        db.execute_batch(
            "CREATE TRIGGER reject_rating BEFORE INSERT ON seat_plan_score
            BEGIN SELECT RAISE(ABORT,'test write failure'); END;",
        )
        .unwrap();
        let mut edited = read(&db, id).unwrap();
        edited.name = "第二版".into();
        assert!(save(&mut db, edited, true).is_err());
        assert_eq!(read(&db, id).unwrap().revision, 1);
        assert_eq!(read(&db, id).unwrap().assignments, draft.assignments);
        db.execute_batch("DROP TRIGGER reject_rating;").unwrap();
        let confirmed = save(&mut db, draft, true).unwrap();
        let immutable = read(&db, id).unwrap();
        assert!(save(&mut db, immutable, false).is_err());
        db.execute_batch(
            "UPDATE seat_student SET name='改名后' WHERE id=1;
            UPDATE seat_classroom SET podium='front' WHERE id=1;
            UPDATE seat_rule SET active=0;",
        )
        .unwrap();
        let copy = copy(&mut db, id).unwrap();
        assert!(!copy.confirmed);
        assert_ne!(copy.id, confirmed.id);
        assert_eq!(copy.snapshot, confirmed.snapshot);
        assert_eq!(copy.snapshot.students[0].name, "测试甲");
        let student_file = crate::plan_export::project(&copy, false);
        let json = serde_json::to_string(&student_file).unwrap();
        assert!(
            !json.contains("TEST-001") && !json.contains("ratings") && !json.contains("locked")
        );
        let teacher_file = crate::plan_export::project(&copy, true);
        let json = serde_json::to_string(&teacher_file).unwrap();
        assert!(json.contains("TEST-001") && json.contains("视力规则"));
        assert!(crate::plan_export::workbook(&student_file)
            .unwrap()
            .starts_with(b"PK"));
    }

    #[test]
    fn workbook_export_uses_the_selected_view_and_preserves_seat_labels() {
        use calamine::{Data, Reader, Xlsx};
        use std::io::Cursor;

        let db = fixture();
        for (physical, teacher_podium, student_origin, teacher_origin, podium_cell) in [
            ("front", "back", (2, 0), (2, 2), (4, 0)),
            ("back", "front", (1, 0), (3, 2), (1, 0)),
            ("left", "right", (1, 1), (2, 2), (1, 3)),
            ("right", "left", (1, 0), (2, 3), (1, 0)),
        ] {
            db.execute("UPDATE seat_classroom SET podium=?1", [physical]).unwrap();
            let mut plan = new_draft(snapshot(&db, 1, 1, None).unwrap(), 1);
            plan.assignments.push(Assignment { student_id: 1, position_id: 1, locked: true });
            for (teacher, podium, origin, label) in [
                (false, physical, student_origin, "1排 1座\n测试甲"),
                (true, teacher_podium, teacher_origin, "1排 1座\n测试甲\nTEST-001 · 锁定"),
            ] {
                let sheet = crate::plan_export::project(&plan, teacher);
                assert_eq!(sheet.podium, podium);
                let bytes = crate::plan_export::workbook(&sheet).unwrap();
                let mut file = Xlsx::new(Cursor::new(bytes)).unwrap();
                let grid = file.worksheet_range("座位表").unwrap();
                assert_eq!(grid.get_value(origin), Some(&Data::String(label.into())));
                assert_eq!(
                    grid.get_value((origin.0, if teacher { origin.1 - 1 } else { origin.1 + 1 })),
                    Some(&Data::String("过道".into()))
                );
                if teacher {
                    assert_eq!(grid.get_value(podium_cell), Some(&Data::String("讲台".into())));
                }
            }
        }
    }

    #[test]
    fn right_podium_group_rules_and_manual_plan_lifecycle() {
        let mut db = fixture();
        db.execute_batch("UPDATE seat_classroom SET podium='right';
            UPDATE seat_position SET desk_group='';
            UPDATE seat_position SET kind='seat' WHERE id=2;
            UPDATE seat_rule SET active=0;
            UPDATE seat_student_relation SET active=0;
            UPDATE seat_student SET eyesight='轻度',discipline='关注' WHERE id=1;
            INSERT INTO seat_rule(class_id,name,kind,weight,config) VALUES
            (1,'禁止同桌','HARD',100,'{\"type\":\"NOT_DESKMATE\",\"student_ids\":[1,2]}');").unwrap();
        let snapshot = snapshot(&db, 1, 1, None).unwrap();
        assert_eq!(snapshot.podium(), "right");
        assert_eq!(snapshot.depth(snapshot.positions.iter().find(|position| position.column == 3).unwrap()), 1);
        assert!(snapshot.students[0].poor_vision && snapshot.students[0].discipline_attention);
        assert!(snapshot.positions[0].desk.starts_with("自动同桌"));
        let mut draft = save(&mut db, new_draft(snapshot, 1), false).unwrap();
        let original_id = draft.id.unwrap();
        assert!(save(&mut db, draft.clone(), true).is_err());
        draft = adjust(draft, Adjustment::Place { student_id: 1, position: 1 }).unwrap();
        assert!(adjust(draft.clone(), Adjustment::Place { student_id: 2, position: 2 }).is_err());
        draft = adjust(draft, Adjustment::Place { student_id: 2, position: 3 }).unwrap();
        draft = adjust(draft, Adjustment::BatchLock { positions: vec![1, 3], locked: true }).unwrap();
        let published = save(&mut db, draft, true).unwrap();
        assert!(published.assignments.iter().all(|item| item.locked));
        let editing = adjust_with_state(published.clone(), Adjustment::Lock { position: 3 }, true).unwrap();
        let edited = save_active(&mut db, editing.clone()).unwrap();
        assert!(!edited.assignments.iter().find(|item| item.position_id == 3).unwrap().locked);
        assert!(save_active(&mut db, editing).is_err());
        let copy = copy(&mut db, original_id).unwrap();
        let current = save(&mut db, copy, true).unwrap();
        assert!(read(&db, original_id).unwrap().archived);
        assert!(!activate_archived(&mut db, original_id).unwrap().archived);
        assert!(read(&db, current.id.unwrap()).unwrap().archived);
    }
}
