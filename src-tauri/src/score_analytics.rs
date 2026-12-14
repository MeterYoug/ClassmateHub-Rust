use crate::scores::{ScoreDetail, Subject};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Result<T> = std::result::Result<T, String>;

fn db_error(error: rusqlite::Error) -> String {
    error.to_string()
}

#[derive(Clone, Serialize, Debug)]
pub struct ReviewStudent {
    pub(crate) student_id: i64,
    pub(crate) student_no: String,
    pub(crate) name: String,
    pub(crate) active: bool,
}

fn read_student(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewStudent> {
    Ok(ReviewStudent {
        student_id: row.get(0)?,
        student_no: row.get(1)?,
        name: row.get(2)?,
        active: row.get(3)?,
    })
}

pub fn list_review_students(db: &Connection, class_id: i64) -> Result<Vec<ReviewStudent>> {
    let mut query = db
        .prepare(
            "SELECT s.id,s.student_no,s.name,s.active FROM seat_student s
         WHERE s.class_id=?1 AND (s.active=1 OR s.id IN (
           SELECT t.student_id FROM seat_student_score t WHERE t.class_id=?1
         )) ORDER BY s.student_no,s.id",
        )
        .map_err(db_error)?;
    let rows = query
        .query_map([class_id], read_student)
        .map_err(db_error)?;
    rows.collect::<std::result::Result<_, _>>()
        .map_err(db_error)
}

pub(crate) struct ReviewExam {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) date: String,
    pub(crate) rank_grading: bool,
    pub(crate) subjects: Vec<Subject>,
    pub(crate) scores: HashMap<i64, ExamScore>,
}

pub(crate) struct ExamScore {
    pub(crate) total_score: Option<i64>,
    pub(crate) total_rank: Option<i64>,
    pub(crate) total_grade: Option<String>,
    pub(crate) details: HashMap<i64, ScoreDetail>,
}

pub(crate) struct ReviewData {
    pub(crate) students: Vec<ReviewStudent>,
    pub(crate) exams: BTreeMap<i64, ReviewExam>,
}

impl ReviewData {
    // Each query is issued once for either the selected exams or the entire class.
    // A read transaction keeps the roster, marks and exam configuration consistent.
    fn load(db: &Connection, class_id: i64, exam_ids: Option<[i64; 2]>) -> Result<Self> {
        let tx = db.unchecked_transaction().map_err(db_error)?;
        Self::load_in_tx(&tx, class_id, exam_ids)
    }

    pub(crate) fn load_in_tx(db: &Connection, class_id: i64, exam_ids: Option<[i64; 2]>) -> Result<Self> {
        let students = list_review_students(db, class_id)?;
        let first = exam_ids.map(|ids| ids[0]);
        let second = exam_ids.map(|ids| ids[1]);
        let selection = params![class_id, first, second];

        let mut query = db
            .prepare(
                "SELECT id,name,exam_date,rank_grading FROM seat_exam
             WHERE class_id=?1 AND (?2 IS NULL OR id IN (?2,?3))",
            )
            .map_err(db_error)?;
        let mut exams = query
            .query_map(selection, |row| {
                let id = row.get(0)?;
                Ok((
                    id,
                    ReviewExam {
                        id,
                        name: row.get(1)?,
                        date: row.get(2)?,
                        rank_grading: row.get(3)?,
                        subjects: Vec::new(),
                        scores: HashMap::new(),
                    },
                ))
            })
            .map_err(db_error)?
            .collect::<std::result::Result<BTreeMap<_, _>, _>>()
            .map_err(db_error)?;

        let mut query = db
            .prepare(
                "SELECT u.exam_id,u.id,u.name,u.full_score,u.counts_toward_total
             FROM seat_exam_subject u JOIN seat_exam e ON e.id=u.exam_id
             WHERE e.class_id=?1 AND (?2 IS NULL OR e.id IN (?2,?3))
             ORDER BY u.sort_order,u.id",
            )
            .map_err(db_error)?;
        let mut rows = query.query(selection).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let exam_id: i64 = row.get(0).map_err(db_error)?;
            exams
                .get_mut(&exam_id)
                .ok_or_else(|| "成绩数据不完整：存在关联缺失的考试科目记录".to_string())?
                .subjects
                .push(Subject {
                    id: row.get(1).map_err(db_error)?,
                    name: row.get(2).map_err(db_error)?,
                    full_score: row.get(3).map_err(db_error)?,
                    counts_toward_total: row.get(4).map_err(db_error)?,
                });
        }

        let mut query = db.prepare(
            "SELECT exam_id,student_id,total_score,total_rank,total_grade FROM seat_student_score
             WHERE class_id=?1 AND (?2 IS NULL OR exam_id IN (?2,?3))",
        ).map_err(db_error)?;
        let mut rows = query.query(selection).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let exam_id: i64 = row.get(0).map_err(db_error)?;
            exams
                .get_mut(&exam_id)
                .ok_or_else(|| "成绩数据不完整：存在指向不存在考试的成绩记录".to_string())?
                .scores
                .insert(
                    row.get(1).map_err(db_error)?,
                    ExamScore {
                        total_score: row.get(2).map_err(db_error)?,
                        total_rank: row.get(3).map_err(db_error)?,
                        total_grade: row.get(4).map_err(db_error)?,
                        details: HashMap::new(),
                    },
                );
        }

        let mut query = db.prepare(
            "SELECT d.exam_id,d.student_id,d.exam_subject_id,d.status,d.score,d.subject_rank,d.subject_grade
             FROM seat_student_score_detail d JOIN seat_exam e ON e.id=d.exam_id
             WHERE e.class_id=?1 AND (?2 IS NULL OR e.id IN (?2,?3))",
        ).map_err(db_error)?;
        let mut rows = query.query(selection).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let exam_id: i64 = row.get(0).map_err(db_error)?;
            let student_id: i64 = row.get(1).map_err(db_error)?;
            let detail = ScoreDetail {
                subject_id: row.get(2).map_err(db_error)?,
                status: row.get(3).map_err(db_error)?,
                score: row.get(4).map_err(db_error)?,
                rank: row.get(5).map_err(db_error)?,
                grade: row.get(6).map_err(db_error)?,
            };
            exams
                .get_mut(&exam_id)
                .ok_or_else(|| "成绩数据不完整：存在关联缺失的成绩明细记录".to_string())?
                .scores
                .get_mut(&student_id)
                .ok_or_else(|| "成绩数据不完整：存在关联缺失的成绩明细记录".to_string())?
                .details
                .insert(detail.subject_id, detail);
        }
        Ok(Self { students, exams })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Scored,
    Absent,
    Unentered,
    IncompleteTotal,
    NotApplicable,
    NotInRoster,
    NotOffered,
}

#[derive(Debug, Serialize)]
pub(crate) struct Mark {
    pub(crate) status: Status,
    pub(crate) score: Option<i64>,
    pub(crate) rank: Option<i64>,
    pub(crate) grade: Option<String>,
    pub(crate) is_partial_total: bool,
    pub(crate) has_absent: bool,
    pub(crate) has_unentered: bool,
}

impl Mark {
    fn empty(status: Status) -> Self {
        Self {
            status,
            score: None,
            rank: None,
            grade: None,
            is_partial_total: false,
            has_absent: false,
            has_unentered: false,
        }
    }

    fn scored(score: i64, rank: Option<i64>, grade: Option<String>) -> Self {
        Self {
            score: Some(score),
            rank,
            grade,
            ..Self::empty(Status::Scored)
        }
    }
}

struct Dimension<'a> {
    subject: Option<&'a Subject>,
    required: Vec<&'a Subject>,
    full_score: i64,
}

impl<'a> Dimension<'a> {
    fn new(exam: &'a ReviewExam, subject: Option<&'a Subject>) -> Self {
        let required: Vec<_> = exam
            .subjects
            .iter()
            .filter(|item| item.counts_toward_total)
            .collect();
        let full_score = subject.map_or_else(
            || required.iter().map(|item| item.full_score).sum(),
            |item| item.full_score,
        );
        Self {
            subject,
            required,
            full_score,
        }
    }

    fn mark(&self, record: Option<&ExamScore>) -> Mark {
        let detail = |id| record.and_then(|record| record.details.get(&id));
        if let Some(subject) = self.subject {
            return match detail(subject.id) {
                Some(item) if item.status == "absent" => Mark::empty(Status::Absent),
                Some(item) if item.status == "scored" => item.score.map_or_else(
                    || Mark::empty(Status::Unentered),
                    |score| Mark::scored(score, item.rank, item.grade.clone()),
                ),
                _ => Mark::empty(Status::Unentered),
            };
        }
        if self.required.is_empty() {
            return Mark::empty(Status::NotApplicable);
        }
        let mut absent = 0;
        let mut unentered = 0;
        for subject in &self.required {
            match detail(subject.id) {
                Some(item) if item.status == "absent" => absent += 1,
                Some(item) if item.status == "scored" && item.score.is_some() => (),
                _ => unentered += 1,
            }
        }
        let total = record.and_then(|record| record.total_score.map(|score| (score, record)));
        if let Some((score, record)) = total {
            return Mark {
                is_partial_total: absent > 0 || unentered > 0,
                has_absent: absent > 0,
                has_unentered: unentered > 0,
                ..Mark::scored(score, record.total_rank, record.total_grade.clone())
            };
        }
        let status = if absent == self.required.len() {
            Status::Absent
        } else if unentered == self.required.len() {
            Status::Unentered
        } else {
            Status::IncompleteTotal
        };
        Mark {
            has_absent: absent > 0,
            has_unentered: unentered > 0,
            ..Mark::empty(status)
        }
    }

    fn scoring_subjects(&self) -> BTreeSet<&'a str> {
        self.required
            .iter()
            .map(|item| item.name.as_str())
            .collect()
    }
}

fn roster_mark(exam: &ReviewExam, dimension: &Dimension<'_>, student: &ReviewStudent) -> Mark {
    let record = exam.scores.get(&student.student_id);
    if student.active || record.is_some() {
        dimension.mark(record)
    } else {
        Mark::empty(Status::NotInRoster)
    }
}

fn rounded(numerator: i128, denominator: i128) -> Option<i64> {
    (denominator > 0).then(|| ((numerator + denominator / 2) / denominator) as i64)
}

pub(crate) fn ratio_bp(numerator: i128, denominator: i128) -> Option<i64> {
    rounded(numerator * 10_000, denominator).map(|rate| rate.clamp(0, 10_000))
}

fn score_rate(score: Option<i64>, full_score: i64) -> Option<i64> {
    ratio_bp(i128::from(score?), i128::from(full_score))
}

#[derive(Default)]
struct Sample {
    sum: i128,
    count: usize,
}

impl Sample {
    fn add(&mut self, score: i64) {
        self.sum += i128::from(score);
        self.count += 1;
    }

    fn average(&self) -> Option<i64> {
        rounded(self.sum, self.count as i128)
    }

    fn average_rate(&self, full_score: i64) -> Option<i64> {
        ratio_bp(self.sum, self.count as i128 * i128::from(full_score))
    }
}

#[derive(Debug, Serialize)]
struct Band {
    minimum_percent: i64,
    minimum_score: i64,
    maximum_score: i64,
    count: usize,
    ratio_bp: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Distribution {
    pub(crate) status: Status,
    pub(crate) full_score: i64,
    pub(crate) roster_count: usize,
    pub(crate) inactive_in_roster_count: usize,
    pub(crate) scored_count: usize,
    pub(crate) absent_count: usize,
    pub(crate) unentered_count: usize,
    pub(crate) incomplete_total_count: usize,
    pub(crate) partial_total_count: usize,
    pub(crate) zero_score_count: usize,
    pub(crate) average: Option<i64>,
    pub(crate) median: Option<i64>,
    pub(crate) maximum: Option<i64>,
    pub(crate) minimum: Option<i64>,
    pub(crate) reach_60_count: usize,
    pub(crate) reach_60_bp: Option<i64>,
    pub(crate) reach_90_count: usize,
    pub(crate) reach_90_bp: Option<i64>,
    bands: Vec<Band>,
    pub(crate) grade_counts: BTreeMap<String, usize>,
    pub(crate) rows: Vec<OwnedDistributionRow>,
}

#[derive(Debug, Serialize)]
pub(crate) struct OwnedDistributionRow {
    #[serde(flatten)]
    pub(crate) student: ReviewStudent,
    #[serde(flatten)]
    pub(crate) mark: Mark,
}

pub fn score_distribution(
    db: &Connection,
    exam_id: i64,
    subject_id: Option<i64>,
) -> Result<Distribution> {
    let class_id = db
        .query_row(
            "SELECT class_id FROM seat_exam WHERE id=?",
            [exam_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or("考试不存在")?;
    let data = ReviewData::load(db, class_id, Some([exam_id, exam_id]))?;
    compute_distribution(&data, exam_id, subject_id)
}

pub(crate) fn compute_distribution(
    data: &ReviewData,
    exam_id: i64,
    subject_id: Option<i64>,
) -> Result<Distribution> {
    let exam = data.exams.get(&exam_id).ok_or("考试不存在")?;
    let subject = subject_id
        .map(|id| {
            exam.subjects
                .iter()
                .find(|item| item.id == id)
                .ok_or("该考试未设置所选科目")
        })
        .transpose()?;
    let dimension = Dimension::new(exam, subject);
    let mut rows = Vec::new();
    let mut scores = Vec::new();
    let mut sample = Sample::default();
    let mut grade_counts = BTreeMap::new();
    let (
        mut absent_count,
        mut unentered_count,
        mut incomplete_total_count,
        mut partial_total_count,
        mut zero_score_count,
        mut inactive_in_roster_count,
    ) = (0, 0, 0, 0, 0, 0);
    for student in &data.students {
        let mark = roster_mark(exam, &dimension, student);
        match mark.status {
            Status::NotInRoster => continue,
            Status::Absent => absent_count += 1,
            Status::Unentered => unentered_count += 1,
            Status::IncompleteTotal => incomplete_total_count += 1,
            _ => (),
        }
        inactive_in_roster_count += usize::from(!student.active);
        partial_total_count += usize::from(mark.is_partial_total);
        if let Some(score) = mark.score {
            sample.add(score);
            scores.push(score);
            zero_score_count += usize::from(score == 0);
            if let Some(grade) = &mark.grade {
                *grade_counts.entry(grade.clone()).or_insert(0) += 1;
            }
        }
        rows.push(OwnedDistributionRow { student: student.clone(), mark });
    }
    scores.sort_unstable();
    let median = (!scores.is_empty()).then(|| {
        rounded(
            i128::from(scores[(scores.len() - 1) / 2]) + i128::from(scores[scores.len() / 2]),
            2,
        )
        .unwrap()
    });
    let full_score = dimension.full_score;
    let mut bands = Vec::new();
    if full_score > 0 {
        let full = i128::from(full_score);
        let mut upper_bound = full * 100 + 1;
        for percent in [90, 80, 70, 60, 0] {
            let lower_bound = full * i128::from(percent);
            let count = scores
                .iter()
                .filter(|&&score| {
                    let scaled = i128::from(score) * 100;
                    lower_bound <= scaled && scaled < upper_bound
                })
                .count();
            bands.push(Band {
                minimum_percent: percent,
                minimum_score: ((lower_bound + 99) / 100) as i64,
                maximum_score: ((upper_bound - 1) / 100) as i64,
                count,
                ratio_bp: ratio_bp(count as i128, sample.count as i128),
            });
            upper_bound = lower_bound;
        }
    }
    let reach_60_count = bands.iter().take(4).map(|band| band.count).sum();
    let reach_90_count = bands.first().map_or(0, |band| band.count);
    Ok(Distribution {
        status: if full_score > 0 {
            Status::Scored
        } else {
            Status::NotApplicable
        },
        full_score,
        roster_count: rows.len(),
        inactive_in_roster_count,
        scored_count: sample.count,
        absent_count,
        unentered_count,
        incomplete_total_count,
        partial_total_count,
        zero_score_count,
        average: sample.average(),
        median,
        maximum: scores.last().copied(),
        minimum: scores.first().copied(),
        reach_60_count,
        reach_60_bp: ratio_bp(reach_60_count as i128, sample.count as i128),
        reach_90_count,
        reach_90_bp: ratio_bp(reach_90_count as i128, sample.count as i128),
        bands,
        grade_counts,
        rows,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scale {
    Exact,
    RateOnly,
    Limited,
}

#[derive(Debug, Serialize)]
pub(crate) struct ComparisonRow {
    #[serde(flatten)]
    pub(crate) student: ReviewStudent,
    pub(crate) base_status: Status,
    pub(crate) base_score: Option<i64>,
    pub(crate) base_rate_bp: Option<i64>,
    pub(crate) base_rank: Option<i64>,
    pub(crate) base_grade: Option<String>,
    pub(crate) base_partial_total: bool,
    pub(crate) base_has_absent: bool,
    pub(crate) base_has_unentered: bool,
    pub(crate) target_status: Status,
    pub(crate) target_score: Option<i64>,
    pub(crate) target_rate_bp: Option<i64>,
    pub(crate) target_rank: Option<i64>,
    pub(crate) target_grade: Option<String>,
    pub(crate) target_partial_total: bool,
    pub(crate) target_has_absent: bool,
    pub(crate) target_has_unentered: bool,
    pub(crate) score_delta: Option<i64>,
    pub(crate) rate_delta_bp: Option<i64>,
    pub(crate) rank_delta: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub(crate) common_subjects: Vec<String>,
    pub(crate) base_full_score: i64,
    pub(crate) target_full_score: i64,
    pub(crate) full_score_changed: bool,
    pub(crate) scoring_subjects_changed: bool,
    pub(crate) grading_mode_changed: bool,
    pub(crate) base_scoring_subjects: Vec<String>,
    pub(crate) target_scoring_subjects: Vec<String>,
    pub(crate) comparable_scale: Scale,
    pub(crate) base_average: Option<i64>,
    pub(crate) base_scored_count: usize,
    pub(crate) target_average: Option<i64>,
    pub(crate) target_scored_count: usize,
    pub(crate) cohort_base_average: Option<i64>,
    pub(crate) cohort_target_average: Option<i64>,
    pub(crate) cohort_average_delta: Option<i64>,
    pub(crate) both_scored_count: usize,
    pub(crate) improved_count: Option<usize>,
    pub(crate) declined_count: Option<usize>,
    pub(crate) unchanged_count: Option<usize>,
    pub(crate) rows: Vec<ComparisonRow>,
}

fn difference(base: Option<i64>, target: Option<i64>) -> Option<i64> {
    Some(target? - base?)
}

pub fn compare_exams(
    db: &Connection,
    class_id: i64,
    base_exam_id: i64,
    target_exam_id: i64,
    subject_name: Option<String>,
) -> Result<Comparison> {
    if base_exam_id == target_exam_id {
        return Err("请选择两场不同的考试".into());
    }
    let data = ReviewData::load(db, class_id, Some([base_exam_id, target_exam_id]))?;
    compute_comparison(&data, base_exam_id, target_exam_id, subject_name.as_deref())
}

pub(crate) fn compute_comparison(
    data: &ReviewData,
    base_exam_id: i64,
    target_exam_id: i64,
    subject_name: Option<&str>,
) -> Result<Comparison> {
    if base_exam_id == target_exam_id {
        return Err("请选择两场不同的考试".into());
    }
    let base = data
        .exams
        .get(&base_exam_id)
        .ok_or("所选考试不属于当前班级")?;
    let target = data
        .exams
        .get(&target_exam_id)
        .ok_or("所选考试不属于当前班级")?;
    let common_subjects = base
        .subjects
        .iter()
        .filter(|item| target.subjects.iter().any(|other| other.name == item.name))
        .map(|item| item.name.clone())
        .collect();
    let subject_name = subject_name.filter(|name| !name.is_empty());
    fn subject_for<'a>(exam: &'a ReviewExam, name: Option<&str>) -> Result<Option<&'a Subject>> {
        name.map(|name| {
            exam.subjects
                .iter()
                .find(|item| item.name == name)
                .ok_or_else(|| "两场考试均须开设所选科目".to_string())
        })
        .transpose()
    }
    let base_dimension = Dimension::new(base, subject_for(base, subject_name)?);
    let target_dimension = Dimension::new(target, subject_for(target, subject_name)?);
    let base_subjects = base_dimension.scoring_subjects();
    let target_subjects = target_dimension.scoring_subjects();
    let scoring_subjects_changed = subject_name.is_none() && base_subjects != target_subjects;
    let full_score_changed = base_dimension.full_score != target_dimension.full_score;
    let comparable_scale = if scoring_subjects_changed {
        Scale::Limited
    } else if full_score_changed {
        Scale::RateOnly
    } else {
        Scale::Exact
    };
    let (mut base_sample, mut target_sample, mut cohort_base, mut cohort_target) = (
        Sample::default(),
        Sample::default(),
        Sample::default(),
        Sample::default(),
    );
    let (mut improved, mut declined, mut unchanged) = (0, 0, 0);
    let mut rows = Vec::new();
    for student in &data.students {
        let first = roster_mark(base, &base_dimension, student);
        let second = roster_mark(target, &target_dimension, student);
        if first.status == Status::NotInRoster && second.status == Status::NotInRoster {
            continue;
        }
        if let Some(score) = first.score {
            base_sample.add(score);
        }
        if let Some(score) = second.score {
            target_sample.add(score);
        }
        if let (Some(first), Some(second)) = (first.score, second.score) {
            cohort_base.add(first);
            cohort_target.add(second);
        }
        let base_rate_bp = score_rate(first.score, base_dimension.full_score);
        let target_rate_bp = score_rate(second.score, target_dimension.full_score);
        let score_delta = difference(first.score, second.score);
        let rate_delta_bp = difference(base_rate_bp, target_rate_bp);
        let progress = match comparable_scale {
            Scale::Exact => score_delta,
            Scale::RateOnly => rate_delta_bp,
            Scale::Limited => None,
        };
        match progress.map(i64::signum) {
            Some(1) => improved += 1,
            Some(-1) => declined += 1,
            Some(0) => unchanged += 1,
            _ => (),
        }
        rows.push(ComparisonRow {
            student: student.clone(),
            base_status: first.status,
            base_score: first.score,
            base_rate_bp,
            base_rank: first.rank,
            base_grade: first.grade,
            base_partial_total: first.is_partial_total,
            base_has_absent: first.has_absent,
            base_has_unentered: first.has_unentered,
            target_status: second.status,
            target_score: second.score,
            target_rate_bp,
            target_rank: second.rank,
            target_grade: second.grade,
            target_partial_total: second.is_partial_total,
            target_has_absent: second.has_absent,
            target_has_unentered: second.has_unentered,
            score_delta,
            rate_delta_bp,
            rank_delta: difference(second.rank, first.rank),
        });
    }
    let comparable = comparable_scale != Scale::Limited;
    Ok(Comparison {
        common_subjects,
        base_full_score: base_dimension.full_score,
        target_full_score: target_dimension.full_score,
        full_score_changed,
        scoring_subjects_changed,
        grading_mode_changed: base.rank_grading != target.rank_grading,
        base_scoring_subjects: base_subjects.into_iter().map(str::to_owned).collect(),
        target_scoring_subjects: target_subjects.into_iter().map(str::to_owned).collect(),
        comparable_scale,
        base_average: base_sample.average(),
        base_scored_count: base_sample.count,
        target_average: target_sample.average(),
        target_scored_count: target_sample.count,
        cohort_base_average: cohort_base.average(),
        cohort_target_average: cohort_target.average(),
        cohort_average_delta: difference(cohort_base.average(), cohort_target.average()),
        both_scored_count: cohort_base.count,
        improved_count: comparable.then_some(improved),
        declined_count: comparable.then_some(declined),
        unchanged_count: comparable.then_some(unchanged),
        rows,
    })
}

pub(crate) fn exam_date(value: &str) -> Option<(u32, u32, u32)> {
    let mut fields = value.split('-');
    let year = fields.next()?;
    let month = fields.next()?;
    let day = fields.next()?;
    if year.len() != 4
        || !(1..=2).contains(&month.len())
        || !(1..=2).contains(&day.len())
        || fields.next().is_some()
        || ![year, month, day]
            .into_iter()
            .all(|part| part.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let (year, month, day): (u32, u32, u32) =
        (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    (year > 0 && (1..=days).contains(&day)).then_some((year, month, day))
}

#[derive(Debug, Serialize)]
struct StudentTrendPoint {
    exam_id: i64,
    exam_name: String,
    exam_date: String,
    #[serde(flatten)]
    mark: Mark,
    full_score: Option<i64>,
    score_rate_bp: Option<i64>,
    class_average: Option<i64>,
    class_average_rate_bp: Option<i64>,
    scored_count: usize,
}

#[derive(Debug, Serialize)]
pub struct StudentTrend {
    available_subjects: Vec<String>,
    roster_students: Vec<ReviewStudent>,
    points: Vec<StudentTrendPoint>,
}

pub fn student_score_trend(
    db: &Connection,
    class_id: i64,
    student_id: i64,
    subject_name: Option<String>,
) -> Result<StudentTrend> {
    let belongs: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM seat_student WHERE class_id=? AND id=?)",
            params![class_id, student_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !belongs {
        return Err("所选学生不属于当前班级".into());
    }
    let data = ReviewData::load(db, class_id, None)?;
    let available_subjects = data
        .exams
        .values()
        .flat_map(|exam| exam.subjects.iter().map(|subject| subject.name.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut exams: Vec<_> = data.exams.into_values().collect();
    exams.sort_by_cached_key(|exam| {
        let date = exam_date(&exam.date);
        (date.is_none(), date, exam.id)
    });
    let mut points = Vec::with_capacity(exams.len());
    for exam in exams {
        let subject = subject_name.as_deref().filter(|name| !name.is_empty());
        let offered = subject.and_then(|name| exam.subjects.iter().find(|item| item.name == name));
        let dimension = Dimension::new(&exam, offered);
        let not_offered = subject.is_some() && offered.is_none();
        let mut sample = Sample::default();
        let mark = if not_offered {
            Mark::empty(Status::NotOffered)
        } else {
            for student in &data.students {
                if let Some(score) = roster_mark(&exam, &dimension, student).score {
                    sample.add(score);
                }
            }
            dimension.mark(exam.scores.get(&student_id))
        };
        let full_score = (!not_offered && dimension.full_score > 0).then_some(dimension.full_score);
        points.push(StudentTrendPoint {
            exam_id: exam.id,
            exam_name: exam.name.clone(),
            exam_date: exam.date.clone(),
            score_rate_bp: full_score.and_then(|full| score_rate(mark.score, full)),
            class_average: sample.average(),
            class_average_rate_bp: full_score.and_then(|full| sample.average_rate(full)),
            scored_count: sample.count,
            mark,
            full_score,
        });
    }
    Ok(StudentTrend {
        available_subjects,
        roster_students: data.students,
        points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{database, scores};

    fn fixture() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        database::initialize(&mut db).unwrap();
        db.execute_batch(
            "INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES(1,'班级甲','','',''),(2,'班级乙','','','');
             INSERT INTO seat_student(id,class_id,student_no,name) VALUES
               (1,1,'003','甲'),(2,1,'002','乙'),(3,1,'001','丙'),(4,1,'004','丁'),(5,1,'005','戊'),(6,1,'006','己'),(7,2,'001','庚');
             INSERT INTO seat_exam(id,class_id,name,exam_date,grade_a,rank_grading) VALUES
               (1,1,'十月','2026-10-01',85,0),(2,1,'无日期','',90,0),(3,1,'九月','2026-9-5',90,1),
               (4,1,'非法日期','2026-02-29',90,0),(5,2,'隔壁班','2026-9-5',90,0);
             INSERT INTO seat_exam_subject(id,exam_id,name,full_score,counts_toward_total) VALUES
               (11,1,'数学',10000,1),(12,1,'语文',15000,1),
               (21,2,'数学',10000,0),(31,3,'数学',15000,1),(32,3,'英语',10000,1),
               (41,4,'语文',15000,1),(51,5,'数学',10000,1)",
        ).unwrap();
        db
    }

    fn save(db: &mut Connection, exam_id: i64, inputs: &[(i64, i64, &str)]) {
        scores::save_scores(
            db,
            exam_id,
            inputs
                .iter()
                .map(|&(student_id, subject_id, value)| scores::ScoreInput {
                    student_id,
                    subject_id,
                    value: value.into(),
                })
                .collect(),
            None,
        )
        .unwrap();
    }

    #[test]
    fn distribution_preserves_engine_totals_zero_and_mutually_exclusive_states() {
        let mut db = fixture();
        save(
            &mut db,
            1,
            &[
                (1, 11, "88"),
                (1, 12, "缺考"),
                (2, 11, "缺考"),
                (2, 12, "缺考"),
                (3, 11, "0"),
                (3, 12, "0"),
                (4, 11, "缺考"),
                (5, 11, "90"),
            ],
        );
        save(
            &mut db,
            3,
            &[
                (1, 31, "0"),
                (1, 32, "缺考"),
                (2, 31, "缺考"),
                (3, 31, "缺考"),
                (3, 32, "缺考"),
            ],
        );
        db.execute("UPDATE seat_student SET active=0 WHERE id=3", [])
            .unwrap();
        let single = score_distribution(&db, 1, Some(11)).unwrap();
        assert_eq!(
            (single.roster_count, single.inactive_in_roster_count),
            (6, 1)
        );
        assert_eq!(
            (
                single.scored_count,
                single.absent_count,
                single.unentered_count,
                single.zero_score_count
            ),
            (3, 2, 1, 1)
        );
        assert_eq!((single.reach_90_count, single.reach_90_bp), (1, Some(3333)));
        assert_eq!((single.reach_60_count, single.reach_60_bp), (2, Some(6667)));
        assert_eq!(single.grade_counts.get("A"), Some(&2));
        assert_eq!((single.bands[0].count, single.bands[1].count), (1, 1));
        assert_eq!(single.rows[0].student.student_id, 3);
        assert!(!single.rows[0].student.active);
        assert_eq!(single.rows[0].mark.score, Some(0));

        let total = score_distribution(&db, 1, None).unwrap();
        assert_eq!(
            (
                total.scored_count,
                total.absent_count,
                total.unentered_count,
                total.incomplete_total_count
            ),
            (1, 1, 1, 3)
        );
        assert_eq!(
            (
                total.partial_total_count,
                total.zero_score_count,
                total.average
            ),
            (0, 1, Some(0))
        );
        for (id, absent, unentered) in [(1, true, false), (4, true, true), (5, false, true)] {
            let mark = &total
                .rows
                .iter()
                .find(|row| row.student.student_id == id)
                .unwrap()
                .mark;
            assert_eq!(
                (mark.status, mark.has_absent, mark.has_unentered),
                (Status::IncompleteTotal, absent, unentered)
            );
        }
        let ranked = score_distribution(&db, 3, None).unwrap();
        assert_eq!(
            (
                ranked.scored_count,
                ranked.zero_score_count,
                ranked.partial_total_count
            ),
            (1, 1, 1)
        );
        assert_eq!(
            (
                ranked.absent_count,
                ranked.unentered_count,
                ranked.incomplete_total_count
            ),
            (1, 3, 1)
        );
        let not_applicable = score_distribution(&db, 2, None).unwrap();
        assert_eq!(not_applicable.status, Status::NotApplicable);
        assert!(not_applicable.bands.is_empty());
        assert!(not_applicable
            .rows
            .iter()
            .all(|row| row.mark.status == Status::NotApplicable));
        assert_eq!(
            score_distribution(&db, 2, Some(11)).unwrap_err(),
            "该考试未设置所选科目"
        );
    }

    #[test]
    fn distribution_rounds_median_and_uses_exact_non_100_point_band_edges() {
        let mut db = fixture();
        save(&mut db, 3, &[(1, 31, "1.00"), (2, 31, "1.01")]);
        let distribution = score_distribution(&db, 3, Some(31)).unwrap();
        assert_eq!(
            (distribution.average, distribution.median),
            (Some(101), Some(101))
        );
        save(
            &mut db,
            3,
            &[
                (1, 31, "135"),
                (2, 31, "134.99"),
                (3, 31, "90"),
                (4, 31, "89.99"),
            ],
        );
        let distribution = score_distribution(&db, 3, Some(31)).unwrap();
        assert_eq!(distribution.full_score, 15000);
        assert_eq!(
            (distribution.reach_60_count, distribution.reach_90_count),
            (3, 1)
        );
        assert_eq!(
            (distribution.reach_60_bp, distribution.reach_90_bp),
            (Some(7500), Some(2500))
        );
        assert_eq!(
            distribution
                .bands
                .iter()
                .map(|band| band.count)
                .collect::<Vec<_>>(),
            [1, 1, 0, 1, 1]
        );
        assert_eq!(
            (
                distribution.bands[1].minimum_score,
                distribution.bands[1].maximum_score
            ),
            (12000, 13499)
        );
        let empty = score_distribution(&db, 2, Some(21)).unwrap();
        assert_eq!(
            (
                empty.minimum,
                empty.maximum,
                empty.average,
                empty.median,
                empty.reach_60_bp,
                empty.reach_90_bp
            ),
            (None, None, None, None, None, None)
        );
        assert!(empty.bands.iter().all(|band| band.ratio_bp.is_none()));
    }

    #[test]
    fn comparison_validates_scope_and_keeps_both_rosters_and_cohorts_separate() {
        let mut db = fixture();
        save(
            &mut db,
            1,
            &[(1, 11, "60"), (1, 12, "100"), (2, 11, "100"), (3, 11, "20")],
        );
        save(
            &mut db,
            3,
            &[
                (1, 31, "105"),
                (1, 32, "100"),
                (2, 31, "缺考"),
                (4, 31, "75"),
            ],
        );
        save(&mut db, 2, &[(1, 21, "100")]);
        db.execute("UPDATE seat_student SET active=0 WHERE id=3", [])
            .unwrap();
        let limited = compare_exams(&db, 1, 1, 3, None).unwrap();
        assert_eq!(limited.comparable_scale, Scale::Limited);
        assert!(!limited.full_score_changed);
        assert!(limited.scoring_subjects_changed && limited.grading_mode_changed);
        assert_eq!(limited.base_scoring_subjects, ["数学", "语文"]);
        assert_eq!(limited.target_scoring_subjects, ["数学", "英语"]);
        assert_eq!(
            (
                limited.improved_count,
                limited.declined_count,
                limited.unchanged_count
            ),
            (None, None, None)
        );
        assert!(
            limited
                .rows
                .iter()
                .find(|row| row.student.student_id == 4)
                .unwrap()
                .target_partial_total
        );
        let rate_only = compare_exams(&db, 1, 1, 3, Some("数学".into())).unwrap();
        assert_eq!(rate_only.common_subjects, ["数学"]);
        assert_eq!(rate_only.comparable_scale, Scale::RateOnly);
        assert!(!rate_only.scoring_subjects_changed);
        assert_eq!(
            (rate_only.base_full_score, rate_only.target_full_score),
            (10000, 15000)
        );
        assert_eq!(
            (rate_only.base_average, rate_only.base_scored_count),
            (Some(6000), 3)
        );
        assert_eq!(
            (rate_only.target_average, rate_only.target_scored_count),
            (Some(9000), 2)
        );
        assert_eq!(
            (
                rate_only.cohort_base_average,
                rate_only.cohort_target_average,
                rate_only.cohort_average_delta,
                rate_only.both_scored_count
            ),
            (Some(6000), Some(10500), Some(4500), 1)
        );
        assert_eq!(rate_only.improved_count, Some(1));
        let paired = rate_only
            .rows
            .iter()
            .find(|row| row.student.student_id == 1)
            .unwrap();
        assert_eq!(
            (
                paired.base_rank,
                paired.target_rank,
                paired.rank_delta,
                paired.rate_delta_bp
            ),
            (Some(2), Some(1), Some(1), Some(1000))
        );
        let historical = rate_only
            .rows
            .iter()
            .find(|row| row.student.student_id == 3)
            .unwrap();
        assert_eq!(
            (historical.base_status, historical.target_status),
            (Status::Scored, Status::NotInRoster)
        );
        let exact = compare_exams(&db, 1, 1, 2, Some("数学".into())).unwrap();
        assert_eq!(
            (exact.comparable_scale, exact.improved_count),
            (Scale::Exact, Some(1))
        );
        assert_eq!(
            compare_exams(&db, 1, 1, 1, None).unwrap_err(),
            "请选择两场不同的考试"
        );
        assert_eq!(
            compare_exams(&db, 1, 1, 5, None).unwrap_err(),
            "所选考试不属于当前班级"
        );
        assert_eq!(
            compare_exams(&db, 1, 1, 3, Some("语文".into())).unwrap_err(),
            "两场考试均须开设所选科目"
        );
    }

    #[test]
    fn trend_preserves_gaps_dates_historical_students_and_class_scope() {
        let mut db = fixture();
        save(&mut db, 3, &[(1, 31, "0"), (2, 31, "150"), (3, 31, "20")]);
        save(&mut db, 1, &[(1, 11, "缺考"), (2, 11, "80")]);
        save(&mut db, 2, &[(2, 21, "50")]);
        db.execute("UPDATE seat_student SET active=0 WHERE id IN (3,6)", [])
            .unwrap();
        let trend = student_score_trend(&db, 1, 1, Some("数学".into())).unwrap();
        assert_eq!(trend.available_subjects, ["数学", "英语", "语文"]);
        assert_eq!(
            trend
                .roster_students
                .iter()
                .map(|student| (student.student_id, student.active))
                .collect::<Vec<_>>(),
            [(3, false), (2, true), (1, true), (4, true), (5, true)]
        );
        assert_eq!(
            trend
                .points
                .iter()
                .map(|point| (
                    point.exam_id,
                    point.exam_date.as_str(),
                    point.mark.status,
                    point.score_rate_bp
                ))
                .collect::<Vec<_>>(),
            [
                (3, "2026-9-5", Status::Scored, Some(0)),
                (1, "2026-10-01", Status::Absent, None),
                (2, "", Status::Unentered, None),
                (4, "2026-02-29", Status::NotOffered, None)
            ]
        );
        assert_eq!(
            (
                trend.points[0].scored_count,
                trend.points[0].class_average_rate_bp
            ),
            (3, Some(3778))
        );
        assert_eq!(trend.points[1].class_average_rate_bp, Some(8000));
        assert_eq!(trend.points[2].class_average_rate_bp, Some(5000));
        assert_eq!(trend.points[3].full_score, None);
        let total = student_score_trend(&db, 1, 1, None).unwrap();
        assert!(total.points[0].mark.is_partial_total);
        assert_eq!(total.points[0].full_score, Some(25000));
        assert_eq!(total.points[1].mark.status, Status::IncompleteTotal);
        assert_eq!(total.points[2].mark.status, Status::NotApplicable);
        assert_eq!(
            student_score_trend(&db, 1, 7, None).unwrap_err(),
            "所选学生不属于当前班级"
        );
        assert_eq!(exam_date("2000-2-29"), Some((2000, 2, 29)));
        assert_eq!(exam_date("1900-2-29"), None);
        assert_eq!(exam_date("2026-4-31"), None);
    }

    #[test]
    fn orphan_score_returns_integrity_error_without_poisoning_connection() {
        use std::sync::Mutex;

        let mut db = fixture();
        save(&mut db, 1, &[(1, 11, "88")]);
        db.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO seat_student_score(class_id,exam_id,student_id,total_score,total_rank,total_grade)
               VALUES(1,999,1,8800,1,'A');
             PRAGMA foreign_keys = ON;",
        )
        .unwrap();
        let shared = Mutex::new(db);
        let error = {
            let guard = shared.lock().unwrap();
            student_score_trend(&guard, 1, 1, None).unwrap_err()
        };
        assert_eq!(error, "成绩数据不完整：存在指向不存在考试的成绩记录");
        assert!(!shared.is_poisoned());
        let guard = shared.lock().unwrap();
        let distribution = score_distribution(&guard, 1, Some(11)).unwrap();
        assert_eq!(distribution.scored_count, 1);
        assert_eq!(distribution.average, Some(8800));
    }

    #[test]
    fn orphan_detail_returns_integrity_error_without_poisoning_connection() {
        use std::sync::Mutex;

        let db = fixture();
        db.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO seat_student_score_detail(exam_id,student_id,exam_subject_id,status,score,subject_rank,subject_grade)
               VALUES(1,1,11,'scored',8800,1,'A');
             PRAGMA foreign_keys = ON;",
        )
        .unwrap();
        let shared = Mutex::new(db);
        let error = {
            let guard = shared.lock().unwrap();
            score_distribution(&guard, 1, Some(11)).unwrap_err()
        };
        assert_eq!(error, "成绩数据不完整：存在关联缺失的成绩明细记录");
        assert!(!shared.is_poisoned());
        let guard = shared.lock().unwrap();
        let clean = score_distribution(&guard, 2, Some(21)).unwrap();
        assert_eq!(clean.scored_count, 0);
    }
}
