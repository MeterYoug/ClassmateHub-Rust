use crate::{app_lock, localization::dialog_text, plan_export, Database};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Workbook, Worksheet};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};

type Coordinate = (i64, i64);
type Seat = (i64, i64, i64);

fn parse_arrangement_id(value: &str) -> Result<i64, &'static str> {
    value.parse().map_err(|_| "考场方案编号无效")
}

fn serialize_arrangement_id<S: serde::Serializer>(
    id: &Option<i64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    id.map(|id| id.to_string()).serialize(serializer)
}

fn deserialize_arrangement_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    Option::<String>::deserialize(deserializer)?
        .map(|id| parse_arrangement_id(&id).map_err(serde::de::Error::custom))
        .transpose()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Position {
    row: i64,
    column: i64,
    kind: String,
    disabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    id: i64,
    student_id: i64,
    class_id: i64,
    class_name: String,
    student_no: String,
    student_name: String,
    excluded: bool,
    exam_no: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    id: i64,
    room_order: i64,
    room_code: String,
    room_name: String,
    source_class_id: Option<i64>,
    source_classroom_id: Option<i64>,
    source_classroom_name: String,
    rows: i64,
    columns: i64,
    podium: String,
    positions: Vec<Position>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Assignment {
    room_id: i64,
    candidate_id: i64,
    row: i64,
    column: i64,
    locked: bool,
}

impl Assignment {
    fn seat(&self) -> Seat {
        (self.room_id, self.row, self.column)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Arrangement {
    // SQLite IDs can exceed JavaScript's safe integer range.
    #[serde(
        default,
        serialize_with = "serialize_arrangement_id",
        deserialize_with = "deserialize_arrangement_id"
    )]
    id: Option<i64>,
    name: String,
    note: String,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    revision: i64,
    strategy: String,
    fill_mode: String,
    numbering_mode: String,
    exam_no_prefix: String,
    next_exam_no: i64,
    seed: String,
    source_class_ids: Vec<i64>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default, skip_serializing)]
    issue_exam_numbers: bool,
    #[serde(default, skip_serializing)]
    unlocked_student_ids: Vec<i64>,
    candidates: Vec<Candidate>,
    rooms: Vec<Room>,
    assignments: Vec<Assignment>,
}

#[derive(Debug, Serialize)]
pub struct Conflict {
    room_id: i64,
    room_code: String,
    seat_a: String,
    seat_b: String,
    class_name: String,
    student_a: String,
    student_b: String,
    row_a: i64,
    column_a: i64,
    row_b: i64,
    column_b: i64,
}

#[derive(Debug, Serialize)]
struct NumberedSeat {
    row: i64,
    column: i64,
    seat_no: String,
}

#[derive(Debug, Serialize)]
struct RoomStats {
    room_id: i64,
    capacity: usize,
    assigned_count: usize,
    conflict_count: usize,
    seats: Vec<NumberedSeat>,
}

#[derive(Debug, Serialize)]
pub struct Evaluation {
    candidate_count: usize,
    excluded_count: usize,
    assigned_count: usize,
    capacity: usize,
    unassigned_candidate_ids: Vec<i64>,
    rooms: Vec<RoomStats>,
    conflicts: Vec<Conflict>,
}

#[derive(Debug, Serialize)]
pub struct Detail {
    #[serde(flatten)]
    arrangement: Arrangement,
    evaluation: Evaluation,
    #[serde(default)]
    db_generation: u64,
}

#[derive(Serialize)]
pub struct Summary {
    id: String,
    name: String,
    note: String,
    confirmed: bool,
    revision: i64,
    candidate_count: usize,
    excluded_count: usize,
    assigned_count: usize,
    room_count: usize,
    capacity: usize,
    conflict_count: usize,
    updated_at: String,
}

#[derive(Serialize)]
struct SourceClass {
    id: i64,
    name: String,
    students: Vec<SourceStudent>,
}

#[derive(Serialize)]
struct SourceStudent {
    id: i64,
    class_id: i64,
    class_name: String,
    student_no: String,
    name: String,
}

#[derive(Serialize)]
struct SourceRoom {
    classroom_id: i64,
    class_id: i64,
    class_name: String,
    name: String,
    rows: i64,
    columns: i64,
    podium: String,
    positions: Vec<Position>,
    seat_count: usize,
}

#[derive(Serialize)]
pub struct Sources {
    classes: Vec<SourceClass>,
    classrooms: Vec<SourceRoom>,
    #[serde(default)]
    db_generation: u64,
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

fn query<T, P: rusqlite::Params>(
    db: &Connection,
    sql: &str,
    params: P,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut statement = db.prepare(sql).map_err(error)?;
    let rows = statement.query_map(params, map).map_err(error)?;
    rows.collect::<Result<_, _>>().map_err(error)
}

fn sources(db: &Connection) -> Result<Sources, String> {
    let mut classes = query(
        db,
        "SELECT id,name FROM seat_class WHERE active=1 ORDER BY id",
        [],
        |r| {
            Ok(SourceClass {
                id: r.get(0)?,
                name: r.get(1)?,
                students: vec![],
            })
        },
    )?;
    let students = query(
        db,
        "SELECT s.id,s.class_id,c.name,s.student_no,s.name FROM seat_student s
        JOIN seat_class c ON c.id=s.class_id WHERE s.active=1 AND c.active=1
        ORDER BY s.class_id,s.sort_no,s.student_no,s.id",
        [],
        |r| {
            Ok(SourceStudent {
                id: r.get(0)?,
                class_id: r.get(1)?,
                class_name: r.get(2)?,
                student_no: r.get(3)?,
                name: r.get(4)?,
            })
        },
    )?;
    for student in students {
        let index = classes
            .binary_search_by_key(&student.class_id, |class| class.id)
            .unwrap();
        classes[index].students.push(student);
    }
    let mut classrooms = query(
        db,
        "SELECT r.id,r.class_id,c.name,r.name,r.rows,r.columns,r.podium
        FROM seat_classroom r JOIN seat_class c ON c.id=r.class_id
        WHERE r.active=1 AND c.active=1 ORDER BY r.class_id,r.id",
        [],
        |r| {
            Ok(SourceRoom {
                classroom_id: r.get(0)?,
                class_id: r.get(1)?,
                class_name: r.get(2)?,
                name: r.get(3)?,
                rows: r.get(4)?,
                columns: r.get(5)?,
                podium: r.get(6)?,
                positions: vec![],
                seat_count: 0,
            })
        },
    )?;
    let mut positions: HashMap<i64, Vec<Position>> = HashMap::new();
    for (id, position) in query(
        db,
        "SELECT p.classroom_id,p.row_number,p.column_number,p.kind
        FROM seat_position p JOIN seat_classroom r ON r.id=p.classroom_id
        JOIN seat_class c ON c.id=r.class_id
        WHERE p.active=1 AND r.active=1 AND c.active=1
          AND p.row_number BETWEEN 1 AND r.rows AND p.column_number BETWEEN 1 AND r.columns
        ORDER BY p.classroom_id,p.row_number,p.column_number",
        [],
        |r| {
            Ok((
                r.get(0)?,
                Position {
                    row: r.get(1)?,
                    column: r.get(2)?,
                    kind: r.get(3)?,
                    disabled: false,
                },
            ))
        },
    )? {
        positions.entry(id).or_default().push(position);
    }
    for room in &mut classrooms {
        room.positions = positions.remove(&room.classroom_id).unwrap_or_default();
        room.seat_count = room.positions.iter().filter(|p| p.kind == "seat").count();
    }
    Ok(Sources {
        classes,
        classrooms,
        db_generation: 0,
    })
}

fn ordered_rooms(data: &Arrangement) -> Vec<&Room> {
    let mut rooms: Vec<_> = data.rooms.iter().collect();
    rooms.sort_by_key(|room| room.room_order);
    rooms
}

fn numbered(room: &Room, mode: &str) -> Vec<Coordinate> {
    let mut seats: Vec<_> = room
        .positions
        .iter()
        .filter(|p| p.kind == "seat" && !p.disabled)
        .map(|p| (p.row, p.column))
        .collect();
    if mode == "snake_column" {
        seats.sort_unstable_by_key(|&(row, col)| (col, if col % 2 == 1 { row } else { -row }));
    } else {
        seats.sort_unstable();
    }
    seats
}

fn neighbors(row: i64, col: i64) -> [Coordinate; 4] {
    [
        (row - 1, col),
        (row + 1, col),
        (row, col - 1),
        (row, col + 1),
    ]
}

fn seat_no(index: usize) -> String {
    format!("{:02}", index + 1)
}

fn valid_code(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control)
}

fn evaluate(data: &Arrangement, require_name: bool, confirm: bool) -> Result<Evaluation, String> {
    if require_name && data.name.trim().is_empty() {
        return Err("请输入有效的考场方案名称".into());
    }
    if !matches!(data.strategy.as_str(), "spread_class" | "random")
        || !matches!(data.fill_mode.as_str(), "sequential" | "proportional")
        || !matches!(data.numbering_mode.as_str(), "snake_column" | "row_major")
        || data.next_exam_no <= 0
        || (!data.exam_no_prefix.is_empty() && !valid_code(&data.exam_no_prefix))
        || data.source_class_ids.iter().any(|id| *id <= 0)
        || data.source_class_ids.iter().collect::<HashSet<_>>().len() != data.source_class_ids.len()
    {
        return Err("考场编排参数无效".into());
    }
    let source_classes: HashSet<i64> = data.source_class_ids.iter().copied().collect();
    let (mut students, mut numbers, mut candidates) =
        (HashSet::new(), HashSet::new(), HashMap::new());
    for candidate in &data.candidates {
        if candidate.student_id <= 0
            || candidate.class_id <= 0
            || !students.insert(candidate.student_id)
            || candidates.insert(candidate.id, candidate).is_some()
            || candidate.class_name.trim().is_empty()
            || candidate.student_no.trim().is_empty()
            || candidate.student_name.trim().is_empty()
        {
            return Err("考生身份信息无效或重复".into());
        }
        if !candidate.excluded && !source_classes.contains(&candidate.class_id) {
            return Err("未排除考生的所属班级不在参考班级列表中".into());
        }
        if !candidate.exam_no.is_empty()
            && (!valid_code(&candidate.exam_no)
                || candidate.exam_no.trim() != candidate.exam_no
                || !numbers.insert(&candidate.exam_no))
        {
            return Err("考号无效或重复".into());
        }
    }
    let (mut rooms, mut codes, mut order) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut open = HashMap::new();
    let mut room_stats = Vec::new();
    for room in ordered_rooms(data) {
        if !rooms.insert(room.id)
            || !(1..=10_000).contains(&room.room_order)
            || !order.insert(room.room_order)
            || !valid_code(&room.room_code)
            || !codes.insert(room.room_code.trim())
            || room.room_name.trim().is_empty()
            || !(1..=50).contains(&room.rows)
            || !(1..=50).contains(&room.columns)
            || !matches!(room.podium.as_str(), "front" | "back" | "left" | "right")
        {
            return Err("考场编号、顺序或布局参数无效或重复".into());
        }
        let mut positions = HashSet::new();
        for p in &room.positions {
            if !(1..=room.rows).contains(&p.row)
                || !(1..=room.columns).contains(&p.column)
                || !matches!(p.kind.as_str(), "seat" | "aisle" | "unavailable")
                || !positions.insert((p.row, p.column))
            {
                return Err("考场布局含无效或重复位置".into());
            }
        }
        let seats: Vec<_> = numbered(room, &data.numbering_mode)
            .into_iter()
            .enumerate()
            .map(|(index, (row, column))| {
                open.insert((room.id, row, column), index);
                NumberedSeat {
                    row,
                    column,
                    seat_no: seat_no(index),
                }
            })
            .collect();
        room_stats.push(RoomStats {
            room_id: room.id,
            capacity: seats.len(),
            assigned_count: 0,
            conflict_count: 0,
            seats,
        });
    }
    let mut assigned = HashSet::new();
    let mut occupied = HashMap::new();
    for placement in &data.assignments {
        let candidate = candidates
            .get(&placement.candidate_id)
            .filter(|c| !c.excluded);
        let Some(candidate) = candidate else {
            if placement.locked {
                return Err("锁位无效，请先检查锁定考生及其座位".into());
            }
            return Err("座位分配引用了不存在或已排除的考生".into());
        };
        let key = placement.seat();
        if !open.contains_key(&key)
            || !assigned.insert(candidate.id)
            || occupied.insert(key, *candidate).is_some()
        {
            return Err(if placement.locked {
                "锁位无效，请先检查锁定考生及其座位"
            } else {
                "座位分配无效或重复"
            }
            .into());
        }
    }
    let remaining: Vec<_> = data
        .candidates
        .iter()
        .filter(|c| !c.excluded && !assigned.contains(&c.id))
        .map(|c| c.id)
        .collect();
    let excluded = data.candidates.iter().filter(|c| c.excluded).count();
    let count = data.candidates.len() - excluded;
    if confirm && (count == 0 || rooms.is_empty() || !remaining.is_empty()) {
        return Err("确认前须至少有一个考场和一名考生，并为所有参考考生排座".into());
    }
    if confirm
        && data
            .candidates
            .iter()
            .any(|c| !c.excluded && c.exam_no.is_empty())
    {
        return Err("已确认方案的参考考生必须有唯一考号".into());
    }

    let mut conflicts = Vec::new();
    for (room, stats) in ordered_rooms(data).into_iter().zip(&mut room_stats) {
        for seat in &stats.seats {
            let (row, col) = (seat.row, seat.column);
            let Some(a) = occupied.get(&(room.id, row, col)) else {
                continue;
            };
            stats.assigned_count += 1;
            for (r, c) in [(row, col + 1), (row + 1, col)] {
                let other = (room.id, r, c);
                if let Some(b) = occupied.get(&other).filter(|b| b.class_id == a.class_id) {
                    stats.conflict_count += 1;
                    conflicts.push(Conflict {
                        room_id: room.id,
                        room_code: room.room_code.clone(),
                        seat_a: seat.seat_no.clone(),
                        seat_b: seat_no(open[&other]),
                        class_name: a.class_name.clone(),
                        student_a: a.student_name.clone(),
                        student_b: b.student_name.clone(),
                        row_a: row,
                        column_a: col,
                        row_b: r,
                        column_b: c,
                    });
                }
            }
        }
    }
    Ok(Evaluation {
        candidate_count: count,
        excluded_count: excluded,
        assigned_count: assigned.len(),
        capacity: open.len(),
        unassigned_candidate_ids: remaining,
        rooms: room_stats,
        conflicts,
    })
}

fn detail(data: Arrangement) -> Result<Detail, String> {
    let evaluation = evaluate(&data, true, data.confirmed)?;
    Ok(Detail {
        arrangement: data,
        evaluation,
        db_generation: 0,
    })
}

fn read(db: &Connection, id: i64) -> Result<Arrangement, String> {
    let (mut data, source_classes) = db.query_row(
        "SELECT id,name,note,confirmed,revision,strategy,fill_mode,numbering_mode,exam_no_prefix,
         next_exam_no,seed,source_class_ids,created_at,updated_at FROM exam_arrangement WHERE id=?1",
        [id], |r| Ok((Arrangement {
            id: r.get(0)?, name: r.get(1)?, note: r.get(2)?, confirmed: r.get(3)?, revision: r.get(4)?,
            strategy: r.get(5)?, fill_mode: r.get(6)?, numbering_mode: r.get(7)?, exam_no_prefix: r.get(8)?,
            next_exam_no: r.get(9)?, seed: r.get(10)?, source_class_ids: vec![],
            created_at: r.get(12)?, updated_at: r.get(13)?, issue_exam_numbers: false,
            unlocked_student_ids: vec![],
            candidates: vec![], rooms: vec![], assignments: vec![],
        }, r.get::<_, String>(11)?)),
    ).optional().map_err(error)?.ok_or("考场方案不存在")?;
    data.source_class_ids =
        serde_json::from_str(&source_classes).map_err(|_| "考场编排参数无效")?;
    data.candidates = query(
        db,
        "SELECT id,student_id,class_id,class_name,student_no,student_name,
        excluded,exam_no FROM exam_arrangement_candidate WHERE arrangement_id=?1
        ORDER BY class_id,student_no,student_id",
        [id],
        |r| {
            Ok(Candidate {
                id: r.get(0)?,
                student_id: r.get(1)?,
                class_id: r.get(2)?,
                class_name: r.get(3)?,
                student_no: r.get(4)?,
                student_name: r.get(5)?,
                excluded: r.get(6)?,
                exam_no: r.get(7)?,
            })
        },
    )?;
    let rooms = query(
        db,
        "SELECT id,room_order,room_code,room_name,source_class_id,source_classroom_id,
        source_classroom_name,rows,columns,podium,layout_json FROM exam_arrangement_room
        WHERE arrangement_id=?1 ORDER BY room_order",
        [id],
        |r| {
            Ok((
                Room {
                    id: r.get(0)?,
                    room_order: r.get(1)?,
                    room_code: r.get(2)?,
                    room_name: r.get(3)?,
                    source_class_id: r.get(4)?,
                    source_classroom_id: r.get(5)?,
                    source_classroom_name: r.get(6)?,
                    rows: r.get(7)?,
                    columns: r.get(8)?,
                    podium: r.get(9)?,
                    positions: vec![],
                },
                r.get::<_, String>(10)?,
            ))
        },
    )?;
    for (mut room, layout) in rooms {
        room.positions = serde_json::from_str(&layout).map_err(|_| "考场布局含无效或重复位置")?;
        data.rooms.push(room);
    }
    data.assignments = query(db, "SELECT room_id,candidate_id,row_number,column_number,locked
        FROM exam_arrangement_seat WHERE arrangement_id=?1 ORDER BY room_id,row_number,column_number",
        [id], |r| Ok(Assignment { room_id: r.get(0)?, candidate_id: r.get(1)?,
            row: r.get(2)?, column: r.get(3)?, locked: r.get(4)? }))?;
    Ok(data)
}

pub fn validate_stored(db: &Connection, id: i64) -> Result<(), String> {
    detail(read(db, id)?).map(|_| ())
}

fn list(db: &Connection) -> Result<Vec<Summary>, String> {
    query(
        db,
        "SELECT id FROM exam_arrangement ORDER BY updated_at DESC,id DESC",
        [],
        |r| r.get(0),
    )?
    .into_iter()
    .map(|id| {
        let Detail {
            arrangement,
            evaluation,
            ..
        } = detail(read(db, id)?)?;
        Ok(Summary {
            id: id.to_string(),
            name: arrangement.name,
            note: arrangement.note,
            confirmed: arrangement.confirmed,
            revision: arrangement.revision,
            candidate_count: evaluation.candidate_count,
            excluded_count: evaluation.excluded_count,
            assigned_count: evaluation.assigned_count,
            room_count: arrangement.rooms.len(),
            capacity: evaluation.capacity,
            conflict_count: evaluation.conflicts.len(),
            updated_at: arrangement.updated_at,
        })
    })
    .collect()
}

fn check_revision(data: &Arrangement, revision: Option<i64>) -> Result<(), String> {
    if data.confirmed {
        return Err("已确认方案不可直接修改，请复制为修订版调整".into());
    }
    if revision != Some(data.revision) {
        return Err("考场方案已更新，请重新打开后再操作".into());
    }
    Ok(())
}

fn candidate_order(c: &Candidate) -> (i64, &str, i64) {
    (c.class_id, &c.student_no, c.student_id)
}

fn issue_numbers(data: &mut Arrangement) -> Result<(), String> {
    let mut used: HashSet<_> = data
        .candidates
        .iter()
        .filter(|c| !c.exam_no.is_empty())
        .map(|c| c.exam_no.clone())
        .collect();
    let mut candidates: Vec<_> = data
        .candidates
        .iter_mut()
        .filter(|c| !c.excluded && c.exam_no.is_empty())
        .collect();
    candidates.sort_by(|a, b| candidate_order(a).cmp(&candidate_order(b)));
    for candidate in candidates {
        loop {
            let value = format!("{}{:04}", data.exam_no_prefix, data.next_exam_no);
            data.next_exam_no = data.next_exam_no.checked_add(1).ok_or("考号流水已用尽")?;
            if used.insert(value.clone()) {
                candidate.exam_no = value;
                break;
            }
        }
    }
    Ok(())
}

fn keep_numbers(data: &mut Arrangement, old: Arrangement) -> Result<(), String> {
    data.next_exam_no = data.next_exam_no.max(old.next_exam_no);
    let incoming: HashMap<_, _> = data
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| (c.student_id, i))
        .collect();
    let mut used_ids: HashSet<_> = data.candidates.iter().map(|c| c.id).collect();
    let mut spare = i64::MIN;
    for mut candidate in old.candidates.into_iter().filter(|c| !c.exam_no.is_empty()) {
        if let Some(&index) = incoming.get(&candidate.student_id) {
            data.candidates[index].exam_no = candidate.exam_no;
        } else {
            // Keep issued numbers reserved if a previously selected class is removed.
            while !used_ids.insert(spare) {
                spare = spare.checked_add(1).ok_or("考生身份信息无效或重复")?;
            }
            candidate.id = spare;
            candidate.excluded = true;
            data.candidates.push(candidate);
        }
    }
    Ok(())
}

fn check_persisted_locks(old: &Arrangement, next: &Arrangement) -> Result<(), String> {
    let old_students: HashMap<_, _> = old.candidates.iter().map(|c| (c.id, c.student_id)).collect();
    let next_students: HashMap<_, _> = next.candidates.iter().map(|c| (c.id, c.student_id)).collect();
    let next_assignments: HashMap<_, _> = next
        .assignments
        .iter()
        .filter_map(|a| Some((*next_students.get(&a.candidate_id)?, (a.seat(), a.locked))))
        .collect();
    let unlocked: HashSet<i64> = next.unlocked_student_ids.iter().copied().collect();
    for a in old.assignments.iter().filter(|a| a.locked) {
        let Some(&student_id) = old_students.get(&a.candidate_id) else {
            return Err("请先解锁受影响的座位".into());
        };
        if unlocked.contains(&student_id) {
            continue;
        }
        if next_assignments.get(&student_id) != Some(&(a.seat(), true)) {
            return Err("请先解锁受影响的座位".into());
        }
    }
    Ok(())
}

fn persist(
    db: &mut Connection,
    mut data: Arrangement,
    expected: Option<i64>,
    confirm: bool,
    issue: bool,
) -> Result<Detail, String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    if let Some(id) = data.id {
        let old = read(&tx, id)?;
        check_revision(&old, expected)?;
        check_persisted_locks(&old, &data)?;
        data.revision = old.revision.checked_add(1).ok_or("考场方案版本已用尽")?;
        keep_numbers(&mut data, old)?;
    } else {
        data.revision = 1;
    }
    data.name = data.name.trim().to_owned();
    data.exam_no_prefix = data.exam_no_prefix.trim().to_owned();
    for room in &mut data.rooms {
        room.room_code = room.room_code.trim().to_owned();
        room.room_name = room.room_name.trim().to_owned();
    }
    evaluate(&data, true, false)?;
    if issue && (confirm || data.issue_exam_numbers || !data.exam_no_prefix.is_empty()) {
        issue_numbers(&mut data)?;
    }
    data.confirmed = confirm;
    evaluate(&data, true, confirm)?;
    let source_ids = serde_json::to_string(&data.source_class_ids).map_err(error)?;
    let values = params![
        data.name,
        data.note,
        data.confirmed,
        data.revision,
        data.strategy,
        data.fill_mode,
        data.numbering_mode,
        data.exam_no_prefix,
        data.next_exam_no,
        data.seed,
        source_ids,
        data.id
    ];
    let id = if let Some(id) = data.id {
        tx.execute(
            "UPDATE exam_arrangement SET name=?1,note=?2,confirmed=?3,revision=?4,
            strategy=?5,fill_mode=?6,numbering_mode=?7,exam_no_prefix=?8,next_exam_no=?9,seed=?10,
            source_class_ids=?11,updated_at=datetime('now') WHERE id=?12",
            values,
        )
        .map_err(error)?;
        tx.execute(
            "DELETE FROM exam_arrangement_candidate WHERE arrangement_id=?1",
            [id],
        )
        .map_err(error)?;
        tx.execute(
            "DELETE FROM exam_arrangement_room WHERE arrangement_id=?1",
            [id],
        )
        .map_err(error)?;
        id
    } else {
        tx.execute("INSERT INTO exam_arrangement
            (name,note,confirmed,revision,strategy,fill_mode,numbering_mode,exam_no_prefix,
             next_exam_no,seed,source_class_ids,id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            values).map_err(error)?;
        tx.last_insert_rowid()
    };
    let mut candidate_ids = HashMap::new();
    for c in &data.candidates {
        tx.execute(
            "INSERT INTO exam_arrangement_candidate
            (arrangement_id,student_id,class_id,class_name,student_no,student_name,excluded,exam_no)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                id,
                c.student_id,
                c.class_id,
                c.class_name,
                c.student_no,
                c.student_name,
                c.excluded,
                c.exam_no
            ],
        )
        .map_err(error)?;
        candidate_ids.insert(c.id, tx.last_insert_rowid());
    }
    let mut room_ids = HashMap::new();
    for r in ordered_rooms(&data) {
        let layout = serde_json::to_string(&r.positions).map_err(error)?;
        tx.execute("INSERT INTO exam_arrangement_room
            (arrangement_id,room_order,room_code,room_name,source_class_id,source_classroom_id,
             source_classroom_name,rows,columns,podium,layout_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![id,r.room_order,r.room_code,r.room_name,r.source_class_id,r.source_classroom_id,
                r.source_classroom_name,r.rows,r.columns,r.podium,layout]).map_err(error)?;
        room_ids.insert(r.id, tx.last_insert_rowid());
    }
    for a in data.assignments {
        tx.execute("INSERT INTO exam_arrangement_seat
            (arrangement_id,room_id,candidate_id,row_number,column_number,locked) VALUES (?1,?2,?3,?4,?5,?6)",
            params![id, room_ids[&a.room_id],candidate_ids[&a.candidate_id],a.row,a.column,a.locked])
            .map_err(error)?;
    }
    let result = detail(read(&tx, id)?)?;
    tx.commit().map_err(error)?;
    Ok(result)
}

fn duplicate(db: &mut Connection, id: i64, name: String) -> Result<Detail, String> {
    let mut data = read(db, id)?;
    data.id = None;
    data.name = name;
    // Copy a snapshot verbatim, including candidates whose numbers have yet to be issued.
    persist(db, data, None, false, false)
}

fn delete(db: &mut Connection, id: i64, expected_revision: i64) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    check_revision(&read(&tx, id)?, Some(expected_revision))?;
    tx.execute("DELETE FROM exam_arrangement WHERE id=?1", [id])
        .map_err(error)?;
    tx.commit().map_err(error)
}

fn targets(data: &Arrangement, rooms: &[RoomStats], count: usize) -> Vec<usize> {
    let mut indexes = HashMap::new();
    for (index, room) in rooms.iter().enumerate() {
        indexes.insert(room.room_id, index);
    }
    let mut target = vec![0; rooms.len()];
    for a in &data.assignments {
        target[indexes[&a.room_id]] += 1;
    }
    let mut remaining = count - data.assignments.len();
    if data.fill_mode == "sequential" {
        for (target, room) in target.iter_mut().zip(rooms) {
            let added = (room.capacity - *target).min(remaining);
            *target += added;
            remaining -= added;
        }
        return target;
    }

    // Hold quotas at their lock minimum when the ideal proportional share is smaller,
    // then redistribute among the rooms that can still change.
    let mut free: Vec<_> = (0..rooms.len())
        .filter(|i| rooms[*i].capacity > 0)
        .collect();
    let mut people = count;
    let mut capacity: usize = rooms.iter().map(|room| room.capacity).sum();
    while capacity > 0 {
        let constrained: Vec<_> = free
            .iter()
            .copied()
            .filter(|&i| {
                target[i] as u128 * capacity as u128 > people as u128 * rooms[i].capacity as u128
            })
            .collect();
        if constrained.is_empty() {
            let mut remainders = Vec::new();
            for i in free {
                let quota = people as u128 * rooms[i].capacity as u128;
                target[i] = (quota / capacity as u128) as usize;
                remainders.push((std::cmp::Reverse(quota % capacity as u128), i));
            }
            let shortfall = count - target.iter().sum::<usize>();
            remainders.sort_unstable();
            for &(_, i) in remainders
                .iter()
                .filter(|(_, i)| target[*i] < rooms[*i].capacity)
                .take(shortfall)
                .collect::<Vec<_>>()
            {
                target[i] += 1;
            }
            break;
        }
        for &i in &constrained {
            people -= target[i];
            capacity -= rooms[i].capacity;
        }
        free.retain(|i| !constrained.contains(i));
    }
    target
}

// FNV-1a seed hashing and SplitMix64 keep a fixed seed stable without runtime randomness.
struct Random(u64);

impl Random {
    fn new(seed: &str) -> Self {
        Self(seed.bytes().fold(0xcbf29ce484222325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        }))
    }

    fn index(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((u128::from(value ^ (value >> 31)) * bound as u128) >> 64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.index(i + 1));
        }
    }
}

struct Slot {
    seat: Seat,
    room: usize,
    neighbors: Vec<usize>,
    occupant: Option<usize>,
    locked: bool,
}

fn conflicts_at(
    slots: &[Slot],
    candidates: &[Candidate],
    index: usize,
    class: Option<i64>,
    ignore: usize,
) -> usize {
    slots[index]
        .neighbors
        .iter()
        .filter(|&&other| {
            other != ignore
                && class.is_some()
                && slots[other].occupant.map(|i| candidates[i].class_id) == class
        })
        .count()
}

fn improve(slots: &mut [Slot], candidates: &[Candidate], random: &mut Random) {
    let movable: Vec<_> = slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.occupant.is_some() && !s.locked)
        .map(|(i, _)| i)
        .collect();
    if movable.len() < 2 {
        return;
    }
    let class_at = |slot: &Slot| slot.occupant.map(|i| candidates[i].class_id);
    if movable
        .iter()
        .all(|&i| conflicts_at(slots, candidates, i, class_at(&slots[i]), usize::MAX) == 0)
    {
        return;
    }
    for _ in 0..20_000 {
        let a = movable[random.index(movable.len())];
        let b = movable[random.index(movable.len())];
        let (ca, cb) = (class_at(&slots[a]), class_at(&slots[b]));
        if ca == cb {
            continue;
        }
        let old =
            conflicts_at(slots, candidates, a, ca, b) + conflicts_at(slots, candidates, b, cb, a);
        let new =
            conflicts_at(slots, candidates, a, cb, b) + conflicts_at(slots, candidates, b, ca, a);
        if new < old {
            let first = slots[a].occupant;
            slots[a].occupant = slots[b].occupant;
            slots[b].occupant = first;
        }
    }
}

fn generate(mut data: Arrangement) -> Result<Detail, String> {
    if data.confirmed {
        return Err("已确认方案不可直接修改，请复制为修订版调整".into());
    }
    data.assignments.retain(|a| a.locked);
    let evaluation = evaluate(&data, false, false)?;
    let count = evaluation.candidate_count;
    if evaluation.capacity < count {
        return Err(format!(
            "参考 {} 人、可用 {} 座、缺 {} 席",
            count,
            evaluation.capacity,
            count - evaluation.capacity
        ));
    }
    let mut random = Random::new(&data.seed);
    let mut free = targets(&data, &evaluation.rooms, count);
    let mut slots = Vec::new();
    let mut by_room = vec![Vec::new(); free.len()];
    let mut lookup = HashMap::new();
    for (index, room) in evaluation.rooms.iter().enumerate() {
        for seat in &room.seats {
            let key = (room.room_id, seat.row, seat.column);
            lookup.insert(key, slots.len());
            by_room[index].push(slots.len());
            slots.push(Slot {
                seat: key,
                room: index,
                neighbors: vec![],
                occupant: None,
                locked: false,
            });
        }
    }
    for slot in &mut slots {
        let (room, row, col) = slot.seat;
        slot.neighbors = neighbors(row, col)
            .into_iter()
            .filter_map(|(r, c)| lookup.get(&(room, r, c)).copied())
            .collect();
    }
    let indexes: HashMap<_, _> = data
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, i))
        .collect();
    let mut locked = HashSet::new();
    let mut class_counts = vec![HashMap::<i64, usize>::new(); free.len()];
    for a in &data.assignments {
        let slot = &mut slots[lookup[&a.seat()]];
        let candidate = indexes[&a.candidate_id];
        slot.occupant = Some(candidate);
        slot.locked = true;
        locked.insert(candidate);
        free[slot.room] -= 1;
        *class_counts[slot.room]
            .entry(data.candidates[candidate].class_id)
            .or_default() += 1;
    }
    let mut people: Vec<_> = data
        .candidates
        .iter()
        .enumerate()
        .filter(|(i, c)| !c.excluded && !locked.contains(i))
        .map(|(i, _)| i)
        .collect();
    people.sort_by(|&a, &b| {
        candidate_order(&data.candidates[a]).cmp(&candidate_order(&data.candidates[b]))
    });
    random.shuffle(&mut people);
    // The first available seats in numbering order form each room's occupied set.
    for (seats, &remaining) in by_room.iter_mut().zip(&free) {
        seats.retain(|&i| !slots[i].locked);
        seats.truncate(remaining);
    }
    if data.strategy == "random" {
        for seats in &mut by_room {
            random.shuffle(seats);
        }
        let available = by_room.iter().flatten().copied();
        for (slot, candidate) in available.zip(people) {
            slots[slot].occupant = Some(candidate);
        }
    } else {
        // A stable physical tie-break keeps equally good placements from
        // needlessly breaking up alternating runs along a row or column.
        for seats in &mut by_room {
            seats.sort_unstable_by_key(|&index| slots[index].seat);
        }
        spread(
            &data.candidates,
            &mut slots,
            &by_room,
            people,
            &mut free,
            &mut class_counts,
        );
        improve(&mut slots, &data.candidates, &mut random);
    }
    data.assignments = slots
        .into_iter()
        .filter_map(|slot| {
            let (room_id, row, column) = slot.seat;
            Some(Assignment {
                room_id,
                row,
                column,
                candidate_id: data.candidates[slot.occupant?].id,
                locked: slot.locked,
            })
        })
        .collect();
    let evaluation = evaluate(&data, false, false)?;
    Ok(Detail {
        arrangement: data,
        evaluation,
        db_generation: 0,
    })
}

fn spread(
    candidates: &[Candidate],
    slots: &mut [Slot],
    by_room: &[Vec<usize>],
    people: Vec<usize>,
    free: &mut [usize],
    class_counts: &mut [HashMap<i64, usize>],
) {
    let mut classes = BTreeMap::<i64, VecDeque<usize>>::new();
    for i in people {
        classes
            .entry(candidates[i].class_id)
            .or_default()
            .push_back(i);
    }
    let mut pending = vec![Vec::new(); free.len()];
    let quotas = free.to_vec();
    // Largest remaining class first. Within a class, prefer a room with a lower
    // share of that class and break ties by available room quota.
    while let Some((&class, _)) = classes
        .iter()
        .max_by_key(|(&id, people)| (people.len(), std::cmp::Reverse(id)))
    {
        let queue = classes.get_mut(&class).unwrap();
        let candidate = queue.pop_front().unwrap();
        if queue.is_empty() {
            classes.remove(&class);
        }
        let room = (0..free.len())
            .filter(|&i| free[i] > 0)
            .min_by(|&a, &b| {
                let count = |i: usize| class_counts[i].get(&class).copied().unwrap_or(0) as u128;
                (count(a) * quotas[b] as u128)
                    .cmp(&(count(b) * quotas[a] as u128))
                    .then_with(|| free[b].cmp(&free[a]))
                    .then_with(|| a.cmp(&b))
            })
            .unwrap();
        free[room] -= 1;
        *class_counts[room].entry(class).or_default() += 1;
        pending[room].push(candidate);
    }
    for (seats, people) in by_room.iter().zip(pending) {
        for candidate in people {
            let class = Some(candidates[candidate].class_id);
            let seat = seats
                .iter()
                .copied()
                .filter(|&i| slots[i].occupant.is_none())
                .min_by_key(|&i| conflicts_at(slots, candidates, i, class, usize::MAX))
                .unwrap();
            slots[seat].occupant = Some(candidate);
        }
    }
}

fn write_row(sheet: &mut Worksheet, row: u32, fields: &[&str]) -> Result<(), String> {
    for (column, field) in fields.iter().enumerate() {
        sheet
            .write_string(row, column as u16, *field)
            .map_err(error)?;
    }
    Ok(())
}

fn table<'a>(
    book: &'a mut Workbook,
    name: &str,
    headers: &[&str],
) -> Result<&'a mut Worksheet, String> {
    let sheet = book.add_worksheet().set_name(name).map_err(error)?;
    write_row(sheet, 0, headers)?;
    sheet.set_freeze_panes(1, 0).map_err(error)?;
    sheet
        .set_column_range_width(0, headers.len() as u16 - 1, 19)
        .map_err(error)?;
    Ok(sheet)
}

fn unique_sheet_name(name: &str, used: &mut HashSet<String>) -> String {
    let base: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | '?' | '*' | '[' | ']' | ':') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let base = base.trim().trim_matches('\'').trim();
    let base = if base.is_empty() || base.eq_ignore_ascii_case("History") {
        "Room"
    } else {
        base
    };
    for index in 1.. {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let mut available = 31 - suffix.len();
        let stem: String = base
            .chars()
            .take_while(|c| {
                let fits = c.len_utf16() <= available;
                available = available.saturating_sub(c.len_utf16());
                fits
            })
            .collect();
        let name = format!("{}{suffix}", stem.trim_end_matches('\''));
        if used.insert(name.to_lowercase()) {
            return name;
        }
    }
    unreachable!()
}

struct ExportSeat<'a> {
    room: &'a Room,
    seat: &'a NumberedSeat,
    candidate: &'a Candidate,
}

fn workbook(
    data: &Detail,
    class: Option<i64>,
    names_on_labels: bool,
    locale: Option<&str>,
) -> Result<Vec<u8>, String> {
    let text = |source| dialog_text(locale, source);
    let arrangement = &data.arrangement;
    let rooms = ordered_rooms(arrangement);
    let candidates: HashMap<_, _> = arrangement.candidates.iter().map(|c| (c.id, c)).collect();
    let assigned: HashMap<_, _> = arrangement
        .assignments
        .iter()
        .map(|a| (a.seat(), a))
        .collect();
    let mut seats = Vec::new();
    for (room, stats) in rooms.iter().zip(&data.evaluation.rooms) {
        for seat in &stats.seats {
            if let Some(a) = assigned.get(&(room.id, seat.row, seat.column)) {
                seats.push(ExportSeat {
                    room,
                    seat,
                    candidate: candidates[&a.candidate_id],
                });
            }
        }
    }
    let by_candidate: HashMap<_, _> = seats
        .iter()
        .map(|entry| (entry.candidate.id, entry))
        .collect();
    let mut book = Workbook::new();
    let names = ["总考生分配表", "监考点名表", "考场门贴", "考场桌贴"];
    let roster = table(
        &mut book,
        text(if class.is_some() {
            "单班考生通知表"
        } else {
            names[0]
        }),
        &[
            "班级",
            "学号",
            "姓名",
            "考号",
            "考场编号",
            "考场名称",
            "座号",
            "排",
            "列",
        ]
        .map(text),
    )?;
    let mut roster_candidates: Vec<_> = arrangement
        .candidates
        .iter()
        .filter(|c| !c.excluded && class.is_none_or(|id| id == c.class_id))
        .collect();
    roster_candidates.sort_by(|a, b| candidate_order(a).cmp(&candidate_order(b)));
    for (i, c) in roster_candidates.into_iter().enumerate() {
        let (room_code, room_name, number, row, column) = by_candidate
            .get(&c.id)
            .map(|e| {
                (
                    e.room.room_code.as_str(),
                    e.room.room_name.as_str(),
                    e.seat.seat_no.as_str(),
                    e.seat.row.to_string(),
                    e.seat.column.to_string(),
                )
            })
            .unwrap_or_default();
        write_row(
            roster,
            i as u32 + 1,
            &[
                &c.class_name,
                &c.student_no,
                &c.student_name,
                &c.exam_no,
                room_code,
                room_name,
                number,
                &row,
                &column,
            ],
        )?;
    }
    if class.is_some() {
        return book.save_to_buffer().map_err(error);
    }
    let roll = table(
        &mut book,
        text(names[1]),
        &[
            "考场编号",
            "考场名称",
            "座号",
            "考号",
            "班级",
            "学号",
            "姓名",
            "签到栏",
        ]
        .map(text),
    )?;
    for (i, e) in seats.iter().enumerate() {
        let c = e.candidate;
        write_row(
            roll,
            i as u32 + 1,
            &[
                &e.room.room_code,
                &e.room.room_name,
                &e.seat.seat_no,
                &c.exam_no,
                &c.class_name,
                &c.student_no,
                &c.student_name,
                "",
            ],
        )?;
    }
    let door = table(
        &mut book,
        text(names[2]),
        &["考场编号", "考场名称", "实排人数", "座号范围"].map(text),
    )?;
    let mut door_row = 1u32;
    for (room, stats) in rooms.iter().zip(&data.evaluation.rooms) {
        if stats.assigned_count == 0 {
            continue;
        }
        let range = match (stats.seats.first(), stats.seats.last()) {
            (Some(first), Some(last)) if first.seat_no != last.seat_no => {
                format!("{}–{}", first.seat_no, last.seat_no)
            }
            (Some(first), _) => first.seat_no.clone(),
            _ => String::new(),
        };
        write_row(
            door,
            door_row,
            &[
                &room.room_code,
                &room.room_name,
                &stats.assigned_count.to_string(),
                &range,
            ],
        )?;
        door_row += 1;
    }
    let mut headers = ["考场编号", "考场名称", "座号", "考号"].map(text).to_vec();
    if names_on_labels {
        headers.push(text("姓名"));
    }
    let desk = table(&mut book, text(names[3]), &headers)?;
    for (i, e) in seats.iter().enumerate() {
        let mut fields = vec![
            e.room.room_code.as_str(),
            &e.room.room_name,
            &e.seat.seat_no,
            &e.candidate.exam_no,
        ];
        if names_on_labels {
            fields.push(&e.candidate.student_name);
        }
        write_row(desk, i as u32 + 1, &fields)?;
    }
    let mut used = names.map(text).map(str::to_lowercase).into_iter().collect();
    let format = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_text_wrap()
        .set_border(FormatBorder::Thin);
    for (room, stats) in rooms.iter().zip(&data.evaluation.rooms) {
        if stats.assigned_count == 0 {
            continue;
        }
        let sheet = book
            .add_worksheet()
            .set_name(unique_sheet_name(&room.room_code, &mut used))
            .map_err(error)?;
        room_grid(sheet, room, stats, &assigned, &candidates, &format, text)?;
    }
    book.save_to_buffer().map_err(error)
}

fn room_grid(
    sheet: &mut Worksheet,
    room: &Room,
    stats: &RoomStats,
    assigned: &HashMap<Seat, &Assignment>,
    candidates: &HashMap<i64, &Candidate>,
    format: &Format,
    text: impl Fn(&'static str) -> &'static str,
) -> Result<(), String> {
    let (rows, columns) = (room.rows as u32, room.columns as u16);
    let first_row = if room.podium == "front" { 3 } else { 2 };
    let first_col = if room.podium == "left" { 2 } else { 1 };
    sheet
        .write_string(
            0,
            first_col,
            format!("{} · {}", room.room_code, room.room_name),
        )
        .map_err(error)?;
    sheet
        .set_column_range_width(first_col, first_col + columns - 1, 18)
        .map_err(error)?;
    let (r1, c1, r2, c2) = match room.podium.as_str() {
        "front" => (1, first_col, 1, first_col + columns - 1),
        "back" => (
            first_row + rows,
            first_col,
            first_row + rows,
            first_col + columns - 1,
        ),
        "left" => (first_row, 0, first_row + rows - 1, 0),
        _ => (
            first_row,
            first_col + columns,
            first_row + rows - 1,
            first_col + columns,
        ),
    };
    if (r1, c1) == (r2, c2) {
        sheet
            .write_string_with_format(r1, c1, text("讲台"), format)
            .map_err(error)?;
    } else {
        sheet
            .merge_range(r1, c1, r2, c2, text("讲台"), format)
            .map_err(error)?;
    }
    let open: HashMap<_, _> = stats
        .seats
        .iter()
        .map(|s| ((s.row, s.column), &s.seat_no))
        .collect();
    let positions: HashMap<_, _> = room
        .positions
        .iter()
        .map(|p| ((p.row, p.column), p))
        .collect();
    for col in 1..=columns {
        sheet
            .write_string(first_row - 1, first_col + col - 1, col.to_string())
            .map_err(error)?;
    }
    for row in 1..=rows {
        let y = first_row + row - 1;
        sheet.set_row_height(y, 65).map_err(error)?;
        sheet
            .write_string(y, first_col - 1, row.to_string())
            .map_err(error)?;
        for col in 1..=columns {
            let key = (i64::from(row), i64::from(col));
            let value = if let Some(number) = open.get(&key) {
                if let Some(a) = assigned.get(&(room.id, key.0, key.1)) {
                    let c = candidates[&a.candidate_id];
                    format!(
                        "{number}\n{}\n{}\n{}",
                        c.student_name, c.exam_no, c.class_name
                    )
                } else {
                    format!("{number}\n{}", text("空座"))
                }
            } else {
                positions
                    .get(&key)
                    .map(|p| {
                        text(match p.kind.as_str() {
                            "aisle" => "过道",
                            "seat" => "封座",
                            _ => "不可用",
                        })
                    })
                    .unwrap_or("")
                    .to_owned()
            };
            sheet
                .write_string_with_format(y, first_col + col - 1, value, format)
                .map_err(error)?;
        }
    }
    Ok(())
}

fn database_command<R: Runtime, T>(
    app: &AppHandle<R>,
    database: &Database,
    expected_epoch: Option<u64>,
    action: impl FnOnce(&mut Connection, u64) -> Result<T, String>,
) -> Result<T, String> {
    let mut connection = database.connection()?;
    app_lock::with_unlocked(app, || {
        let epoch = app
            .try_state::<crate::DatabaseEpoch>()
            .ok_or(crate::DB_RESTORED)?;
        if let Some(expected) = expected_epoch {
            epoch.verify(expected)?;
        }
        action(&mut connection, epoch.current())
    })
}

#[tauri::command]
pub fn list_exam_room_sources<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
) -> Result<Sources, String> {
    database_command(&app, &database, None, |db, generation| {
        let transaction = db.transaction().map_err(error)?;
        let mut result = sources(&transaction)?;
        transaction.commit().map_err(error)?;
        result.db_generation = generation;
        Ok(result)
    })
}

#[tauri::command]
pub fn list_exam_arrangements<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
    expected_db_generation: u64,
) -> Result<Vec<Summary>, String> {
    database_command(&app, &database, Some(expected_db_generation), |db, _| list(db))
}

#[tauri::command]
pub fn get_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
    id: String,
    expected_db_generation: u64,
) -> Result<Detail, String> {
    let id = parse_arrangement_id(&id)?;
    database_command(&app, &database, Some(expected_db_generation), |db, generation| {
        let mut result = detail(read(db, id)?)?;
        result.db_generation = generation;
        Ok(result)
    })
}

#[tauri::command]
pub fn save_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
    arrangement: Arrangement,
    expected_revision: Option<i64>,
    expected_db_generation: u64,
    confirm: bool,
) -> Result<Detail, String> {
    database_command(&app, &database, Some(expected_db_generation), |db, generation| {
        let mut result = persist(db, arrangement, expected_revision, confirm, true)?;
        result.db_generation = generation;
        Ok(result)
    })
}

#[tauri::command]
pub fn duplicate_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
    id: String,
    new_name: String,
    expected_db_generation: u64,
) -> Result<Detail, String> {
    let id = parse_arrangement_id(&id)?;
    database_command(&app, &database, Some(expected_db_generation), |db, generation| {
        let mut result = duplicate(db, id, new_name)?;
        result.db_generation = generation;
        Ok(result)
    })
}

#[tauri::command]
pub fn delete_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    database: State<'_, Database>,
    id: String,
    expected_revision: i64,
    expected_db_generation: u64,
) -> Result<(), String> {
    let id = parse_arrangement_id(&id)?;
    database_command(&app, &database, Some(expected_db_generation), |db, _| {
        delete(db, id, expected_revision)
    })
}

#[tauri::command]
pub fn generate_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    arrangement: Arrangement,
) -> Result<Detail, String> {
    let result = generate(arrangement);
    app_lock::ensure_unlocked(&app)?;
    result
}

fn check_locked_positions(before: &[Assignment], after: &[Assignment]) -> Result<(), String> {
    let current: HashMap<_, _> = after.iter().map(|a| (a.candidate_id, a.seat())).collect();
    for a in before.iter().filter(|a| a.locked) {
        if current.get(&a.candidate_id) != Some(&a.seat()) {
            return Err("请先解锁受影响的座位".into());
        }
    }
    Ok(())
}

#[tauri::command]
pub fn validate_exam_arrangement<R: Runtime>(
    app: AppHandle<R>,
    arrangement: Arrangement,
    previous_assignments: Option<Vec<Assignment>>,
) -> Result<Evaluation, String> {
    if let Some(before) = previous_assignments {
        check_locked_positions(&before, &arrangement.assignments)?;
    }
    let result = evaluate(&arrangement, false, arrangement.confirmed);
    app_lock::ensure_unlocked(&app)?;
    result
}

#[tauri::command]
pub async fn export_exam_workbook<R: Runtime>(
    window: WebviewWindow<R>,
    database: State<'_, Database>,
    arrangement_id: String,
    include_names_on_desk_labels: bool,
    expected_db_generation: u64,
    locale: Option<String>,
) -> Result<bool, String> {
    let arrangement_id = parse_arrangement_id(&arrangement_id)?;
    let (data, generation) = database_command(
        window.app_handle(),
        &database,
        Some(expected_db_generation),
        |db, generation| Ok((detail(read(db, arrangement_id)?)?, generation)),
    )?;
    export_workbook(
        window,
        data,
        None,
        include_names_on_desk_labels,
        generation,
        locale,
    )
    .await
}

#[tauri::command]
pub async fn export_exam_class_roster<R: Runtime>(
    window: WebviewWindow<R>,
    database: State<'_, Database>,
    arrangement_id: String,
    class_id: i64,
    expected_db_generation: u64,
    locale: Option<String>,
) -> Result<bool, String> {
    let arrangement_id = parse_arrangement_id(&arrangement_id)?;
    let (data, generation) = database_command(
        window.app_handle(),
        &database,
        Some(expected_db_generation),
        |db, generation| Ok((detail(read(db, arrangement_id)?)?, generation)),
    )?;
    if !data
        .arrangement
        .candidates
        .iter()
        .any(|c| c.class_id == class_id && !c.excluded)
    {
        return Err("所选班级没有参考考生".into());
    }
    export_workbook(window, data, Some(class_id), false, generation, locale).await
}

async fn export_workbook<R: Runtime>(
    window: WebviewWindow<R>,
    data: Detail,
    class: Option<i64>,
    names: bool,
    expected_epoch: u64,
    locale: Option<String>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let locale = locale.as_deref();
        let bytes = workbook(&data, class, names, locale)?;
        let label = if class.is_some() {
            "单班考生通知表"
        } else {
            "考场编排"
        };
        plan_export::save_export_for_epoch(
            &window,
            &bytes,
            "xlsx",
            dialog_text(locale, "另存为考场文件"),
            &format!("{}.xlsx", dialog_text(locale, label)),
            Some(expected_epoch),
        )
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn export_exam_room_image<R: Runtime>(
    window: WebviewWindow<R>,
    bytes: Vec<u8>,
    extension: String,
    room_code: String,
    expected_db_generation: u64,
    locale: Option<String>,
) -> Result<bool, String> {
    let extension = match extension.as_str() {
        "png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        "pdf" if bytes.starts_with(b"%PDF-") => "pdf",
        _ => return Err("考场打印文件格式无效".into()),
    };
    let filename: String = room_code
        .chars()
        .take(80)
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        let locale = locale.as_deref();
        plan_export::save_export_for_epoch(
            &window,
            &bytes,
            extension,
            dialog_text(locale, "另存为考场文件"),
            &format!(
                "{}-{}.{extension}",
                dialog_text(locale, "考场平面图"),
                filename
            ),
            Some(expected_db_generation),
        )
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, Reader, Xlsx};
    use std::io::Cursor;

    fn arrangement(classes: &[i64]) -> Arrangement {
        Arrangement {
            id: None,
            name: "Exam".into(),
            note: String::new(),
            confirmed: false,
            revision: 0,
            strategy: "spread_class".into(),
            fill_mode: "sequential".into(),
            numbering_mode: "snake_column".into(),
            exam_no_prefix: "E".into(),
            next_exam_no: 1,
            seed: "exam-42".into(),
            source_class_ids: vec![1, 2],
            candidates: classes
                .iter()
                .enumerate()
                .map(|(i, &class_id)| Candidate {
                    id: i as i64 + 1,
                    student_id: i as i64 + 1,
                    class_id,
                    class_name: format!("Class {class_id}"),
                    student_no: format!("{i:03}"),
                    student_name: format!("Student {i}"),
                    excluded: false,
                    exam_no: String::new(),
                })
                .collect(),
            rooms: vec![],
            assignments: vec![],
            created_at: String::new(),
            updated_at: String::new(),
            issue_exam_numbers: false,
            unlocked_student_ids: vec![],
        }
    }

    fn room(id: i64, rows: i64, columns: i64) -> Room {
        Room {
            id,
            room_order: id,
            room_code: format!("{id:02}"),
            room_name: format!("Room {id}"),
            source_class_id: Some(1),
            source_classroom_id: Some(42),
            source_classroom_name: "Template".into(),
            rows,
            columns,
            podium: "front".into(),
            positions: (1..=rows)
                .flat_map(|row| {
                    (1..=columns).map(move |column| Position {
                        row,
                        column,
                        kind: "seat".into(),
                        disabled: false,
                    })
                })
                .collect(),
        }
    }

    fn placement(
        candidate_id: i64,
        room_id: i64,
        row: i64,
        column: i64,
        locked: bool,
    ) -> Assignment {
        Assignment {
            candidate_id,
            room_id,
            row,
            column,
            locked,
        }
    }

    fn db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::initialize(&mut db).unwrap();
        db
    }

    #[test]
    fn sources_filter_disabled_out_of_bounds_and_snapshot_cross_class_identity() {
        let mut db = db();
        db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term,active)
            VALUES(1,'Class A','','','',1),(2,'Class B','','','',1),(3,'Inactive','','','',0);
            INSERT INTO seat_student(id,class_id,student_no,name,active,sort_no)
            VALUES(1,1,'001','Same',1,2),(2,2,'001','Same',1,0),(3,1,'009','Inactive',0,0),
            (4,1,'002','First',1,1),(5,3,'005','Other',1,0);
            INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(42,1,'Source',1,2,'left');
            INSERT INTO seat_position(class_id,classroom_id,row_number,column_number,kind,active)
            VALUES(1,42,1,1,'seat',1),(1,42,1,2,'seat',0),(1,42,1,3,'seat',1);").unwrap();
        let input = sources(&db).unwrap();
        assert_eq!(input.classes.len(), 2);
        assert_eq!(
            input.classes[0]
                .students
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [4, 1]
        );
        assert_eq!(input.classes[1].students[0].student_no, "001");
        assert_eq!(input.classrooms[0].positions.len(), 1);
        assert_eq!(input.classrooms[0].seat_count, 1);

        let mut data = arrangement(&[1, 2, 1]);
        for (c, source) in data.candidates.iter_mut().zip([
            &input.classes[0].students[1],
            &input.classes[1].students[0],
            &input.classes[0].students[0],
        ]) {
            c.student_id = source.id;
            c.student_no = source.student_no.clone();
            c.student_name = source.name.clone();
            c.class_name = source.class_name.clone();
        }
        data.candidates[2].excluded = true;
        data.rooms = vec![room(1, 1, 2)];
        let generated = generate(data).unwrap();
        assert_eq!(generated.evaluation.assigned_count, 2);
        assert_eq!(generated.evaluation.excluded_count, 1);
        let plan = persist(&mut db, generated.arrangement, None, true, true).unwrap();
        let bytes = workbook(&plan, None, false, None).unwrap();
        db.execute_batch(
            "UPDATE seat_class SET name='Renamed',active=0;
            UPDATE seat_student SET name='Renamed',active=0;
            UPDATE seat_classroom SET name='Renamed',podium='right';
            UPDATE seat_position SET active=0;",
        )
        .unwrap();
        let snapshot = detail(read(&db, plan.arrangement.id.unwrap()).unwrap()).unwrap();
        assert_eq!(
            snapshot
                .arrangement
                .candidates
                .iter()
                .filter(|c| c.student_no == "001" && c.student_name == "Same")
                .count(),
            2
        );
        assert_ne!(
            snapshot.arrangement.candidates[0].exam_no,
            snapshot.arrangement.candidates[2].exam_no
        );
        assert_eq!(snapshot.arrangement.rooms[0].podium, "front");
        let reprint = workbook(&snapshot, None, false, None).unwrap();
        let list = |bytes| {
            Xlsx::new(Cursor::new(bytes))
                .unwrap()
                .worksheet_range("总考生分配表")
                .unwrap()
        };
        assert_eq!(list(bytes), list(reprint));
    }

    #[test]
    fn instances_seal_independently_and_targets_preserve_lock_lower_bounds() {
        let mut data = arrangement(&[1, 2, 2, 1]);
        data.rooms = vec![room(1, 1, 4), room(2, 1, 4)];
        data.rooms[0].positions[3].disabled = true;
        data.assignments.push(placement(1, 2, 1, 4, true));
        let sequential = generate(data.clone()).unwrap();
        let counts = |data: &Detail| {
            data.evaluation
                .rooms
                .iter()
                .map(|r| (r.capacity, r.assigned_count))
                .collect::<Vec<_>>()
        };
        assert_eq!(counts(&sequential), [(3, 3), (4, 1)]);
        data.fill_mode = "proportional".into();
        let proportional = generate(data.clone()).unwrap();
        assert_eq!(counts(&proportional), [(3, 2), (4, 2)]);
        let assigned = &proportional.arrangement.assignments;
        assert_eq!(
            assigned.iter().map(Assignment::seat).collect::<Vec<_>>(),
            [(1, 1, 1), (1, 1, 2), (2, 1, 1), (2, 1, 4)]
        );
        assert!(assigned.contains(&placement(1, 2, 1, 4, true)));
        data.assignments.push(placement(2, 2, 1, 3, true));
        data.assignments.push(placement(3, 2, 1, 2, true));
        assert_eq!(counts(&generate(data.clone()).unwrap()), [(3, 1), (4, 3)]);
        let mut exact = arrangement(&[1, 1, 2, 2, 1, 2, 1]);
        exact.rooms = data.rooms.clone();
        assert_eq!(counts(&generate(exact.clone()).unwrap()), [(3, 3), (4, 4)]);
        exact.rooms[1].positions[0].disabled = true;
        assert_eq!(
            generate(exact).unwrap_err(),
            "参考 7 人、可用 6 座、缺 1 席"
        );
        let mut db = db();
        assert!(persist(&mut db, data.clone(), None, true, true)
            .unwrap_err()
            .contains("为所有参考考生排座"));
        data.assignments.push(placement(4, 1, 1, 4, true));
        assert!(generate(data).unwrap_err().contains("锁位无效"));
    }

    #[test]
    fn automatic_exam_seating_leaves_surplus_at_the_end_of_numbering() {
        let mut data = arrangement(&[1; 30]);
        let mut classroom = room(1, 6, 8);
        for position in &mut classroom.positions {
            if matches!(position.column, 3 | 6) {
                position.kind = "aisle".into();
            }
        }
        data.rooms.push(classroom);
        data.assignments.push(placement(1, 1, 1, 8, false));
        for strategy in ["spread_class", "random"] {
            data.strategy = strategy.into();
            for numbering in ["snake_column", "row_major"] {
                data.numbering_mode = numbering.into();
                let result = generate(data.clone()).unwrap();
                assert_eq!(result.evaluation.assigned_count, 30);
                let assigned: HashSet<_> = result
                    .arrangement
                    .assignments
                    .iter()
                    .map(Assignment::seat)
                    .collect();
                let empty: Vec<_> = result.evaluation.rooms[0]
                    .seats
                    .iter()
                    .filter(|seat| !assigned.contains(&(1, seat.row, seat.column)))
                    .map(|seat| seat.seat_no.as_str())
                    .collect();
                assert_eq!(
                    empty,
                    ["31", "32", "33", "34", "35", "36"],
                    "{strategy}, {numbering}"
                );
            }
        }
    }

    #[test]
    fn four_neighbors_are_exact_and_seeded_generation_is_reproducible() {
        let mut data = arrangement(&[1, 2, 1, 2, 1]);
        data.rooms = vec![room(1, 1, 5)];
        for seed in 0..16 {
            data.seed = seed.to_string();
            let a = generate(data.clone()).unwrap();
            let mut rearranged = data.clone();
            rearranged.candidates.reverse();
            rearranged.rooms[0].positions.reverse();
            let b = generate(rearranged).unwrap();
            assert_eq!(a.arrangement.assignments, b.arrangement.assignments);
            assert!(a.evaluation.conflicts.is_empty(), "seed {seed}");
        }
        for candidate in &mut data.candidates {
            candidate.class_id = 1;
        }
        let full = generate(data.clone()).unwrap();
        assert_eq!(full.evaluation.conflicts.len(), 4);
        assert_eq!(
            full.evaluation
                .conflicts
                .iter()
                .map(|c| (c.seat_a.as_str(), c.seat_b.as_str()))
                .collect::<Vec<_>>(),
            [("01", "02"), ("02", "03"), ("03", "04"), ("04", "05")]
        );
        data.rooms = vec![room(1, 3, 4), room(2, 1, 1)];
        data.rooms[0]
            .positions
            .iter_mut()
            .filter(|p| p.column == 3)
            .for_each(|p| p.kind = "aisle".into());
        data.assignments = vec![
            placement(1, 1, 1, 1, false),
            placement(2, 1, 2, 2, false),
            placement(3, 1, 2, 4, false),
            placement(4, 1, 3, 1, false),
            placement(5, 2, 1, 1, false),
        ];
        assert!(evaluate(&data, true, false).unwrap().conflicts.is_empty());
        data.strategy = "random".into();
        assert_eq!(
            generate(data.clone()).unwrap().arrangement.assignments,
            generate(data).unwrap().arrangement.assignments
        );
    }

    #[test]
    fn numbering_follows_physical_columns_even_with_aisles_holes_and_closed_seats() {
        let mut room = room(1, 3, 4);
        room.positions.retain(|p| (p.row, p.column) != (2, 1));
        for p in &mut room.positions {
            if p.column == 2 {
                p.kind = "aisle".into();
            }
            if (p.row, p.column) == (1, 3) {
                p.disabled = true;
            }
        }
        for direction in ["front", "back", "left", "right"] {
            room.podium = direction.into();
            assert_eq!(
                numbered(&room, "snake_column"),
                [(1, 1), (3, 1), (2, 3), (3, 3), (3, 4), (2, 4), (1, 4)]
            );
            assert_eq!(
                numbered(&room, "row_major"),
                [(1, 1), (1, 4), (2, 3), (2, 4), (3, 1), (3, 3), (3, 4)]
            );
        }
        assert_eq!(seat_no(99), "100");
    }

    #[test]
    fn swaps_and_moves_respect_locks_and_numbers_and_confirmed_revisions_stay_final() {
        let mut db = db();
        let mut data = arrangement(&[1, 2, 1]);
        data.rooms = vec![room(1, 1, 3), room(2, 1, 2)];
        data.assignments = vec![
            placement(1, 1, 1, 1, false),
            placement(2, 1, 1, 2, true),
            placement(3, 2, 1, 1, false),
        ];
        let saved = persist(&mut db, data, None, false, true)
            .unwrap()
            .arrangement;
        let id = saved.id.unwrap();
        let mut edited = saved.clone();
        let old = edited.assignments.clone();
        edited.assignments[0].column = 2;
        edited.assignments[1].column = 1;
        assert!(check_locked_positions(&old, &edited.assignments).is_err());
        // Direct save must also reject moving a persisted locked seat without explicit unlock.
        assert_eq!(
            persist(&mut db, edited.clone(), Some(saved.revision), false, true)
                .unwrap_err(),
            "请先解锁受影响的座位"
        );
        edited.assignments[1].locked = false;
        assert_eq!(
            persist(&mut db, edited.clone(), Some(saved.revision), false, true)
                .unwrap_err(),
            "请先解锁受影响的座位"
        );
        let locked_candidate_id = old.iter().find(|seat| seat.locked).unwrap().candidate_id;
        let locked_student = saved.candidates.iter().find(|candidate| candidate.id == locked_candidate_id).unwrap();
        edited.unlocked_student_ids = vec![locked_student.student_id];
        assert_eq!(evaluate(&edited, true, false).unwrap().assigned_count, 3);
        edited.assignments[0].room_id = saved.rooms[1].id;
        edited.assignments[2].room_id = saved.rooms[0].id;
        edited.assignments[2].column = 3;
        edited.exam_no_prefix = "NEW".into();
        edited.next_exam_no = 1;
        edited.candidates[0].exam_no = "attempted-renumber".into();
        let confirmed = persist(&mut db, edited, Some(saved.revision), true, true).unwrap();
        assert_eq!(confirmed.arrangement.revision, 2);
        assert_eq!(
            confirmed
                .arrangement
                .candidates
                .iter()
                .map(|c| &c.exam_no)
                .collect::<Vec<_>>(),
            saved
                .candidates
                .iter()
                .map(|c| &c.exam_no)
                .collect::<Vec<_>>()
        );
        assert!(persist(&mut db, saved, Some(2), false, true)
            .unwrap_err()
            .contains("不可直接修改"));
        assert!(delete(&mut db, id, 2).is_err());
        let mut duplicate = duplicate(&mut db, id, "Revision".into())
            .unwrap()
            .arrangement;
        assert!(!duplicate.confirmed);
        assert_eq!(duplicate.revision, 1);
        duplicate
            .candidates
            .retain(|candidate| candidate.student_id != 1);
        let mut next = arrangement(&[1, 2, 1, 2]).candidates.pop().unwrap();
        next.id = -1;
        duplicate.candidates.push(next);
        let remaining: HashSet<_> = duplicate
            .candidates
            .iter()
            .map(|candidate| candidate.id)
            .collect();
        duplicate
            .assignments
            .retain(|a| remaining.contains(&a.candidate_id));
        assert!(persist(&mut db, duplicate.clone(), Some(0), false, true)
            .unwrap_err()
            .contains("已更新"));
        let revision = persist(&mut db, duplicate, Some(1), false, true)
            .unwrap()
            .arrangement;
        assert!(revision
            .candidates
            .iter()
            .any(|c| c.student_id == 1 && c.excluded && c.exam_no == "E0001"));
        assert!(revision
            .candidates
            .iter()
            .any(|c| c.student_id == 4 && c.exam_no == "NEW0004"));
        assert!(delete(&mut db, revision.id.unwrap(), 1).is_err());
        delete(&mut db, revision.id.unwrap(), 2).unwrap();
        assert_eq!(list(&db).unwrap().len(), 1);
        let replacement = persist(&mut db, arrangement(&[]), None, false, true).unwrap();
        assert_ne!(replacement.arrangement.id, revision.id);
        assert!(delete(&mut db, revision.id.unwrap(), 1).is_err());
    }

    #[test]
    fn worksheet_round_trip_preserves_text_and_public_field_boundaries() {
        let mut data = arrangement(&[1, 2, 2]);
        data.candidates[0].student_no = "0007".into();
        data.candidates[0].student_name = "=2+2".into();
        data.candidates[0].class_name = "+Class".into();
        data.candidates[0].exam_no = "-0001".into();
        data.candidates[1].student_name = "@Other".into();
        data.candidates[2].student_name = "Excluded".into();
        data.candidates[2].excluded = true;
        data.rooms = vec![room(1, 50, 50), room(2, 1, 1), room(3, 2, 2)];
        data.rooms[0].room_code = format!("{}?A", "长".repeat(31));
        data.rooms[1].room_code = format!("{}*B", "长".repeat(31));
        data.rooms[0].room_name = "=Large room".into();
        data.rooms[0].podium = "right".into();
        data.rooms[1].podium = "back".into();
        data.assignments = vec![placement(1, 1, 50, 50, false), placement(2, 2, 1, 1, false)];
        let data = detail(data).unwrap();
        let open = |bytes| -> Xlsx<_> { Xlsx::new(Cursor::new(bytes)).unwrap() };
        let mut all = open(workbook(&data, None, false, Some("en")).unwrap());
        let names = all.sheet_names();
        assert_eq!(names.len(), 6);
        assert_ne!(names[4], names[5]);
        for name in &names[4..] {
            assert!(name.encode_utf16().count() <= 31 && !name.contains(['?', '*']));
        }
        let roster = all.worksheet_range("Candidate Assignments").unwrap();
        let row = roster.rows().nth(1).unwrap();
        for (col, text) in [
            (0, "+Class"),
            (1, "0007"),
            (2, "=2+2"),
            (3, "-0001"),
            (5, "=Large room"),
        ] {
            assert_eq!(row[col], Data::String(text.into()));
        }
        assert!(all
            .worksheet_formula("Candidate Assignments")
            .unwrap()
            .is_empty());
        let door = all.worksheet_range("Room Door Signs").unwrap();
        assert_eq!(door.width(), 4);
        assert_eq!(door.height(), 3);
        assert!(!format!("{door:?}").contains("0007"));
        assert!(!format!("{door:?}").contains("=2+2"));
        assert!(!format!("{door:?}").contains("Empty"));
        let desk = all.worksheet_range("Desk Labels").unwrap();
        assert_eq!(desk.width(), 4);
        assert!(!format!("{desk:?}").contains("=2+2"));
        let grid = all.worksheet_range(&names[4]).unwrap();
        assert!(grid
            .rows()
            .flatten()
            .any(|cell| matches!(cell, Data::String(s) if s == "2451\n=2+2\n-0001\n+Class")));
        let mut full = open(workbook(&data, None, true, Some("en")).unwrap());
        let desk = full.worksheet_range("Desk Labels").unwrap();
        assert_eq!(desk.width(), 5);
        assert_eq!(desk.rows().nth(1).unwrap()[4], Data::String("=2+2".into()));
        assert!(!format!("{desk:?}").contains("0007"));
        let mut single = open(workbook(&data, Some(2), false, Some("en")).unwrap());
        assert_eq!(single.sheet_names(), ["Class Candidate Notice"]);
        let range = single.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(range.height(), 2);
        assert_eq!(
            range.rows().nth(1).unwrap()[2],
            Data::String("@Other".into())
        );
        assert!(!format!("{range:?}").contains("Excluded"));
        assert!(!format!("{range:?}").contains("0007"));
    }
}
