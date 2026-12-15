use crate::{Database, DatabaseEpoch};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use tauri::State;

const MAX_MEMO_CHARS: usize = 500;
const ALLOWED_CATEGORIES: [&str; 4] = ["seating", "study", "care", "other"];

fn db_error(error: rusqlite::Error) -> String {
    let message = error.to_string();
    if message.contains("FOREIGN KEY constraint failed") {
        "学生不存在或不属于当前班级".into()
    } else {
        message
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StudentMemo {
    pub id: i64,
    pub class_id: i64,
    pub student_id: i64,
    pub category: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct StudentMemoList {
    pub db_generation: u64,
    pub items: Vec<StudentMemo>,
}

pub(crate) fn is_valid_category(category: &str) -> bool {
    ALLOWED_CATEGORIES.contains(&category)
}

pub(crate) fn list_memos(
    db: &Connection,
    class_id: i64,
    student_id: i64,
) -> Result<Vec<StudentMemo>, String> {
    let tx = db.unchecked_transaction().map_err(db_error)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM seat_student WHERE id=?1 AND class_id=?2)",
            params![student_id, class_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !exists {
        return Err("学生不存在或不属于当前班级".into());
    }
    let mut stmt = tx
        .prepare(
            "SELECT id, class_id, student_id, category, content, created_at
             FROM seat_student_memo
             WHERE class_id=?1 AND student_id=?2
             ORDER BY id DESC",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map(params![class_id, student_id], |row| {
            Ok(StudentMemo {
                id: row.get(0)?,
                class_id: row.get(1)?,
                student_id: row.get(2)?,
                category: row.get(3)?,
                content: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(db_error)?;
    let items: Vec<StudentMemo> = rows.collect::<Result<_, _>>().map_err(db_error)?;
    Ok(items)
}

pub(crate) fn create_memo(
    db: &mut Connection,
    class_id: i64,
    student_id: i64,
    category: &str,
    content: &str,
) -> Result<StudentMemo, String> {
    let category = category.trim();
    if !is_valid_category(category) {
        return Err("跟进备忘分类无效".into());
    }
    let trimmed = content.trim();
    let char_count = trimmed.chars().count();
    if char_count == 0 {
        return Err("请填写跟进备忘内容".into());
    }
    if char_count > MAX_MEMO_CHARS {
        return Err("跟进备忘内容不能超过 500 个字符".into());
    }

    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM seat_student WHERE id=?1 AND class_id=?2)",
            params![student_id, class_id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !exists {
        return Err("学生不存在或不属于当前班级".into());
    }

    tx.execute(
        "INSERT INTO seat_student_memo(class_id, student_id, category, content)
         VALUES (?1, ?2, ?3, ?4)",
        params![class_id, student_id, category, trimmed],
    )
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    let created: StudentMemo = tx
        .query_row(
            "SELECT id, class_id, student_id, category, content, created_at
             FROM seat_student_memo
             WHERE id=?1",
            [id],
            |row| {
                Ok(StudentMemo {
                    id: row.get(0)?,
                    class_id: row.get(1)?,
                    student_id: row.get(2)?,
                    category: row.get(3)?,
                    content: row.get(4)?,
                    created_at: row.get(5)?,
                })
            },
        )
        .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(created)
}

pub(crate) fn remove_memo(
    db: &mut Connection,
    class_id: i64,
    student_id: i64,
    memo_id: i64,
) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let affected = tx
        .execute(
            "DELETE FROM seat_student_memo
             WHERE id=?1 AND class_id=?2 AND student_id=?3",
            params![memo_id, class_id, student_id],
        )
        .map_err(db_error)?;
    if affected == 0 {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM seat_student_memo WHERE id=?1",
                [memo_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if exists.is_some() {
            return Err("跟进备忘不属于当前学生".into());
        }
        return Err("跟进备忘不存在或已被删除".into());
    }
    tx.commit().map_err(db_error)?;
    Ok(())
}

#[tauri::command]
pub fn list_student_memos(
    database: State<'_, Database>,
    epoch: State<'_, DatabaseEpoch>,
    class_id: i64,
    student_id: i64,
    expected_db_generation: Option<u64>,
) -> Result<StudentMemoList, String> {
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
    let items = list_memos(&db, class_id, student_id)?;
    Ok(StudentMemoList {
        db_generation: generation,
        items,
    })
}

#[tauri::command]
pub fn add_student_memo(
    database: State<'_, Database>,
    epoch: State<'_, DatabaseEpoch>,
    class_id: i64,
    student_id: i64,
    category: String,
    content: String,
    expected_db_generation: Option<u64>,
) -> Result<StudentMemo, String> {
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    let mut db = database.connection()?;
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    create_memo(&mut db, class_id, student_id, &category, &content)
}

#[tauri::command]
pub fn delete_student_memo(
    database: State<'_, Database>,
    epoch: State<'_, DatabaseEpoch>,
    class_id: i64,
    student_id: i64,
    memo_id: i64,
    expected_db_generation: Option<u64>,
) -> Result<(), String> {
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    let mut db = database.connection()?;
    if let Some(expected) = expected_db_generation {
        epoch.verify(expected)?;
    }
    remove_memo(&mut db, class_id, student_id, memo_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::{self, CopyOptions};

    fn fixture() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        database::initialize(&mut db).unwrap();
        db.execute_batch(
            "INSERT INTO seat_class(id, name, school_stage, grade, school_year, term, subjects, active)
                 VALUES (1, '七年级一班', '初中', '初中一年级', '2026-2027', '上学期', '语文,数学', 1),
                        (2, '七年级二班', '初中', '初中一年级', '2026-2027', '上学期', '语文,数学', 1);
             INSERT INTO seat_student(id, class_id, student_no, name, active)
                 VALUES (1, 1, '001', '林知夏', 1),
                        (2, 2, '002', '周明远', 1);",
        )
        .unwrap();
        db
    }

    #[test]
    fn memo_lifecycle_validates_bounds_and_class_scope() {
        let mut db = fixture();

        // Reject invalid category, blank content, oversized content, cross-class student
        assert!(create_memo(&mut db, 1, 1, "invalid", "记录").is_err());
        assert!(create_memo(&mut db, 1, 1, "seating", "   ").is_err());
        assert!(create_memo(&mut db, 1, 1, "study", &"字".repeat(501)).is_err());
        assert!(create_memo(&mut db, 1, 2, "care", "跨班学生").is_err());

        // Create two memos and list newest-first
        let first = create_memo(&mut db, 1, 1, "seating", "  视力复查后调至第二排  ").unwrap();
        assert_eq!(first.content, "视力复查后调至第二排");
        let second = create_memo(&mut db, 1, 1, "care", "期中后谈心，状态回升").unwrap();

        let listed = list_memos(&db, 1, 1).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, second.id);
        assert_eq!(listed[1].id, first.id);

        // Cross-student delete rejected
        assert!(remove_memo(&mut db, 2, 2, first.id).is_err());
        // Valid delete succeeds
        remove_memo(&mut db, 1, 1, first.id).unwrap();
        assert_eq!(list_memos(&db, 1, 1).unwrap().len(), 1);
        // Deleting again returns not-found error
        assert!(remove_memo(&mut db, 1, 1, first.id).is_err());
    }

    #[test]
    fn copy_class_never_copies_student_memos() {
        let mut db = fixture();
        create_memo(&mut db, 1, 1, "study", "仅限本学期辅导记录").unwrap();
        let new_class_id = database::copy_class(
            &mut db,
            CopyOptions {
                source_id: 1,
                name: "七年级一班（下）".into(),
                school_year: Some("2026-2027".into()),
                term: "下学期".into(),
                students: true,
                relations: false,
                classrooms: false,
                rules: false,
            },
        )
        .unwrap();
        let copied_count: i64 = db
            .query_row(
                "SELECT count(*) FROM seat_student_memo WHERE class_id=?1",
                [new_class_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(copied_count, 0);
        let original_count: i64 = db
            .query_row(
                "SELECT count(*) FROM seat_student_memo WHERE class_id=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(original_count, 1);
    }
}
