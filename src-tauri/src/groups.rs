use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{Runtime, State, WebviewWindow};

use crate::{localization::dialog_text, plan_export, Database};

const SEARCH_BUDGET: usize = 150_000;
const IMPOSSIBLE: &str = "当前条件无解，请调整组数或取消关系约束";
const BUDGET_EXHAUSTED: &str = "本次未找到可行结果，请更换种子或调整条件";

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

#[derive(Clone, Serialize)]
struct Student {
    id: i64,
    student_no: String,
    name: String,
    gender: String,
    score_level: String,
    discipline: String,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum RelationKind {
    AvoidPair,
    PreferPair,
}

#[derive(Clone, Serialize)]
struct Relation {
    first: i64,
    second: i64,
    kind: RelationKind,
}

#[derive(Serialize)]
pub struct Inputs {
    students: Vec<Student>,
    relations: Vec<Relation>,
    avoid_pair_count: usize,
    prefer_pair_count: usize,
}

fn inputs(db: &Connection, class_id: i64) -> Result<Inputs, String> {
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM seat_class WHERE id=?)",
            [class_id],
            |row| row.get(0),
        )
        .map_err(error)?;
    if !exists {
        return Err("班级不存在".into());
    }
    let mut query = db
        .prepare(
            "SELECT id,student_no,name,gender,score_level,discipline
        FROM seat_student WHERE class_id=? AND active=1 ORDER BY id",
        )
        .map_err(error)?;
    let students = query
        .query_map([class_id], |row| {
            Ok(Student {
                id: row.get(0)?,
                student_no: row.get(1)?,
                name: row.get(2)?,
                gender: row.get(3)?,
                score_level: row.get(4)?,
                discipline: row.get(5)?,
            })
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let mut query = db.prepare("SELECT DISTINCT min(r.student_id,r.other_student_id), max(r.student_id,r.other_student_id),
        CASE WHEN r.kind IN ('PREFER_DESKMATE','prefer_desk') THEN 1 ELSE 0 END
        FROM seat_student_relation r
        JOIN seat_student a ON a.id=r.student_id AND a.class_id=r.class_id AND a.active=1
        JOIN seat_student b ON b.id=r.other_student_id AND b.class_id=r.class_id AND b.active=1
        WHERE r.class_id=? AND r.active=1
          AND r.kind IN ('NOT_DESKMATE','NOT_ADJACENT','PREFER_DESKMATE','no_desk','no_adjacent','prefer_desk')
        ORDER BY 1,2,3").map_err(error)?;
    let relations = query
        .query_map([class_id], |row| {
            Ok(Relation {
                first: row.get(0)?,
                second: row.get(1)?,
                kind: if row.get::<_, bool>(2)? {
                    RelationKind::PreferPair
                } else {
                    RelationKind::AvoidPair
                },
            })
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let avoid_pair_count = relations
        .iter()
        .filter(|relation| matches!(relation.kind, RelationKind::AvoidPair))
        .count();
    let prefer_pair_count = relations.len() - avoid_pair_count;
    Ok(Inputs {
        students,
        relations,
        avoid_pair_count,
        prefer_pair_count,
    })
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Random,
    Balanced,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Sizing {
    ByCount { group_count: usize },
    ByMaxSize { max_size: usize },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Seed {
    Number(u64),
    Text(String),
}

impl Seed {
    fn value(&self) -> Result<u64, String> {
        match self {
            Self::Number(value) => Ok(*value),
            Self::Text(value) => value
                .parse()
                .map_err(|_| "随机种子须为 0 至 18446744073709551615 的整数".into()),
        }
    }
}

#[derive(Deserialize)]
pub struct Request {
    class_id: i64,
    mode: Mode,
    sizing: Sizing,
    seed: Seed,
    #[serde(default)]
    balance_gender: bool,
    #[serde(default)]
    balance_score_level: bool,
    #[serde(default)]
    spread_discipline: bool,
    #[serde(default)]
    apply_relations: bool,
}

#[derive(Serialize)]
struct Group {
    name: String,
    member_ids: Vec<i64>,
    leader_id: Option<i64>,
}

#[derive(Serialize)]
struct GroupStats {
    count: usize,
    gender: BTreeMap<&'static str, usize>,
    score_level: BTreeMap<&'static str, usize>,
    discipline: BTreeMap<&'static str, usize>,
}

#[derive(Serialize)]
struct Stats {
    groups: Vec<GroupStats>,
    avoid_pairs_satisfied: usize,
    avoid_pair_count: usize,
    prefer_pairs_satisfied: usize,
    prefer_pair_count: usize,
}

#[derive(Serialize)]
pub struct ResultGroups {
    groups: Vec<Group>,
    stats: Stats,
    seed: String,
    max_group_size: Option<usize>,
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }

    fn index(&mut self, length: usize) -> usize {
        (self.next() % length as u64) as usize
    }

    fn shuffle<T>(&mut self, values: &mut [T]) {
        for index in (1..values.len()).rev() {
            values.swap(index, self.index(index + 1));
        }
    }
}

fn attribute_indices(student: &Student) -> [Option<usize>; 3] {
    let gender = match student.gender.as_str() {
        "男" => Some(0),
        "女" => Some(1),
        _ => None,
    };
    let level = match student.score_level.as_str() {
        "A" => Some(2),
        "B" => Some(3),
        "C" => Some(4),
        "D" => Some(5),
        "E" => Some(6),
        _ => None,
    };
    let discipline = match student.discipline.as_str() {
        "关注" => Some(7),
        "重点关注" => Some(8),
        _ => None,
    };
    [gender, level, discipline]
}

fn fits(neighbors: &[usize], student: usize, group: usize, assignment: &[usize]) -> bool {
    neighbors
        .iter()
        .all(|&other| other == student || assignment[other] != group)
}

fn feasible(
    order: &[usize],
    groups: &mut [Vec<usize>],
    capacities: &[usize],
    avoid: &[Vec<usize>],
    mut budget: usize,
) -> Result<Vec<usize>, String> {
    let mut assignment = vec![usize::MAX; order.len()];
    if groups.len() == order.len() || avoid.iter().all(Vec::is_empty) {
        let mut remaining = order.iter().copied();
        for (group, &capacity) in capacities.iter().enumerate() {
            for student in remaining.by_ref().take(capacity) {
                groups[group].push(student);
                assignment[student] = group;
            }
        }
        return Ok(assignment);
    }

    // Iterative backtracking keeps large classes off the call stack. Empty groups
    // of equal capacity are interchangeable until any member is assigned.
    let mut next_group = vec![0; order.len()];
    let mut depth = 0;
    loop {
        if depth == order.len() {
            return Ok(assignment);
        }
        let student = order[depth];
        let mut placed = false;
        while next_group[depth] < groups.len() {
            let group = next_group[depth];
            next_group[depth] += 1;
            budget = budget.checked_sub(1).ok_or(BUDGET_EXHAUSTED)?;
            if groups[group].len() == capacities[group]
                || (groups[group].is_empty()
                    && (0..group).any(|other| {
                        groups[other].is_empty() && capacities[other] == capacities[group]
                    }))
                || !fits(&avoid[student], student, group, &assignment)
            {
                continue;
            }
            groups[group].push(student);
            assignment[student] = group;
            depth += 1;
            placed = true;
            break;
        }
        if placed {
            continue;
        }
        if depth == 0 {
            return Err(IMPOSSIBLE.into());
        }
        next_group[depth] = 0;
        depth -= 1;
        let previous = order[depth];
        groups[assignment[previous]].pop();
        assignment[previous] = usize::MAX;
    }
}

fn counts(students: &[Student], members: &[usize]) -> [i64; 9] {
    let mut counts = [0; 9];
    for &member in members {
        for index in attribute_indices(&students[member]).into_iter().flatten() {
            counts[index] += 1;
        }
    }
    counts
}

fn penalty(counts: &[i64; 9], request: &Request) -> i64 {
    if !matches!(request.mode, Mode::Balanced) {
        return 0;
    }
    let sum_squares = |values: &[i64]| values.iter().map(|value| value * value).sum::<i64>();
    let mut result = 0;
    if request.balance_gender {
        result += sum_squares(&counts[..2]);
    }
    if request.balance_score_level {
        result += sum_squares(&counts[2..7]);
    }
    if request.spread_discipline {
        let attention = counts[7] + counts[8];
        result += attention * attention + counts[8] * counts[8];
    }
    result
}

fn optimize(
    students: &[Student],
    request: &Request,
    avoid: &[Vec<usize>],
    prefer: &[Vec<usize>],
    groups: &mut [Vec<usize>],
    assignment: &mut [usize],
    random: &mut Random,
) {
    let balance = matches!(request.mode, Mode::Balanced)
        && (request.balance_gender || request.balance_score_level || request.spread_discipline);
    if groups.len() < 2 || (!balance && prefer.iter().all(Vec::is_empty)) {
        return;
    }
    let mut totals: Vec<_> = groups
        .iter()
        .map(|members| counts(students, members))
        .collect();
    let mut cost: i64 = totals.iter().map(|total| penalty(total, request)).sum();
    for (student, neighbors) in prefer.iter().enumerate() {
        cost -= neighbors
            .iter()
            .filter(|&&other| student < other && assignment[student] == assignment[other])
            .count() as i64;
    }
    let mut best_cost = cost;
    let mut best_groups = groups.to_vec();
    let mut best_assignment = assignment.to_vec();
    for _ in 0..students.len().saturating_mul(100).min(30_000) {
        let a = random.index(students.len());
        let b = random.index(students.len());
        let (ga, gb) = (assignment[a], assignment[b]);
        if ga == gb
            || avoid[a]
                .iter()
                .any(|&other| other != b && assignment[other] == gb)
            || avoid[b]
                .iter()
                .any(|&other| other != a && assignment[other] == ga)
        {
            continue;
        }
        let mut next_a = totals[ga];
        let mut next_b = totals[gb];
        for index in attribute_indices(&students[a]).into_iter().flatten() {
            next_a[index] -= 1;
            next_b[index] += 1;
        }
        for index in attribute_indices(&students[b]).into_iter().flatten() {
            next_a[index] += 1;
            next_b[index] -= 1;
        }
        let before = penalty(&totals[ga], request) + penalty(&totals[gb], request);
        let after = penalty(&next_a, request) + penalty(&next_b, request);
        let pair_gain = |student: usize, swapped: usize, from: usize, to: usize| {
            prefer[student]
                .iter()
                .filter(|&&other| other != swapped)
                .map(|&other| {
                    i64::from(assignment[other] == to) - i64::from(assignment[other] == from)
                })
                .sum::<i64>()
        };
        let delta = after - before - pair_gain(a, b, ga, gb) - pair_gain(b, a, gb, ga);
        // Small, seeded uphill steps escape local minima. Retain the best
        // feasible result, with every proposed exchange checked above.
        if delta > 0 && (delta > 4 || random.index(16) != 0) {
            continue;
        }
        *groups[ga].iter_mut().find(|member| **member == a).unwrap() = b;
        *groups[gb].iter_mut().find(|member| **member == b).unwrap() = a;
        assignment.swap(a, b);
        totals[ga] = next_a;
        totals[gb] = next_b;
        cost += delta;
        if cost < best_cost {
            best_cost = cost;
            best_groups.clone_from_slice(groups);
            best_assignment.copy_from_slice(assignment);
        }
    }
    groups.clone_from_slice(&best_groups);
    assignment.copy_from_slice(&best_assignment);
}

fn generate(mut inputs: Inputs, request: &Request, budget: usize) -> Result<ResultGroups, String> {
    let seed = request.seed.value()?;
    let mut random = Random(seed);
    inputs.students.sort_by_key(|student| student.id);
    let number = inputs.students.len();
    if number == 0 {
        return Err("当前班级没有在用学生".into());
    }
    let (group_count, max_group_size) = match request.sizing {
        Sizing::ByCount { group_count } if group_count > 0 => (group_count, None),
        Sizing::ByMaxSize { max_size } if max_size > 0 => {
            (number.div_ceil(max_size), Some(max_size))
        }
        _ => return Err("组数或每组人数必须为正整数".into()),
    };
    if group_count > number {
        return Err("组数不能超过在用学生人数".into());
    }
    let mut capacities: Vec<_> = (0..group_count)
        .map(|index| number / group_count + usize::from(index < number % group_count))
        .collect();
    random.shuffle(&mut capacities);
    let mut members = vec![Vec::new(); group_count];
    let by_id: HashMap<_, _> = inputs
        .students
        .iter()
        .enumerate()
        .map(|(index, student)| (student.id, index))
        .collect();
    let mut hard = BTreeSet::new();
    let mut soft = BTreeSet::new();
    if request.apply_relations {
        for relation in &inputs.relations {
            let (Some(&first), Some(&second)) =
                (by_id.get(&relation.first), by_id.get(&relation.second))
            else {
                continue;
            };
            if first == second {
                continue;
            }
            let pair = (first.min(second), first.max(second));
            match relation.kind {
                RelationKind::AvoidPair => hard.insert(pair),
                RelationKind::PreferPair => soft.insert(pair),
            };
        }
    }
    let adjacency = |pairs: &BTreeSet<(usize, usize)>| {
        let mut matrix = vec![Vec::new(); number];
        for &(a, b) in pairs {
            matrix[a].push(b);
            matrix[b].push(a);
        }
        matrix
    };
    let avoid = adjacency(&hard);
    let prefer = adjacency(&soft);
    let mut order: Vec<_> = (0..number).collect();
    random.shuffle(&mut order);
    order.sort_by_key(|&student| std::cmp::Reverse(avoid[student].len()));
    let mut assignment = feasible(&order, &mut members, &capacities, &avoid, budget)?;
    optimize(
        &inputs.students,
        request,
        &avoid,
        &prefer,
        &mut members,
        &mut assignment,
        &mut random,
    );

    let stats = Stats {
        groups: members
            .iter()
            .map(|members| {
                let [male, female, a, b, c, d, e, attention, priority] =
                    counts(&inputs.students, members).map(|count| count as usize);
                let normal = members
                    .iter()
                    .filter(|&&index| inputs.students[index].discipline == "正常")
                    .count();
                GroupStats {
                    count: members.len(),
                    gender: BTreeMap::from([("男", male), ("女", female)]),
                    score_level: BTreeMap::from([("A", a), ("B", b), ("C", c), ("D", d), ("E", e)]),
                    discipline: BTreeMap::from([
                        ("正常", normal),
                        ("关注", attention),
                        ("重点关注", priority),
                    ]),
                }
            })
            .collect(),
        avoid_pairs_satisfied: hard
            .iter()
            .filter(|&&(a, b)| assignment[a] != assignment[b])
            .count(),
        avoid_pair_count: hard.len(),
        prefer_pairs_satisfied: soft
            .iter()
            .filter(|&&(a, b)| assignment[a] == assignment[b])
            .count(),
        prefer_pair_count: soft.len(),
    };
    let groups = members
        .into_iter()
        .enumerate()
        .map(|(index, members)| Group {
            name: format!("第 {} 组", index + 1),
            member_ids: members
                .into_iter()
                .map(|student| inputs.students[student].id)
                .collect(),
            leader_id: None,
        })
        .collect();
    Ok(ResultGroups {
        groups,
        stats,
        seed: seed.to_string(),
        max_group_size,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportGroup {
    name: String,
    members: Vec<ExportMember>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportMember {
    display_name: String,
    is_leader: bool,
}

pub(crate) fn workbook(groups: &[ExportGroup], locale: Option<&str>) -> Result<Vec<u8>, String> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_column_width(0, 24).map_err(error)?;
    sheet.set_column_width(1, 28).map_err(error)?;
    sheet.set_column_width(2, 14).map_err(error)?;
    let header = rust_xlsxwriter::Format::new()
        .set_bold()
        .set_background_color(0xDCECE5);
    for (column, title) in ["小组名称", "成员姓名", "组长"].into_iter().enumerate() {
        sheet
            .write_string_with_format(0, column as u16, dialog_text(locale, title), &header)
            .map_err(error)?;
    }
    let mut row = 1;
    for group in groups {
        if group.members.is_empty() {
            sheet.write_string(row, 0, &group.name).map_err(error)?;
            row += 1;
        }
        for member in &group.members {
            sheet.write_string(row, 0, &group.name).map_err(error)?;
            sheet
                .write_string(row, 1, &member.display_name)
                .map_err(error)?;
            if member.is_leader {
                sheet
                    .write_string(row, 2, dialog_text(locale, "组长"))
                    .map_err(error)?;
            }
            row += 1;
        }
    }
    workbook.save_to_buffer().map_err(error)
}

#[tauri::command]
pub fn list_group_inputs(database: State<'_, Database>, class_id: i64) -> Result<Inputs, String> {
    inputs(&*database.connection()?, class_id)
}

#[tauri::command]
pub async fn generate_groups<R: Runtime>(
    app: tauri::AppHandle<R>,
    database: State<'_, Database>,
    request: Request,
) -> Result<ResultGroups, String> {
    let input = inputs(&*database.connection()?, request.class_id)?;
    let result =
        tauri::async_runtime::spawn_blocking(move || generate(input, &request, SEARCH_BUDGET))
            .await
            .map_err(error)??;
    crate::app_lock::ensure_unlocked(&app)?;
    Ok(result)
}

#[tauri::command]
pub async fn export_groups<R: Runtime>(
    window: WebviewWindow<R>,
    class_name: String,
    groups: Vec<ExportGroup>,
    locale: Option<String>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let locale = locale.as_deref();
        let title = dialog_text(locale, "另存为课堂分组表");
        let default = dialog_text(locale, "课堂分组.xlsx");
        let safe_name: String = class_name
            .chars()
            .filter(|character| !character.is_control() && !r#"<>:"/\|?*"#.contains(*character))
            .take(80)
            .collect();
        let filename = if safe_name.trim().is_empty() {
            default.into()
        } else {
            format!("{}-{default}", safe_name.trim())
        };
        plan_export::save_export(
            &window,
            &workbook(&groups, locale)?,
            "xlsx",
            title,
            &filename,
        )
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use calamine::{Data, Reader, Xlsx};
    use serde_json::json;
    use std::io::Cursor;

    use super::*;

    fn fixture() -> Inputs {
        Inputs {
            students: (0..12)
                .rev()
                .map(|id| Student {
                    id,
                    student_no: format!("{}{:02}", "000", id),
                    name: format!("学生 {id}"),
                    gender: if id < 6 { "男" } else { "女" }.into(),
                    score_level: if id % 2 == 0 { "A" } else { "B" }.into(),
                    discipline: if id < 3 { "关注" } else { "正常" }.into(),
                })
                .collect(),
            relations: vec![
                Relation {
                    first: 0,
                    second: 1,
                    kind: RelationKind::AvoidPair,
                },
                Relation {
                    first: 1,
                    second: 2,
                    kind: RelationKind::AvoidPair,
                },
                Relation {
                    first: 2,
                    second: 0,
                    kind: RelationKind::AvoidPair,
                },
                Relation {
                    first: 8,
                    second: 4,
                    kind: RelationKind::PreferPair,
                },
            ],
            avoid_pair_count: 3,
            prefer_pair_count: 1,
        }
    }

    fn request() -> Request {
        serde_json::from_value(json!({
            "class_id": 1, "mode": "balanced", "sizing": { "kind": "by_max_size", "max_size": 4 },
            "seed": "18446744073709551615", "balance_gender": true, "balance_score_level": true,
            "spread_discipline": true, "apply_relations": true,
        }))
        .unwrap()
    }

    #[test]
    fn groups_are_stable_under_source_order_and_balance_all_enabled_attributes() {
        let request = request();
        let result = generate(fixture(), &request, SEARCH_BUDGET).unwrap();
        let mut reordered = fixture();
        reordered.students.reverse();
        reordered.relations.reverse();
        assert_eq!(
            json!(result),
            json!(generate(reordered, &request, SEARCH_BUDGET).unwrap())
        );
        assert_eq!(result.seed, u64::MAX.to_string());
        assert_eq!(result.max_group_size, Some(4));
        assert_eq!(result.stats.avoid_pairs_satisfied, 3);
        assert_eq!(result.stats.prefer_pairs_satisfied, 1);
        assert_eq!(
            result
                .groups
                .iter()
                .flat_map(|group| group.member_ids.iter())
                .copied()
                .collect::<BTreeSet<_>>(),
            (0..12).collect()
        );
        for stat in result.stats.groups {
            assert_eq!(
                (
                    stat.count,
                    stat.gender["男"],
                    stat.gender["女"],
                    stat.score_level["A"],
                    stat.discipline["关注"]
                ),
                (4, 2, 2, 2, 1)
            );
        }
    }

    #[test]
    fn impossible_and_exhausted_search_have_distinct_outcomes_and_relation_default_is_off() {
        let mut request = request();
        request.sizing = Sizing::ByCount { group_count: 2 };
        assert_eq!(
            generate(fixture(), &request, SEARCH_BUDGET).err().unwrap(),
            IMPOSSIBLE
        );
        assert_eq!(
            generate(fixture(), &request, 0).err().unwrap(),
            BUDGET_EXHAUSTED
        );
        let request: Request = serde_json::from_value(json!({
            "class_id": 1, "mode": "random", "sizing": { "kind": "by_max_size", "max_size": 5 }, "seed": 42,
        })).unwrap();
        assert!(!request.apply_relations);
        let result = generate(fixture(), &request, 0).unwrap();
        assert_eq!(result.stats.avoid_pair_count, 0);
        assert_eq!(
            result
                .stats
                .groups
                .iter()
                .map(|stat| stat.count)
                .collect::<Vec<_>>(),
            [4, 4, 4]
        );
        for group_count in [0, 13] {
            let mut invalid = self::request();
            invalid.sizing = Sizing::ByCount { group_count };
            assert!(generate(fixture(), &invalid, SEARCH_BUDGET).is_err());
        }
    }

    #[test]
    fn workbook_uses_only_the_export_whitelist_and_writes_formula_like_names_as_text() {
        let groups: Vec<ExportGroup> = serde_json::from_value(json!([
            { "name": "=1+1", "members": [{ "display_name": "=SUM(A1)", "is_leader": true }] }
        ]))
        .unwrap();
        assert!(serde_json::from_value::<ExportGroup>(json!({
            "name": "Group", "members": [{ "display_name": "A", "is_leader": false, "student_no": "0012" }]
        })).is_err());
        let mut book = Xlsx::new(Cursor::new(workbook(&groups, Some("en")).unwrap())).unwrap();
        let range = book.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(range.width(), 3);
        assert_eq!(range.get((1, 0)), Some(&Data::String("=1+1".into())));
        assert_eq!(range.get((1, 1)), Some(&Data::String("=SUM(A1)".into())));
        assert_eq!(
            range.get((1, 2)),
            Some(&Data::String("Group leader".into()))
        );
        assert!(book.worksheet_formula("Sheet1").unwrap().is_empty());
    }
}
