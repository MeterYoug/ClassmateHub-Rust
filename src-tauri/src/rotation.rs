use super::*;
use std::cmp::Reverse;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskmateHistory {
    pub first: i64,
    pub second: i64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationReference {
    pub previous_assignments: Vec<Assignment>,
    pub previous_back_student_ids: Vec<i64>,
    pub deskmate_history: Vec<DeskmateHistory>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotationComparisonStatus {
    Improved,
    NotImproved,
    NotComparable,
    Incomplete,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatedDeskmatePair {
    pub first_student_id: i64,
    pub second_student_id: i64,
    pub first_name: String,
    pub second_name: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotationReport {
    pub comparison_status: RotationComparisonStatus,
    pub seated_count: usize,
    pub total_students: usize,
    pub comparable_students: usize,
    pub changed_count: usize,
    pub unchanged_count: usize,
    pub unchanged_student_ids: Vec<i64>,
    pub consecutive_back_count: usize,
    pub consecutive_back_student_ids: Vec<i64>,
    pub repeated_deskmate_pairs: usize,
    pub repeated_deskmate_occurrences: u32,
    pub repeated_pairs: Vec<RepeatedDeskmatePair>,
    pub new_student_count: usize,
    pub baseline_soft_score: Option<u64>,
    pub current_soft_score: u64,
}

pub fn back_row_depths(snapshot: &Snapshot) -> BTreeSet<u16> {
    let depths: BTreeSet<_> = snapshot
        .positions
        .iter()
        .filter(|p| p.kind == CellKind::Seat)
        .map(|p| snapshot.depth(p))
        .collect();
    let count = depths.len();
    if count <= 1 {
        return BTreeSet::new();
    }
    depths
        .into_iter()
        .rev()
        .take(count.div_ceil(3).min(count / 2).max(1))
        .collect()
}

fn ordered_pair<T: Ord>(a: T, b: T) -> (T, T) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

pub fn deskmate_pairs(input: &Snapshot, assignments: &[Assignment]) -> BTreeSet<(i64, i64)> {
    let desks: HashMap<_, _> = input
        .positions
        .iter()
        .filter(|p| p.kind == CellKind::Seat && !p.desk.is_empty())
        .map(|p| (p.id, p.desk.as_str()))
        .collect();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for assignment in assignments {
        if let Some(desk) = desks.get(&assignment.position_id) {
            groups.entry(desk).or_default().push(assignment.student_id);
        }
    }
    let mut pairs = BTreeSet::new();
    for group in groups.values() {
        for (index, &first) in group.iter().enumerate() {
            for &second in &group[index + 1..] {
                if first != second {
                    pairs.insert(ordered_pair(first, second));
                }
            }
        }
    }
    pairs
}

impl RotationReport {
    fn objective(&self) -> (usize, u32, usize) {
        (
            self.consecutive_back_count,
            self.repeated_deskmate_occurrences,
            self.unchanged_count,
        )
    }
}

fn measure(
    engine: &Engine<'_>,
    assignments: &[Assignment],
    reference: &RotationReference,
    baseline: Option<u64>,
    ratings: &[Rating],
) -> RotationReport {
    let previous: HashMap<_, _> = reference
        .previous_assignments
        .iter()
        .map(|item| (item.student_id, item.position_id))
        .collect();
    let previous_back: BTreeSet<_> = reference
        .previous_back_student_ids
        .iter()
        .copied()
        .collect();
    let back = back_row_depths(engine.input);
    let pairs = deskmate_pairs(engine.input, assignments);
    let repeated_pairs: Vec<_> = reference
        .deskmate_history
        .iter()
        .filter(|item| item.count > 0 && pairs.contains(&(item.first, item.second)))
        .map(|item| RepeatedDeskmatePair {
            first_student_id: item.first,
            second_student_id: item.second,
            first_name: engine.input.students[engine.students[&item.first]]
                .name
                .clone(),
            second_name: engine.input.students[engine.students[&item.second]]
                .name
                .clone(),
            count: item.count,
        })
        .collect();
    let comparable_students = assignments
        .iter()
        .filter(|item| previous.contains_key(&item.student_id))
        .count();
    let mut unchanged_student_ids: Vec<_> = assignments
        .iter()
        .filter(|item| previous.get(&item.student_id) == Some(&item.position_id))
        .map(|item| item.student_id)
        .collect();
    unchanged_student_ids.sort_unstable();
    let mut consecutive_back_student_ids: Vec<_> = assignments
        .iter()
        .filter(|item| {
            previous_back.contains(&item.student_id)
                && back.contains(&engine.distance[engine.seat_ids[&item.position_id]])
        })
        .map(|item| item.student_id)
        .collect();
    consecutive_back_student_ids.sort_unstable();
    RotationReport {
        comparison_status: RotationComparisonStatus::NotComparable,
        seated_count: assignments.len(),
        total_students: engine.students.len(),
        comparable_students,
        changed_count: comparable_students - unchanged_student_ids.len(),
        unchanged_count: unchanged_student_ids.len(),
        unchanged_student_ids,
        consecutive_back_count: consecutive_back_student_ids.len(),
        consecutive_back_student_ids,
        repeated_deskmate_pairs: repeated_pairs.len(),
        repeated_deskmate_occurrences: repeated_pairs
            .iter()
            .fold(0_u32, |sum, pair| sum.saturating_add(pair.count)),
        repeated_pairs,
        new_student_count: assignments.len() - comparable_students,
        baseline_soft_score: baseline,
        current_soft_score: soft_total(ratings),
    }
}

pub fn evaluate_rotation(
    input: &Snapshot,
    assignments: &[Assignment],
    reference: &RotationReference,
    baseline: Option<u64>,
) -> Result<RotationReport, String> {
    let ratings = validate_placements(input, assignments, false)?;
    let engine = Engine::new(input)?;
    let mut report = measure(&engine, assignments, reference, baseline, &ratings);
    report.comparison_status = if assignments.len() < input.students.len() {
        RotationComparisonStatus::Incomplete
    } else if reference.previous_assignments.len() == input.students.len()
        && validate(input, &reference.previous_assignments).is_ok()
    {
        let previous = measure(
            &engine,
            &reference.previous_assignments,
            reference,
            None,
            &[],
        );
        if report.objective() < previous.objective() {
            RotationComparisonStatus::Improved
        } else {
            RotationComparisonStatus::NotImproved
        }
    } else {
        RotationComparisonStatus::NotComparable
    };
    Ok(report)
}

fn soft_total(ratings: &[Rating]) -> u64 {
    ratings.iter().map(|r| u64::from(r.score)).sum()
}

// Deriving Ord compares these fields in priority order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Objective {
    soft: Reverse<u64>,
    back: i64,
    repeats: i64,
    unchanged: i64,
    occupied_priority: i64,
}

struct RotationSearch<'a> {
    engine: Engine<'a>,
    was_back: Vec<bool>,
    previous_seats: Vec<Option<usize>>,
    back_seats: Vec<bool>,
    desk_group: Vec<Option<usize>>,
    desk_seats: Vec<Vec<usize>>,
    empty_priority: Vec<i64>,
    pair_history: HashMap<(usize, usize), i64>,
    preference_peers: Vec<Vec<usize>>,
}

impl<'a> RotationSearch<'a> {
    fn new(input: &'a Snapshot, reference: &RotationReference) -> Result<Self, String> {
        let engine = Engine::new(input)?;
        let mut previous_seats = vec![None; input.students.len()];
        for item in &reference.previous_assignments {
            if let Some(&student) = engine.students.get(&item.student_id) {
                previous_seats[student] = engine.seat_ids.get(&item.position_id).copied();
            }
        }
        let mut was_back = vec![false; input.students.len()];
        for id in &reference.previous_back_student_ids {
            if let Some(&student) = engine.students.get(id) {
                was_back[student] = true;
            }
        }
        let back = back_row_depths(input);
        let back_seats = engine
            .distance
            .iter()
            .map(|depth| back.contains(depth))
            .collect();
        let mut groups = BTreeMap::new();
        let mut desk_seats = Vec::<Vec<usize>>::new();
        let desk_group = engine
            .seats
            .iter()
            .enumerate()
            .map(|(index, seat)| {
                if seat.desk.is_empty() {
                    return None;
                }
                let group = *groups.entry(seat.desk.as_str()).or_insert_with(|| {
                    desk_seats.push(Vec::new());
                    desk_seats.len() - 1
                });
                desk_seats[group].push(index);
                Some(group)
            })
            .collect();
        let pair_history = reference
            .deskmate_history
            .iter()
            .filter_map(|item| {
                let first = *engine.students.get(&item.first)?;
                let second = *engine.students.get(&item.second)?;
                Some((ordered_pair(first, second), i64::from(item.count)))
            })
            .collect();
        let mut order: Vec<_> = (0..engine.seats.len()).collect();
        order.sort_by_key(|&seat| seat_empty_priority(&engine, seat));
        let mut empty_priority = vec![0; order.len()];
        for (rank, seat) in order.into_iter().enumerate() {
            empty_priority[seat] = rank as i64;
        }
        let mut preference_peers = vec![Vec::new(); input.students.len()];
        for &(first, second, weight) in &engine.preferred {
            if weight > 0 {
                preference_peers[first].push(second);
                preference_peers[second].push(first);
            }
        }
        Ok(Self {
            engine,
            was_back,
            previous_seats,
            back_seats,
            desk_group,
            desk_seats,
            empty_priority,
            pair_history,
            preference_peers,
        })
    }

    fn back_cost(&self, student: usize, seat: usize) -> i64 {
        i64::from(self.was_back[student] && self.back_seats[seat])
    }

    fn unchanged_cost(&self, student: usize, seat: usize) -> i64 {
        i64::from(self.previous_seats[student] == Some(seat))
    }

    fn pair_cost(
        &self,
        student: usize,
        group: Option<usize>,
        other: Option<usize>,
        occupants: &[Option<usize>],
    ) -> i64 {
        group
            .into_iter()
            .flat_map(|index| &self.desk_seats[index])
            .filter_map(|&seat| occupants[seat])
            .filter(|&peer| student != peer && other != Some(peer))
            .map(|peer| {
                self.pair_history
                    .get(&ordered_pair(student, peer))
                    .copied()
                    .unwrap_or(0)
            })
            .sum()
    }

    fn objective(
        &self,
        placements: &[Option<usize>],
        occupants: &[Option<usize>],
        soft: u64,
    ) -> Objective {
        let (mut back, mut repeats, mut unchanged, mut occupied_priority) = (0, 0, 0, 0);
        for (student, &seat) in placements.iter().enumerate() {
            let seat = seat.unwrap();
            back += self.back_cost(student, seat);
            repeats += self.pair_cost(student, self.desk_group[seat], None, occupants);
            unchanged += self.unchanged_cost(student, seat);
            occupied_priority += self.empty_priority[seat];
        }
        Objective {
            soft: Reverse(soft),
            back,
            repeats: repeats / 2,
            unchanged,
            occupied_priority,
        }
    }

    fn movement_cost(
        &self,
        student: usize,
        from: usize,
        to: usize,
        other: Option<usize>,
        occupants: &[Option<usize>],
    ) -> (i64, i64, i64) {
        let (old_group, new_group) = (self.desk_group[from], self.desk_group[to]);
        let repeats = if old_group == new_group {
            0
        } else {
            self.pair_cost(student, new_group, other, occupants)
                - self.pair_cost(student, old_group, other, occupants)
        };
        (
            self.back_cost(student, to) - self.back_cost(student, from),
            repeats,
            self.unchanged_cost(student, to) - self.unchanged_cost(student, from),
        )
    }

    fn soft_may_change(
        &self,
        student: usize,
        other: Option<usize>,
        from: usize,
        to: usize,
    ) -> bool {
        self.engine.input.soft_rules.iter().any(|rule| {
            rule.weight != 0
                && match rule.kind {
                    RuleKind::Vision | RuleKind::Height => {
                        self.engine.distance[from] != self.engine.distance[to]
                    }
                    RuleKind::Gender | RuleKind::Score | RuleKind::Discipline => true,
                }
        }) || (self.desk_group[from] != self.desk_group[to]
            && (!self.preference_peers[student].is_empty()
                || other.is_some_and(|s| !self.preference_peers[s].is_empty())))
    }

    fn solve(
        &self,
        baseline: &[Assignment],
        baseline_soft: u64,
        seed: u32,
    ) -> Result<Vec<Assignment>, String> {
        let mut best = self.engine.indices(baseline, false)?;
        let locked_placements = self.engine.indices(baseline, true)?;
        let locked: Vec<_> = locked_placements.iter().map(Option::is_some).collect();
        let movable: Vec<_> = (0..locked.len()).filter(|&i| !locked[i]).collect();
        if movable.is_empty() {
            return Ok(baseline.to_vec());
        }
        let allowed = vec![true; self.engine.seats.len()];
        let occupants_of = |placements: &[Option<usize>]| {
            let mut occupants = vec![None; allowed.len()];
            for (student, seat) in placements.iter().enumerate() {
                occupants[seat.unwrap()] = Some(student);
            }
            occupants
        };
        let mut best_score = self.objective(&best, &occupants_of(&best), baseline_soft);
        let mut random = u64::from(seed) + 1;
        let mut next = |range: usize| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random % range as u64) as usize
        };
        let score_work = self
            .engine
            .input
            .soft_rules
            .iter()
            .filter(|r| r.weight != 0)
            .count();
        let peer_work: usize = self.engine.peer_seats.iter().map(Vec::len).sum();
        let desk_work = self.desk_seats.iter().map(Vec::len).max().unwrap_or(0);
        let work = ((movable.len() + peer_work) * score_work
            + self.engine.preferred.len()
            + 4 * desk_work)
            .max(1);
        let iterations = (1_000_000 / work).clamp(200, 4500);
        for restart in 0..3 {
            let mut placements = best.clone();
            let mut soft = best_score.soft.0;
            let mut perturbations = if restart == 0 { 0_usize } else { 12 };
            if restart > 0 {
                let alternate_seed = next(u32::MAX as usize) as u32;
                if let Ok((candidate, ratings)) = solve_with_allowed_seats(
                    &self.engine,
                    &locked_placements,
                    &locked,
                    &allowed,
                    alternate_seed,
                ) {
                    let total = soft_total(&ratings);
                    if total >= baseline_soft {
                        placements = candidate;
                        soft = total;
                        perturbations = 0;
                    }
                }
            }
            let mut occupants = occupants_of(&placements);
            let mut score = self.objective(&placements, &occupants, soft);
            if score < best_score {
                best.clone_from(&placements);
                best_score = score;
            }
            for attempt in 0..iterations {
                let mut student = movable[next(movable.len())];
                let mut from = placements[student].unwrap();
                let mut to = next(allowed.len());
                if attempt % 3 != 0 {
                    if self.back_cost(student, from) == 0
                        && self.unchanged_cost(student, from) == 0
                        && self.pair_cost(student, self.desk_group[from], None, &occupants) == 0
                    {
                        student = movable[next(movable.len())];
                        from = placements[student].unwrap();
                    }
                    let alternative = next(allowed.len());
                    let priority = |seat: usize| {
                        (
                            seat == from || occupants[seat].is_some_and(|s| locked[s]),
                            self.back_cost(student, seat),
                            self.pair_cost(
                                student,
                                self.desk_group[seat],
                                occupants[seat],
                                &occupants,
                            ),
                        )
                    };
                    if priority(alternative) < priority(to) {
                        to = alternative;
                    }
                }
                let other = occupants[to];
                if from == to || other.is_some_and(|s| locked[s]) {
                    continue;
                }
                placements[student] = Some(to);
                if let Some(s) = other {
                    placements[s] = Some(from);
                }
                if self.engine.permits(student, to, &placements)
                    && other.is_none_or(|s| self.engine.permits(s, from, &placements))
                {
                    let soft = if self.soft_may_change(student, other, from, to) {
                        soft_total(&self.engine.ratings(&placements))
                    } else {
                        score.soft.0
                    };
                    if soft >= baseline_soft {
                        let (back, repeats, unchanged) =
                            self.movement_cost(student, from, to, other, &occupants);
                        let (other_back, other_repeats, other_unchanged) = other
                            .map_or((0, 0, 0), |s| {
                                self.movement_cost(s, to, from, Some(student), &occupants)
                            });
                        let empty = if other.is_none() {
                            self.empty_priority[to] - self.empty_priority[from]
                        } else {
                            0
                        };
                        let proposed = Objective {
                            soft: Reverse(soft),
                            back: score.back + back + other_back,
                            repeats: score.repeats + repeats + other_repeats,
                            unchanged: score.unchanged + unchanged + other_unchanged,
                            occupied_priority: score.occupied_priority + empty,
                        };
                        if proposed < score || perturbations > 0 {
                            perturbations = perturbations.saturating_sub(1);
                            score = proposed;
                            occupants[to] = Some(student);
                            occupants[from] = other;
                            if score < best_score {
                                best.clone_from(&placements);
                                best_score = score;
                            }
                            continue;
                        }
                    }
                }
                placements[student] = Some(from);
                if let Some(s) = other {
                    placements[s] = Some(to);
                }
            }
        }
        Ok(best
            .into_iter()
            .enumerate()
            .map(|(student, seat)| Assignment {
                student_id: self.engine.input.students[student].id,
                position_id: self.engine.seats[seat.unwrap()].id,
                locked: locked[student],
            })
            .collect())
    }
}

pub fn generate_rotation(
    input: &Snapshot,
    previous_locks: &[Assignment],
    reference: &RotationReference,
    seed: u32,
) -> Result<(Vec<Assignment>, Vec<Rating>, RotationReport), String> {
    let (baseline, ratings) = generate(input, previous_locks, seed)?;
    let baseline_soft = soft_total(&ratings);
    let search = RotationSearch::new(input, reference)?;
    let assignments = search.solve(&baseline, baseline_soft, seed)?;
    let ratings = validate(input, &assignments)?;
    let report = evaluate_rotation(input, &assignments, reference, Some(baseline_soft))?;
    if report.current_soft_score < baseline_soft {
        return Err("轮换方案的软规则评分低于普通排座底线".into());
    }
    Ok((assignments, ratings, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classroom(rows: u16, columns: u16, students: usize, desk_size: u16) -> Snapshot {
        Snapshot {
            snapshot_version: 1,
            engine_version: ENGINE_VERSION,
            class_id: 1,
            class_name: "合成班级".into(),
            classroom_id: 1,
            classroom_name: "合成教室".into(),
            exam_id: None,
            exam_name: None,
            rows,
            columns,
            podium_front: true,
            podium_side: None,
            use_score_levels: false,
            students: (1..=students)
                .map(|i| Student {
                    id: i as i64,
                    number: i.to_string(),
                    name: format!("合成学生 {i}"),
                    gender: Some(i % 2 == 0),
                    height_tenths: Some(1400 + i as u32 * 3),
                    poor_vision: i % 12 == 0,
                    discipline_attention: i % 7 == 0,
                    score_rank: Some(i as u32),
                    score_level: None,
                })
                .collect(),
            positions: (1..=rows)
                .flat_map(|row| {
                    (1..=columns).map(move |column| Position {
                        id: i64::from((row - 1) * columns + column),
                        row,
                        column,
                        kind: CellKind::Seat,
                        desk: format!("{row}:{}", (column - 1) / desk_size),
                    })
                })
                .collect(),
            front_rules: Vec::new(),
            soft_rules: Vec::new(),
            relations: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn assigned(seat_ids: &[i64], locked: bool) -> Vec<Assignment> {
        seat_ids
            .iter()
            .enumerate()
            .map(|(i, &position_id)| Assignment {
                student_id: i as i64 + 1,
                position_id,
                locked,
            })
            .collect()
    }

    fn historical_reference(input: &Snapshot, history: Vec<Vec<Assignment>>) -> RotationReference {
        let depths = back_row_depths(input);
        let back_seats: BTreeSet<_> = input
            .positions
            .iter()
            .filter(|p| p.kind == CellKind::Seat && depths.contains(&input.depth(p)))
            .map(|p| p.id)
            .collect();
        let mut counts = BTreeMap::new();
        for assignments in &history {
            for pair in deskmate_pairs(input, assignments) {
                *counts.entry(pair).or_insert(0) += 1;
            }
        }
        let previous_assignments = history.into_iter().next().unwrap();
        let previous_back_student_ids = previous_assignments
            .iter()
            .filter(|a| back_seats.contains(&a.position_id))
            .map(|a| a.student_id)
            .collect();
        RotationReference {
            previous_assignments,
            previous_back_student_ids,
            deskmate_history: counts
                .into_iter()
                .map(|((first, second), count)| DeskmateHistory {
                    first,
                    second,
                    count,
                })
                .collect(),
        }
    }

    #[test]
    fn rotation_back_depth_uses_distinct_valid_rows_from_each_podium() {
        let mut input = classroom(6, 6, 1, 2);
        for seat in &mut input.positions {
            if ![1, 3, 4, 6].contains(&seat.row) || ![1, 2, 4, 6].contains(&seat.column) {
                seat.kind = CellKind::Aisle;
            }
        }
        assert_eq!(back_row_depths(&input), BTreeSet::from([4, 6]));
        input.podium_front = false;
        assert_eq!(back_row_depths(&input), BTreeSet::from([4, 6]));
        input.podium_side = Some(PodiumSide::Left);
        assert_eq!(back_row_depths(&input), BTreeSet::from([4, 6]));
        input.podium_side = Some(PodiumSide::Right);
        assert_eq!(back_row_depths(&input), BTreeSet::from([5, 6]));
        input.positions.retain(|seat| seat.column == 4);
        assert!(back_row_depths(&input).is_empty());
        input.positions.clear();
        assert!(back_row_depths(&input).is_empty());
    }

    #[test]
    fn rotation_improves_back_rows_and_breaks_three_person_desks_without_soft_rules() {
        let input = classroom(3, 3, 6, 3);
        let prior = assigned(&[1, 2, 3, 7, 8, 9], false);
        let reference = historical_reference(&input, vec![prior.clone(), prior]);
        let expected = vec![(1, 2), (1, 3), (2, 3), (4, 5), (4, 6), (5, 6)];
        assert_eq!(
            reference
                .deskmate_history
                .iter()
                .map(|pair| (pair.first, pair.second))
                .collect::<Vec<_>>(),
            expected
        );
        assert!(reference
            .deskmate_history
            .iter()
            .all(|pair| pair.count == 2));
        let result = generate_rotation(&input, &[], &reference, 17).unwrap();
        assert_eq!(
            result,
            generate_rotation(&input, &[], &reference, 17).unwrap()
        );
        assert!(result.1.is_empty());
        let report = result.2;
        assert_eq!(report.comparison_status, RotationComparisonStatus::Improved);
        assert_eq!(report.consecutive_back_count, 0);
        assert!(report.repeated_deskmate_occurrences < 12);
        assert_eq!(report.changed_count, 6);
        assert_eq!(report.baseline_soft_score, Some(0));
    }

    #[test]
    fn rotation_soft_priority_keeps_preferred_deskmates_even_when_history_penalizes_them() {
        let mut input = classroom(2, 2, 3, 2);
        input.relations.push(Relation {
            first: 1,
            second: 2,
            kind: RelationKind::PreferDeskmate,
            weight: 100,
        });
        let prior = assigned(&[1, 2, 4], false);
        let reference = historical_reference(&input, vec![prior]);
        let ordinary = generate(&input, &[], 5).unwrap();
        let (assignments, ratings, report) = generate_rotation(&input, &[], &reference, 5).unwrap();
        assert_eq!(report.baseline_soft_score, Some(soft_total(&ordinary.1)));
        assert_eq!(soft_total(&ratings), 100);
        assert!(deskmate_pairs(&input, &assignments).contains(&(1, 2)));
        assert_eq!(report.repeated_deskmate_pairs, 1);
    }

    #[test]
    fn rotation_reports_all_locks_or_forced_placements_as_unimproved() {
        let mut input = classroom(2, 1, 1, 1);
        let mut prior = assigned(&[1], true);
        let reference = historical_reference(&input, vec![prior.clone()]);
        let result = generate_rotation(&input, &prior, &reference, 4).unwrap();
        assert_eq!(result.0, prior);
        assert_eq!(
            result.2.comparison_status,
            RotationComparisonStatus::NotImproved
        );
        prior[0].locked = false;
        input.front_rules.push(FrontRule {
            name: "合成前排规则".into(),
            student: 1,
            rows: 1,
        });
        let result = generate_rotation(&input, &prior, &reference, 4).unwrap();
        assert_eq!(result.0, prior);
        assert_eq!(
            result.2.comparison_status,
            RotationComparisonStatus::NotImproved
        );
        prior[0].position_id = 2;
        prior[0].locked = true;
        assert!(generate_rotation(&input, &prior, &reference, 4)
            .unwrap_err()
            .starts_with("锁座冲突："));
    }

    #[test]
    fn rotation_can_take_an_empty_seat_outside_the_ordinary_candidate_pool() {
        let input = classroom(2, 2, 1, 1);
        let prior = assigned(&[1], false);
        let reference = historical_reference(&input, vec![prior.clone()]);
        assert_eq!(generate(&input, &[], 11).unwrap().0, prior);
        let (placements, _, report) = generate_rotation(&input, &[], &reference, 11).unwrap();
        assert_eq!(placements, assigned(&[2], false));
        assert_eq!(report.changed_count, 1);
        assert_eq!(report.comparison_status, RotationComparisonStatus::Improved);
    }

    #[test]
    fn rotation_reports_partial_and_changed_rosters_layouts_and_rules() {
        let input = classroom(2, 3, 3, 3);
        let prior = assigned(&[1, 4, 5], false);
        let reference = historical_reference(&input, vec![prior.clone()]);
        let partial = evaluate_rotation(&input, &prior[..2], &reference, None).unwrap();
        assert_eq!(
            partial.comparison_status,
            RotationComparisonStatus::Incomplete
        );
        assert_eq!((partial.seated_count, partial.total_students), (2, 3));
        let mut changed = input.clone();
        changed.students[2].id = 4;
        changed.positions[0].kind = CellKind::Unavailable;
        let (_, _, report) = generate_rotation(&changed, &[], &reference, 7).unwrap();
        assert_eq!(
            report.comparison_status,
            RotationComparisonStatus::NotComparable
        );
        assert_eq!(
            (report.comparable_students, report.new_student_count),
            (2, 1)
        );
        assert!(!report.unchanged_student_ids.contains(&1));
        let mut removed = input.clone();
        removed.students.pop();
        assert_eq!(
            generate_rotation(&removed, &[], &reference, 7)
                .unwrap()
                .2
                .comparison_status,
            RotationComparisonStatus::NotComparable
        );
        let mut added = input.clone();
        let mut student = added.students[0].clone();
        student.id = 4;
        added.students.push(student);
        assert_eq!(
            generate_rotation(&added, &[], &reference, 7)
                .unwrap()
                .2
                .comparison_status,
            RotationComparisonStatus::NotComparable
        );
        let mut rules_only = input;
        rules_only.front_rules.push(FrontRule {
            name: "新增前排规则".into(),
            student: 2,
            rows: 1,
        });
        assert_eq!(
            generate_rotation(&rules_only, &[], &reference, 7)
                .unwrap()
                .2
                .comparison_status,
            RotationComparisonStatus::NotComparable
        );
    }

    #[test]
    fn rotation_benchmark_sixty_students() {
        use std::time::Instant;

        let mut input = classroom(8, 9, 60, 3);
        input.soft_rules = [
            RuleKind::Vision,
            RuleKind::Height,
            RuleKind::Gender,
            RuleKind::Score,
            RuleKind::Discipline,
        ]
        .into_iter()
        .map(|kind| SoftRule {
            name: format!("{kind:?}"),
            kind,
            weight: 100,
        })
        .collect();
        for first in (1..60).step_by(3) {
            let kind = match first % 2 {
                0 => RelationKind::NotAdjacent,
                _ => RelationKind::PreferDeskmate,
            };
            input.relations.push(Relation {
                first,
                second: first + 1,
                kind,
                weight: 100,
            });
        }
        let history: Vec<_> = (1..=6)
            .map(|seed| generate(&input, &[], seed).unwrap().0)
            .collect();
        let history_started = Instant::now();
        let reference = historical_reference(&input, history);
        let history_elapsed = history_started.elapsed();
        let locks: Vec<_> = reference
            .previous_assignments
            .iter()
            .take(4)
            .map(|item| Assignment {
                locked: true,
                ..*item
            })
            .collect();
        let mut timings = Vec::new();
        for seed in [7, 29, 61, 82, 103] {
            let started = Instant::now();
            let (fallback, ratings) = generate(&input, &locks, seed).unwrap();
            let baseline = soft_total(&ratings);
            let ordinary = started.elapsed();
            let preprocess_started = Instant::now();
            let search = RotationSearch::new(&input, &reference).unwrap();
            let preprocess = preprocess_started.elapsed();
            let solve_started = Instant::now();
            let result = search.solve(&fallback, baseline, seed).unwrap();
            let solve = solve_started.elapsed();
            let total_started = Instant::now();
            let (generated, _, report) =
                generate_rotation(&input, &locks, &reference, seed).unwrap();
            let total = total_started.elapsed();
            assert_eq!(generated, result);
            assert!(report.current_soft_score >= baseline);
            assert!(locks.iter().all(|lock| result.contains(lock)));
            assert_eq!(report.total_students, 60);
            assert_eq!(report.seated_count, 60);
            timings.push((ordinary, preprocess, solve, total));
        }
        eprintln!("60 students, 72 seats, 6 historical plans, 20 relations, 5 soft rules, 4 locks. History aggregation: {history_elapsed:.3?}");
        for (ordinary, preprocess, solve, total) in timings {
            eprintln!("ordinary: {ordinary:.3?}, preprocess: {preprocess:.3?}, solve: {solve:.3?}, full generation: {total:.3?}");
        }
    }
}
