#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod database;
mod dashboard_insights;
mod student_memos;
mod scores;
mod score_analytics;
mod spreadsheet;
mod import_session;
mod groups;
mod exam_rooms;
mod seating;
mod plans;
mod plan_export;
mod plan_commands;
mod recovery;
mod ai;
mod ai_settings;
mod about;
mod localization;
mod app_lock;
#[cfg(test)]
mod ipc_tests;

use rusqlite::Connection;
use serde_json::{Map, Value};
use std::sync::{Mutex, MutexGuard, atomic::{AtomicBool, AtomicU64, Ordering}};
use tauri::{Manager, Runtime, State, WebviewWindow};

pub(crate) const DB_RESTORED: &str = "数据库已恢复，请重新加载当前页面";

pub(crate) struct DatabaseEpoch(AtomicU64);

impl Default for DatabaseEpoch {
    fn default() -> Self {
        Self(AtomicU64::new(1))
    }
}

impl DatabaseEpoch {
    pub(crate) fn current(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    pub(crate) fn bump(&self) -> u64 {
        self.0.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub(crate) fn verify(&self, expected: u64) -> Result<(), String> {
        if self.current() != expected {
            return Err(DB_RESTORED.into());
        }
        Ok(())
    }
}

struct Database(Mutex<Connection>, AtomicBool);

impl Database {
    fn connection(&self) -> Result<MutexGuard<'_, Connection>, String> {
        let guard = self.0.lock().map_err(|_| "数据库锁不可用")?;
        if self.1.load(Ordering::Acquire) {
            return Err("恢复尚未完成，请在备份与恢复页面重试回退".into());
        }
        Ok(guard)
    }
}

#[tauri::command]
fn desktop_status(database: State<'_, Database>) -> &'static str {
    if database.1.load(Ordering::Acquire) { "恢复待处理，请打开备份与恢复" } else { "本地服务已连接" }
}

#[derive(serde::Serialize)]
struct DashboardClass {
    id: i64,
    name: String,
    school_year: String,
    term: String,
    students: i64,
    exams: i64,
    layouts: i64,
    max_seats: i64,
    rules: i64,
    plans: i64,
    draft_plans: i64,
    active_plan_name: Option<String>,
    latest_exam_name: Option<String>,
}

#[tauri::command]
fn dashboard_summary(database: State<'_, Database>) -> Result<Vec<DashboardClass>, String> {
    let db = database.connection()?;
    let tx = db.unchecked_transaction().map_err(|error| error.to_string())?;
    let mut query = tx.prepare("SELECT c.id,c.name,c.school_year,c.term,
        (SELECT count(*) FROM seat_student WHERE class_id=c.id AND active=1),
        (SELECT count(*) FROM seat_exam WHERE class_id=c.id),
        (SELECT count(*) FROM seat_classroom room WHERE room.class_id=c.id AND room.active=1 AND
            EXISTS(SELECT 1 FROM seat_position WHERE classroom_id=room.id AND active=1 AND kind='seat')),
        (SELECT coalesce(max((SELECT count(*) FROM seat_position WHERE classroom_id=room.id AND active=1 AND
            kind='seat' AND row_number<=room.rows AND column_number<=room.columns)),0)
            FROM seat_classroom room WHERE room.class_id=c.id AND room.active=1),
        (SELECT count(*) FROM seat_rule WHERE class_id=c.id AND active=1 AND enabled=1) +
        (SELECT count(*) FROM seat_student_relation WHERE class_id=c.id AND active=1),
        (SELECT count(*) FROM seat_plan WHERE class_id=c.id),
        (SELECT count(*) FROM seat_plan WHERE class_id=c.id AND status='draft'),
        (SELECT name FROM seat_plan WHERE class_id=c.id AND status='confirmed' AND archived=0 ORDER BY id DESC LIMIT 1),
        (SELECT name FROM seat_exam WHERE class_id=c.id ORDER BY is_current DESC, exam_date DESC, id DESC LIMIT 1)
        FROM seat_class c WHERE c.active=1 ORDER BY c.id").map_err(|error| error.to_string())?;
    let rows = query.query_map([], |row| Ok(DashboardClass {
        id: row.get(0)?, name: row.get(1)?, school_year: row.get(2)?, term: row.get(3)?,
        students: row.get(4)?, exams: row.get(5)?, layouts: row.get(6)?, max_seats: row.get(7)?,
        rules: row.get(8)?, plans: row.get(9)?, draft_plans: row.get(10)?,
        active_plan_name: row.get(11)?, latest_exam_name: row.get(12)?,
    })).map_err(|error| error.to_string())?;
    let result = rows.collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string());
    result
}

#[tauri::command]
fn list_records(database: State<'_, Database>, resource: String, class_id: Option<i64>) -> Result<Vec<Value>, String> {
    let connection = database.connection()?;
    database::list(&connection, &resource, class_id)
}

#[tauri::command]
fn save_record(database: State<'_, Database>, resource: String, data: Map<String, Value>, expected: Option<Map<String, Value>>) -> Result<i64, String> {
    let mut connection = database.connection()?;
    database::save_checked(&mut connection, &resource, data, expected)
}

#[tauri::command]
fn deactivate_records(database: State<'_, Database>, resource: String, class_id: Option<i64>, expected: Vec<Map<String, Value>>) -> Result<(), String> {
    let mut connection = database.connection()?;
    database::deactivate_records(&mut connection, &resource, class_id, expected)
}

#[tauri::command]
fn save_layout(
    database: State<'_, Database>,
    class_id: i64,
    classroom_id: i64,
    expected_rows: i64,
    expected_columns: i64,
    changes: Vec<database::PositionChange>,
) -> Result<(), String> {
    let mut connection = database.connection()?;
    database::save_layout(&mut connection, class_id, classroom_id, expected_rows, expected_columns, &changes)
}

#[tauri::command]
fn save_classroom_with_layout(database: State<'_, Database>, data: Map<String, Value>, expected: Option<Map<String, Value>>, changes: Vec<database::PositionChange>) -> Result<i64, String> {
    let mut connection = database.connection()?;
    database::save_classroom_with_layout(&mut connection, data, expected, &changes)
}

#[tauri::command]
fn copy_class(database: State<'_, Database>, options: database::CopyOptions) -> Result<database::CopyResult, String> {
    let mut connection = database.connection()?;
    database::copy_class(&mut connection, options)
}

#[tauri::command]
fn list_exams(database: State<'_, Database>, class_id: i64) -> Result<Vec<scores::Exam>, String> {
    let connection = database.connection()?;
    scores::exams(&connection, class_id)
}

#[tauri::command]
fn save_exam(database: State<'_, Database>, exam: scores::Exam, expected: Option<scores::Exam>) -> Result<i64, String> {
    let mut connection = database.connection()?;
    scores::save_exam(&mut connection, exam, expected)
}

#[tauri::command]
fn list_scores(database: State<'_, Database>, exam_id: i64) -> Result<Vec<scores::ScoreRow>, String> {
    let connection = database.connection()?;
    scores::score_rows(&connection, exam_id)
}

#[tauri::command]
fn score_distribution(database: State<'_, Database>, exam_id: i64, subject_id: Option<i64>) -> Result<score_analytics::Distribution, String> {
    let connection = database.connection()?;
    score_analytics::score_distribution(&connection, exam_id, subject_id)
}

#[tauri::command]
fn compare_exams(database: State<'_, Database>, class_id: i64, base_exam_id: i64, target_exam_id: i64, subject_name: Option<String>) -> Result<score_analytics::Comparison, String> {
    let connection = database.connection()?;
    score_analytics::compare_exams(&connection, class_id, base_exam_id, target_exam_id, subject_name)
}

#[tauri::command]
fn student_score_trend(database: State<'_, Database>, class_id: i64, student_id: i64, subject_name: Option<String>) -> Result<score_analytics::StudentTrend, String> {
    let connection = database.connection()?;
    score_analytics::student_score_trend(&connection, class_id, student_id, subject_name)
}

#[tauri::command]
fn list_review_students(database: State<'_, Database>, class_id: i64) -> Result<Vec<score_analytics::ReviewStudent>, String> {
    let connection = database.connection()?;
    score_analytics::list_review_students(&connection, class_id)
}

#[tauri::command]
fn sync_score_levels(database: State<'_, Database>, exam_id: i64) -> Result<usize, String> {
    let mut connection = database.connection()?;
    scores::sync_levels(&mut connection, exam_id)
}

#[tauri::command]
fn save_scores(database: State<'_, Database>, exam_id: i64, input: Vec<scores::ScoreInput>, expected: Option<String>, remarks: Option<Vec<scores::ScoreRemark>>) -> Result<(), String> {
    let mut connection = database.connection()?;
    if let Some(remarks) = remarks { scores::save_score_changes(&mut connection, exam_id, input, remarks, expected) }
    else { scores::save_scores(&mut connection, exam_id, input, expected) }
}

#[tauri::command]
fn remove_score(database: State<'_, Database>, exam_id: i64, student_id: i64, expected: String) -> Result<(), String> {
    let mut connection = database.connection()?;
    scores::remove_score(&mut connection, exam_id, student_id, &expected)
}

#[tauri::command]
fn preview_scores(database: State<'_, Database>, exam_id: i64, bytes: Vec<u8>) -> Result<spreadsheet::ScorePreview, String> {
    let connection = database.connection()?;
    spreadsheet::score_preview(&connection, exam_id, bytes)
}

#[tauri::command]
async fn score_template<R: Runtime>(
    window: WebviewWindow<R>,
    exam_id: i64,
    locale: Option<String>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = {
            let database = window.try_state::<Database>().ok_or("数据库锁不可用")?;
            let connection = database.connection()?;
            spreadsheet::score_template(&connection, exam_id)?
        };
        let locale = locale.as_deref();
        let title = localization::dialog_text(locale, "另存为成绩导入模板");
        let filename = localization::dialog_text(locale, "成绩导入模板.xlsx");
        plan_export::save_export(&window, &bytes, "xlsx", title, filename)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn export_scores<R: Runtime>(
    window: WebviewWindow<R>,
    exam_id: i64,
    by_student_no: bool,
    locale: Option<String>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = {
            let database = window.try_state::<Database>().ok_or("数据库锁不可用")?;
            let connection = database.connection()?;
            spreadsheet::score_workbook(&connection, exam_id, true, by_student_no)?
        };
        let locale = locale.as_deref();
        let title = localization::dialog_text(locale, "另存为成绩表");
        let filename = localization::dialog_text(locale, "考试成绩.xlsx");
        plan_export::save_export(&window, &bytes, "xlsx", title, filename)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn export_records<R: Runtime>(
    window: WebviewWindow<R>,
    resource: String,
    class_id: Option<i64>,
    ids: Vec<i64>,
    locale: Option<String>,
    filename: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut records = {
            let database = window.try_state::<Database>().ok_or("数据库锁不可用")?;
            let connection = database.connection()?;
            database::list(&connection, &resource, class_id)?
        };
        let ids: std::collections::HashSet<_> = ids.into_iter().collect();
        records.retain(|item| item["id"].as_i64().is_some_and(|id| ids.contains(&id)));
        let bytes = spreadsheet::records_workbook(&resource, &records)?;
        let title = localization::dialog_text(locale.as_deref(), "另存为基础资料");
        plan_export::save_export(&window, &bytes, "xlsx", title, &filename)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn preview_students(database: State<'_, Database>, class_id: i64, bytes: Vec<u8>, update_existing: Option<bool>) -> Result<spreadsheet::StudentPreview, String> {
    let connection = database.connection()?;
    spreadsheet::student_preview(&connection, class_id, bytes, update_existing.unwrap_or(false))
}

#[tauri::command]
fn import_students(database: State<'_, Database>, class_id: i64, students: Vec<spreadsheet::StudentImport>, expected: String, update_existing: Option<bool>) -> Result<(), String> {
    let mut connection = database.connection()?;
    spreadsheet::save_students(&mut connection, class_id, students, expected, update_existing.unwrap_or(false))
}

#[tauri::command]
fn student_template() -> Result<Vec<u8>, String> { spreadsheet::student_template() }

#[tauri::command]
fn list_subject_templates(database: State<'_, Database>) -> Result<Vec<scores::SubjectTemplate>, String> {
    let connection = database.connection()?;
    scores::subject_templates(&connection)
}

#[tauri::command]
fn save_subject_template(database: State<'_, Database>, subject: scores::SubjectTemplate, expected: Option<scores::SubjectTemplate>) -> Result<(), String> {
    let mut connection = database.connection()?;
    scores::save_subject_template(&mut connection, subject, expected)
}

#[tauri::command]
fn lock_app(
    lock: State<'_, app_lock::AppLock>,
    sessions: State<'_, import_session::ImportSessions>,
) -> Result<app_lock::AppLockStatus, String> {
    app_lock::lock_with_import_sessions(lock, Some(&sessions))
}

fn with_commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    let dispatch: fn(tauri::ipc::Invoke<R>) -> bool = tauri::generate_handler![desktop_status, dashboard_summary, dashboard_insights::class_dashboard_insights, dashboard_insights::global_search, student_memos::list_student_memos, student_memos::add_student_memo, student_memos::delete_student_memo, list_records, save_record, deactivate_records, save_layout, save_classroom_with_layout, copy_class, list_exams, save_exam, list_scores, score_distribution, compare_exams, student_score_trend, list_review_students, sync_score_levels, save_scores, remove_score, preview_scores, score_template, export_scores, export_records, preview_students, import_students, student_template, list_subject_templates, save_subject_template,
        plan_commands::inspect_plan_inputs, plan_commands::new_manual_plan, plan_commands::generate_plan, plan_commands::regenerate_plan, plan_commands::generate_rotation_plan, plan_commands::regenerate_rotation_plan, plan_commands::evaluate_rotation, plan_commands::adjust_plan, plan_commands::list_plans, plan_commands::open_plan, plan_commands::save_plan, plan_commands::save_active_plan, plan_commands::activate_plan, plan_commands::copy_plan, plan_commands::plan_export_sheet, plan_commands::export_plan_workbook, plan_commands::export_plan_image,
        recovery::recovery_status, recovery::export_backup, recovery::inspect_backup, recovery::apply_backup, recovery::discard_backup, recovery::retry_rollback,
        import_session::open_import_workbook, import_session::inspect_import_sheet, import_session::preview_mapped_import,
        import_session::commit_mapped_import, import_session::discard_import_session,
        groups::list_group_inputs, groups::generate_groups, groups::export_groups,
        exam_rooms::list_exam_room_sources, exam_rooms::list_exam_arrangements, exam_rooms::get_exam_arrangement,
        exam_rooms::save_exam_arrangement, exam_rooms::duplicate_exam_arrangement, exam_rooms::delete_exam_arrangement,
        exam_rooms::generate_exam_arrangement, exam_rooms::validate_exam_arrangement,
        exam_rooms::export_exam_workbook, exam_rooms::export_exam_class_roster, exam_rooms::export_exam_room_image,
        ai::ai_settings, ai::save_ai_settings, ai::test_ai_connection, ai::list_ai_profiles, ai::save_ai_profile,
        ai::change_ai_profile, ai::test_ai_profile, ai::fetch_ai_models, ai::prepare_ai, ai::run_ai, ai::cancel_ai, ai::fallback_ai,
        about::about_info, about::check_app_update, about::download_update_asset,
        app_lock::app_lock_status, app_lock::unlock_app, app_lock::recover_app_lock,
        lock_app, app_lock::setup_app_lock, app_lock::change_app_lock_password,
        app_lock::regenerate_recovery_code, app_lock::update_app_lock_settings, app_lock::disable_app_lock];
    builder
        .manage(DatabaseEpoch::default())
        .manage(import_session::ImportSessions::default())
        .invoke_handler(move |invoke: tauri::ipc::Invoke<R>| {
        let public = matches!(invoke.message.command(), "app_lock_status" | "unlock_app" | "recover_app_lock");
        if !public {
            if let Err(error) = app_lock::ensure_unlocked(invoke.message.webview().app_handle()) {
                invoke.resolver.reject(error);
                return true;
            }
        }
        dispatch(invoke)
    })
}

fn main() {
    with_commands(tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let storage = recovery::Storage::new(directory.clone())?;
            app.manage(app_lock::AppLock::load(directory.clone()));
            let (connection, blocked) = storage.open().map_err(std::io::Error::other)?;
            app.manage(Database(Mutex::new(connection), AtomicBool::new(blocked)));
            app.manage(storage);
            app.manage(ai::AiState::new(directory, app.config().identifier.clone()));
            Ok(())
        }))
        .run(tauri::generate_context!())
        .expect("运行班伴桌面应用失败");
}
