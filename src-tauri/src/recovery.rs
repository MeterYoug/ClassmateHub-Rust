use crate::{database, plans, seating, Database};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tempfile::{NamedTempFile, TempPath};
use uuid::Uuid;

const PRODUCT_ID: i64 = 0x434D4852;
const EXTENSION: &str = "classmatehub-backup";
const POINT: &str = "before-restore.classmatehub-backup";
const PENDING: &str = "restore.pending";
const BACKUP_REMINDER: &str = "backup_reminder.json";

pub struct Storage {
    directory: PathBuf,
    _instance: File,
    staged: Mutex<Option<(String, TempPath)>>,
    startup_notice: Mutex<Option<String>>,
}

#[derive(Serialize)]
pub struct Status {
    pending: bool,
    recovery_point: Option<String>,
    notice: Option<String>,
}

#[derive(Serialize)]
pub struct Summary {
    token: String,
    source_name: String,
    version: i64,
    incoming: Counts,
    current: Counts,
}

#[derive(Serialize)]
struct Counts {
    classes: i64,
    students: i64,
    exams: i64,
    plans: i64,
    exam_arrangements: i64,
}

#[derive(Serialize)]
pub struct Outcome {
    status: &'static str,
    message: String,
}

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("无效的目标目录"))?;
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

impl Storage {
    pub fn data_dir(&self) -> &Path {
        &self.directory
    }

    pub fn new(directory: PathBuf) -> io::Result<Self> {
        let instance = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("instance.lock"))?;
        instance
            .try_lock()
            .map_err(|_| io::Error::other("同一数据目录已有班伴实例运行"))?;
        Ok(Self {
            directory,
            _instance: instance,
            staged: Mutex::new(None),
            startup_notice: Mutex::new(None),
        })
    }

    fn db_path(&self) -> PathBuf {
        self.directory.join("classmate_hub.db")
    }
    fn point(&self) -> PathBuf {
        self.directory.join(POINT)
    }
    fn marker(&self) -> PathBuf {
        self.directory.join(PENDING)
    }
    fn backup_reminder_path(&self) -> PathBuf {
        self.directory.join(BACKUP_REMINDER)
    }
    pub(crate) fn last_backup_epoch_secs(&self) -> Option<u64> {
        let content = fs::read_to_string(self.backup_reminder_path()).ok()?;
        let value: serde_json::Value = serde_json::from_str(&content).ok()?;
        value.get("last_backup_epoch_secs")?.as_u64()
    }
    pub(crate) fn record_backup_exported(&self) {
        let Ok(duration) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
            return;
        };
        let payload = serde_json::json!({ "last_backup_epoch_secs": duration.as_secs() });
        if let Ok(bytes) = serde_json::to_vec(&payload) {
            let _ = write_atomic(&self.backup_reminder_path(), &bytes);
        }
    }

    pub fn open(&self) -> Result<(Connection, bool), String> {
        if self.marker().try_exists().map_err(error)? {
            return match self.rollback() {
                Ok(connection) => {
                    *self.startup_notice.lock().map_err(error)? =
                        Some("检测到上次恢复中断，已回退到恢复前的数据".into());
                    Ok((connection, false))
                }
                Err(reason) => {
                    *self.startup_notice.lock().map_err(error)? =
                        Some(format!("恢复中断且回退未完成：{reason}"));
                    Ok((Connection::open_in_memory().map_err(error)?, true))
                }
            };
        }
        let mut connection = Connection::open(self.db_path()).map_err(error)?;
        database::initialize(&mut connection)?;
        Ok((connection, false))
    }

    fn rollback(&self) -> Result<Connection, String> {
        let source = open_readonly(&self.point())?;
        let staged = self.stage_backup(&source, version(&source)?)?;
        let source = open_readonly(&staged)?;
        let mut target = Connection::open(self.db_path()).map_err(error)?;
        copy_database(&source, &mut target)?;
        drop(target);
        let connection = self.verify_live()?;
        fs::remove_file(self.marker()).map_err(error)?;
        Ok(connection)
    }

    fn verify_live(&self) -> Result<Connection, String> {
        let mut connection =
            Connection::open_with_flags(self.db_path(), OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(error)?;
        validate(&connection, database::VERSION, true)?;
        database::initialize(&mut connection)?;
        Ok(connection)
    }

    fn stage_backup(&self, source: &Connection, version: i64) -> Result<TempPath, String> {
        if !(1..=database::VERSION).contains(&version) {
            return Err("备份版本无法识别或高于当前应用".into());
        }
        let product: i64 = source
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(|_| "无法识别备份的产品标识")?;
        if product != PRODUCT_ID {
            return Err("请选择班伴生成的备份文件".into());
        }
        let temp = NamedTempFile::new_in(&self.directory)
            .map_err(error)?
            .into_temp_path();
        let mut staged = Connection::open(&temp).map_err(error)?;
        copy_database(source, &mut staged)?;
        validate(&staged, version, true)?;
        if version < database::VERSION {
            database::initialize(&mut staged)?;
            validate(&staged, database::VERSION, true)?;
        }
        Ok(temp)
    }

    fn inspect(&self, database: &Database, path: &Path) -> Result<Summary, String> {
        *self.staged.lock().map_err(error)? = None;
        let metadata = fs::metadata(path).map_err(error)?;
        if !metadata.is_file() {
            return Err("请选择可读取的备份文件".into());
        }
        let source = open_readonly(path)?;
        let version = version(&source).map_err(|_| "备份文件损坏或无法识别")?;
        let temp = self.stage_backup(&source, version)?;
        let staged = open_readonly(&temp)?;
        let incoming = counts(&staged)?;
        let current = counts(&*database.connection()?)?;
        drop(staged);
        let token = Uuid::new_v4().to_string();
        *self.staged.lock().map_err(error)? = Some((token.clone(), temp));
        Ok(Summary {
            token,
            source_name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            version,
            incoming,
            current,
        })
    }

    #[cfg(test)]
    fn restore(&self, database: &Database, token: &str) -> Result<Outcome, String> {
        self.restore_with_sessions(database, token, None, None, None)
    }

    fn restore_with_sessions(
        &self,
        database: &Database,
        token: &str,
        sessions: Option<&crate::import_session::ImportSessions>,
        lock: Option<&crate::app_lock::AppLock>,
        epoch: Option<&crate::DatabaseEpoch>,
    ) -> Result<Outcome, String> {
        let path = {
            let mut staged = self.staged.lock().map_err(error)?;
            if !staged.as_ref().is_some_and(|(id, _)| id == token) {
                return Err("预检已失效，请重新选择备份".into());
            }
            staged.take().unwrap().1
        };
        self.restore_file(database, &path, || self.verify_live(), sessions, lock, epoch)
    }

    fn restore_file(
        &self,
        database: &Database,
        path: &Path,
        verify: impl FnOnce() -> Result<Connection, String>,
        sessions: Option<&crate::import_session::ImportSessions>,
        lock: Option<&crate::app_lock::AppLock>,
        epoch: Option<&crate::DatabaseEpoch>,
    ) -> Result<Outcome, String> {
        let source = open_readonly(path)?;
        validate(&source, database::VERSION, true)?;
        let mut target = database.connection()?;
        let execute = || {
            write_backup(&target, &self.point())?;
            write_atomic(&self.marker(), b"pending\n").map_err(error)?;
            database.1.store(true, Ordering::Release);
            if let Some(epoch) = epoch {
                epoch.bump();
            }
            let result = copy_database(&source, &mut target)
                .and_then(|_| verify())
                .and_then(|new| {
                    fs::remove_file(self.marker()).map_err(error)?;
                    Ok(new)
                });
            match result {
                Ok(connection) => {
                    *target = connection;
                    if let Some(sessions) = sessions {
                        sessions.clear();
                    }
                    database.1.store(false, Ordering::Release);
                    Ok(Outcome {
                        status: "restored",
                        message: "恢复完成，已加载备份中的数据".into(),
                    })
                }
                Err(reason) => match self.rollback() {
                    Ok(connection) => {
                        *target = connection;
                        if let Some(sessions) = sessions {
                            sessions.clear();
                        }
                        database.1.store(false, Ordering::Release);
                        Ok(Outcome {
                            status: "rolled_back",
                            message: format!("恢复失败，已回退到恢复前的数据：{reason}"),
                        })
                    }
                    Err(_) => Ok(Outcome {
                        status: "blocked",
                        message: format!(
                            "恢复失败且回退未完成，已暂停业务访问。恢复点：{}",
                            self.point().display()
                        ),
                    }),
                },
            }
        };
        if let Some(lock) = lock {
            lock.run_unlocked(execute)
        } else {
            execute()
        }
    }
}

fn open_readonly(path: &Path) -> Result<Connection, String> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(error)?;
    db.pragma_update(None, "trusted_schema", false)
        .map_err(error)?;
    Ok(db)
}

fn copy_database(source: &Connection, target: &mut Connection) -> Result<(), String> {
    let backup = Backup::new(source, target).map_err(error)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(45) {
        match backup.step(256).map_err(error)? {
            StepResult::Done => return Ok(()),
            StepResult::Busy | StepResult::Locked => std::thread::sleep(Duration::from_millis(25)),
            _ => {}
        }
    }
    Err("SQLite 复制超时".into())
}

fn write_backup(source: &Connection, path: &Path) -> Result<(), String> {
    write_backup_checked(source, path, |file| file.persist(path).map_err(error))
}

fn write_backup_checked(
    source: &Connection,
    path: &Path,
    persist: impl FnOnce(NamedTempFile) -> Result<File, String>,
) -> Result<(), String> {
    let directory = path.parent().ok_or("保存路径无效")?;
    let file = NamedTempFile::new_in(directory).map_err(error)?;
    let mut snapshot = Connection::open(file.path()).map_err(error)?;
    copy_database(source, &mut snapshot)?;
    snapshot
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(error)?;
    snapshot
        .pragma_update(None, "application_id", PRODUCT_ID)
        .map_err(error)?;
    validate(&snapshot, database::VERSION, true)?;
    snapshot.close().map_err(|(_, e)| error(e))?;
    file.as_file().sync_all().map_err(error)?;
    persist(file)?;
    Ok(())
}

fn version(db: &Connection) -> Result<i64, String> {
    db.pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(error)
}

fn schema(db: &Connection) -> Result<Vec<(String, String, String)>, String> {
    let mut stmt = db
        .prepare("SELECT type,name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type,name")
        .map_err(error)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, String>(2)?.replace("\r\n", "\n"),
            ))
        })
        .map_err(error)?;
    rows.collect::<Result<_, _>>().map_err(error)
}

fn validate(db: &Connection, expected: i64, check_id: bool) -> Result<(), String> {
    let id: i64 = db
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(error)?;
    if (check_id && id != PRODUCT_ID) || version(db)? != expected {
        return Err("产品标识或备份版本不匹配".into());
    }
    if schema(db)? != schema(&database::schema_at(expected).map_err(error)?)? {
        return Err("备份的表结构不符合该版本".into());
    }
    let mut check = db.prepare("PRAGMA integrity_check").map_err(error)?;
    let mut results = check.query([]).map_err(error)?;
    if results
        .next()
        .map_err(error)?
        .map(|r| r.get::<_, String>(0))
        .transpose()
        .map_err(error)?
        .as_deref()
        != Some("ok")
        || results.next().map_err(error)?.is_some()
        || db
            .prepare("PRAGMA foreign_key_check")
            .map_err(error)?
            .exists([])
            .map_err(error)?
    {
        return Err("备份未通过数据库完整性或外键检查".into());
    }
    if expected >= 5 {
        let mut stmt = db
            .prepare("SELECT id,class_id FROM seat_plan")
            .map_err(error)?;
        let records = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(error)?;
        for row in records {
            let (plan_id, class_id) = row.map_err(error)?;
            let plan = plans::read(db, plan_id).map_err(|_| "备份中有无法读取的历史方案")?;
            if class_id != plan.snapshot.class_id
                || (plan.confirmed && plan.assignments.is_empty())
                || seating::validate_placements(&plan.snapshot, &plan.assignments, false).is_err()
            {
                return Err("备份中有不完整或违反硬约束的历史方案".into());
            }
        }
    }
    if expected >= 6 {
        let mut stmt = db.prepare("SELECT id FROM exam_arrangement").map_err(error)?;
        let records = stmt.query_map([], |row| row.get::<_, i64>(0)).map_err(error)?;
        for id in records {
            crate::exam_rooms::validate_stored(db, id.map_err(error)?)
                .map_err(|_| "备份中有不完整或违反约束的考场方案")?;
        }
    }
    if expected >= 7 {
        let mut stmt = db
            .prepare("SELECT category, content FROM seat_student_memo")
            .map_err(error)?;
        let records = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(error)?;
        for row in records {
            let (category, content) = row.map_err(error)?;
            let count = content.trim().chars().count();
            if !crate::student_memos::is_valid_category(&category) || !(1..=500).contains(&count) {
                return Err("备份中有无效的学生跟进备忘记录".into());
            }
        }
    }
    Ok(())
}

fn counts(db: &Connection) -> Result<Counts, String> {
    db.query_row("SELECT (SELECT count(*) FROM seat_class),(SELECT count(*) FROM seat_student),(SELECT count(*) FROM seat_exam),(SELECT count(*) FROM seat_plan),(SELECT count(*) FROM exam_arrangement)", [],
        |row| Ok(Counts {classes:row.get(0)?,students:row.get(1)?,exams:row.get(2)?,plans:row.get(3)?,exam_arrangements:row.get(4)?})).map_err(error)
}

#[tauri::command]
pub fn recovery_status(
    storage: State<'_, Storage>,
    database: State<'_, Database>,
) -> Result<Status, String> {
    let point = storage.point();
    Ok(Status {
        pending: database.1.load(Ordering::Acquire),
        recovery_point: point
            .try_exists()
            .map_err(error)?
            .then(|| point.display().to_string()),
        notice: storage.startup_notice.lock().map_err(error)?.take(),
    })
}

#[tauri::command]
pub async fn export_backup<R: tauri::Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    locale: Option<String>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let locale = locale.as_deref();
        let name = crate::localization::dialog_text(locale, "班伴备份");
        let Some(path) = rfd::FileDialog::new()
            .set_parent(&window)
            .set_title(crate::localization::dialog_text(locale, "导出班伴备份"))
            .set_file_name(format!("{name}.{EXTENSION}"))
            .add_filter(name, &[EXTENSION])
            .save_file()
        else {
            return Ok(false);
        };
        crate::app_lock::ensure_unlocked(&app)?;
        let storage = app.state::<Storage>();
        let parent = path
            .parent()
            .ok_or("保存路径无效")?
            .canonicalize()
            .map_err(error)?;
        if parent.starts_with(storage.directory.canonicalize().map_err(error)?)
            || path.extension().and_then(|e| e.to_str()) != Some(EXTENSION)
        {
            return Err("请选择应用数据目录之外的班伴备份文件".into());
        }
        let database = app.state::<Database>();
        let connection = database.connection()?;
        crate::app_lock::ensure_unlocked(&app)?;
        write_backup_checked(&connection, &path, |file| {
            crate::app_lock::with_unlocked(&app, || file.persist(&path).map_err(error))
        })?;
        storage.record_backup_exported();
        Ok(true)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn inspect_backup<R: tauri::Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    locale: Option<String>,
) -> Result<Option<Summary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let locale = locale.as_deref();
        let Some(path) = rfd::FileDialog::new()
            .set_parent(&window)
            .set_title(crate::localization::dialog_text(locale, "选择班伴备份"))
            .add_filter(crate::localization::dialog_text(locale, "班伴备份"), &[EXTENSION])
            .pick_file()
        else {
            return Ok(None);
        };
        crate::app_lock::ensure_unlocked(&app)?;
        app.state::<Storage>()
            .inspect(&app.state::<Database>(), &path)
            .map(Some)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn apply_backup<R: tauri::Runtime>(
    app: AppHandle<R>,
    token: String,
) -> Result<Outcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::app_lock::ensure_unlocked(&app)?;
        let lock = app
            .try_state::<crate::app_lock::AppLock>()
            .ok_or(crate::app_lock::UNAVAILABLE)?;
        app.state::<Storage>().restore_with_sessions(
            &app.state::<Database>(),
            &token,
            Some(&app.state::<crate::import_session::ImportSessions>()),
            Some(&lock),
            Some(&app.state::<crate::DatabaseEpoch>()),
        )
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub fn discard_backup(storage: State<'_, Storage>, token: String) -> Result<(), String> {
    let mut staged = storage.staged.lock().map_err(error)?;
    if staged.as_ref().is_some_and(|(id, _)| id == &token) {
        *staged = None;
    }
    Ok(())
}

#[tauri::command]
pub async fn retry_rollback<R: tauri::Runtime>(app: AppHandle<R>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let database = app.state::<Database>();
        let mut connection = database.0.lock().map_err(error)?;
        crate::app_lock::with_unlocked(&app, || {
            if !database.1.load(Ordering::Acquire) {
                return Err("当前没有中断的恢复".into());
            }
            *connection = app.state::<Storage>().rollback()?;
            app.state::<crate::DatabaseEpoch>().bump();
            database.1.store(false, Ordering::Release);
            app.state::<crate::import_session::ImportSessions>().clear();
            Ok(())
        })
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class_name(db: &Connection) -> String {
        db.query_row("SELECT name FROM seat_class", [], |r| r.get(0))
            .unwrap()
    }

    fn add_class(db: &Connection, name: &str) {
        db.execute("INSERT INTO seat_class(name,school_stage,grade,term) VALUES(?,'初中','七年级','测试学期')",[name]).unwrap();
    }

    #[test]
    fn pending_version_five_recovery_point_is_upgraded_before_replacing_live_data() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().into()).unwrap();
        let (live, _) = storage.open().unwrap();
        add_class(&live, "Interrupted");
        drop(live);
        let original = database::schema_at(5).unwrap();
        original.pragma_update(None, "user_version", 5).unwrap();
        original.pragma_update(None, "application_id", PRODUCT_ID).unwrap();
        add_class(&original, "Before restore");
        let mut point = Connection::open(storage.point()).unwrap();
        copy_database(&original, &mut point).unwrap();
        drop(point);
        write_atomic(&storage.marker(), b"pending\n").unwrap();

        let (recovered, blocked) = storage.open().unwrap();
        assert!(!blocked && !storage.marker().exists());
        assert_eq!(version(&recovered).unwrap(), database::VERSION);
        assert_eq!(class_name(&recovered), "Before restore");
        assert_eq!(counts(&recovered).unwrap().exam_arrangements, 0);
        assert_eq!(version(&open_readonly(&storage.point()).unwrap()).unwrap(), 5);
    }

    #[test]
    fn version_six_backup_round_trip_preserves_hand_edits_and_rejects_corrupt_assignments() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().into()).unwrap();
        let (live, _) = storage.open().unwrap();
        live.execute_batch(r#"
            INSERT INTO exam_arrangement(id,name,confirmed,strategy,fill_mode,numbering_mode,source_class_ids)
            VALUES(1,'Exam',1,'spread_class','sequential','snake_column','[1,2]');
            INSERT INTO exam_arrangement_candidate(id,arrangement_id,student_id,class_id,class_name,student_no,student_name,exam_no)
            VALUES(1,1,11,1,'Class A','007','Candidate A','E0001'),
                  (2,1,21,2,'Class B','007','Candidate B','E0002');
            INSERT INTO exam_arrangement_room(id,arrangement_id,room_order,room_code,room_name,rows,columns,podium,layout_json)
            VALUES(1,1,1,'01','Room A',1,2,'left','[{"row":1,"column":1,"kind":"seat","disabled":true},{"row":1,"column":2,"kind":"seat","disabled":false}]'),
                  (2,1,2,'02','Room B',1,1,'right','[{"row":1,"column":1,"kind":"seat","disabled":false}]');
            INSERT INTO exam_arrangement_seat VALUES(1,1,2,1,2,1),(1,2,1,1,1,0);
        "#).unwrap();
        let backup = directory.path().join("v6.classmatehub-backup");
        write_backup(&live, &backup).unwrap();
        live.execute("DELETE FROM exam_arrangement", []).unwrap();
        let db = Database(Mutex::new(live), Default::default());
        let corrupt_path = directory.path().join("corrupt-v6.classmatehub-backup");
        let mut corrupt = Connection::open(&corrupt_path).unwrap();
        copy_database(&open_readonly(&backup).unwrap(), &mut corrupt).unwrap();
        for (sql, rollback) in [
            ("UPDATE exam_arrangement_seat SET column_number=1 WHERE room_id=1",
                "UPDATE exam_arrangement_seat SET column_number=2 WHERE room_id=1"),
            ("UPDATE exam_arrangement_candidate SET excluded=1 WHERE id=2",
                "UPDATE exam_arrangement_candidate SET excluded=0 WHERE id=2"),
            ("UPDATE exam_arrangement_candidate SET exam_no='' WHERE id=2",
                "UPDATE exam_arrangement_candidate SET exam_no='E0002' WHERE id=2"),
            ("DELETE FROM exam_arrangement_seat WHERE room_id=1",
                "INSERT INTO exam_arrangement_seat VALUES(1,1,2,1,2,1)"),
            ("UPDATE exam_arrangement SET source_class_ids='[]' WHERE id=1",
                "UPDATE exam_arrangement SET source_class_ids='[1,2]' WHERE id=1"),
            ("UPDATE exam_arrangement_room SET room_order=9007199254740993 WHERE id=1",
                "UPDATE exam_arrangement_room SET room_order=1 WHERE id=1"),
        ] {
            corrupt.execute(sql, []).unwrap();
            let failure = storage.inspect(&db, &corrupt_path).err().unwrap();
            assert!(failure.contains("不完整或违反约束"));
            assert_eq!(counts(&db.connection().unwrap()).unwrap().exam_arrangements, 0);
            corrupt.execute(rollback, []).unwrap();
        }
        let summary = storage.inspect(&db, &backup).unwrap();
        assert_eq!((summary.version, summary.current.exam_arrangements, summary.incoming.exam_arrangements), (database::VERSION, 0, 1));
        assert_eq!(storage.restore(&db, &summary.token).unwrap().status, "restored");
        let live = db.connection().unwrap();
        assert_eq!(live.query_row("SELECT room_id,column_number,locked FROM exam_arrangement_seat WHERE candidate_id=2", [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?))).unwrap(), (1, 2, true));
    }

    #[test]
    fn version_seven_backup_preserves_student_memos_and_upgrades_version_six() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().into()).unwrap();
        let (live, _) = storage.open().unwrap();
        live.execute_batch(
            "INSERT INTO seat_class(id,name,school_stage,grade,school_year,term,active) VALUES(1,'一班','初中','七年级','2026-2027','上学期',1);
             INSERT INTO seat_student(id,class_id,student_no,name,active) VALUES(1,1,'001','林知夏',1);
             INSERT INTO seat_student_memo(class_id,student_id,category,content) VALUES(1,1,'care','期中后鼓励谈心');",
        )
        .unwrap();
        let v7_backup = directory.path().join("v7.classmatehub-backup");
        write_backup(&live, &v7_backup).unwrap();
        live.execute("DELETE FROM seat_student_memo", []).unwrap();
        let db = Database(Mutex::new(live), Default::default());

        let summary = storage.inspect(&db, &v7_backup).unwrap();
        assert_eq!(summary.version, 7);
        assert_eq!(storage.restore(&db, &summary.token).unwrap().status, "restored");
        let restored_content: String = db
            .connection()
            .unwrap()
            .query_row("SELECT content FROM seat_student_memo WHERE student_id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(restored_content, "期中后鼓励谈心");

        let v6_source = database::schema_at(6).unwrap();
        v6_source.pragma_update(None, "user_version", 6).unwrap();
        v6_source.pragma_update(None, "application_id", PRODUCT_ID).unwrap();
        add_class(&v6_source, "V6 Class");
        let v6_backup = directory.path().join("v6-old.classmatehub-backup");
        let mut target_file = Connection::open(&v6_backup).unwrap();
        copy_database(&v6_source, &mut target_file).unwrap();
        drop(target_file);
        let upgraded = storage.inspect(&db, &v6_backup).unwrap();
        assert_eq!(upgraded.version, 6);
        assert_eq!(storage.restore(&db, &upgraded.token).unwrap().status, "restored");
        assert_eq!(version(&db.connection().unwrap()).unwrap(), database::VERSION);
    }

    #[test]
    fn deleting_a_restored_draft_preserves_its_neighbor_with_a_large_id() {
        use crate::ipc_tests::call;
        use serde_json::json;
        use std::sync::atomic::AtomicBool;
        use tauri::{test::{mock_builder, mock_context, noop_assets}, WebviewWindowBuilder};

        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().into()).unwrap();
        let (live, blocked) = storage.open().unwrap();
        let db = Database(Mutex::new(live), AtomicBool::new(blocked));
        let backup = directory.path().join("adjacent-ids.classmatehub-backup");
        let mut incoming = Connection::open(&backup).unwrap();
        database::initialize(&mut incoming).unwrap();
        incoming.pragma_update(None, "application_id", PRODUCT_ID).unwrap();
        incoming.execute_batch(r#"
            INSERT INTO exam_arrangement(id,name,strategy,fill_mode,numbering_mode,source_class_ids)
            VALUES(9007199254740992,'Draft A','random','sequential','row_major','[1]'),
                  (9007199254740993,'Draft B','random','sequential','row_major','[1]');
            INSERT INTO exam_arrangement_candidate(id,arrangement_id,student_id,class_id,class_name,student_no,student_name)
            VALUES(1,9007199254740992,11,1,'Class','001','Candidate A'),
                  (2,9007199254740993,12,1,'Class','002','Candidate B');
            INSERT INTO exam_arrangement_room(id,arrangement_id,room_order,room_code,room_name,rows,columns,podium,layout_json)
            VALUES(1,9007199254740992,1,'01','Room A',1,1,'front','[{"row":1,"column":1,"kind":"seat","disabled":false}]'),
                  (2,9007199254740993,1,'01','Room B',1,1,'front','[{"row":1,"column":1,"kind":"seat","disabled":false}]');
            INSERT INTO exam_arrangement_seat VALUES(9007199254740992,1,1,1,1,1),(9007199254740993,2,2,1,1,0);
        "#).unwrap();
        drop(incoming);
        let staged = storage.inspect(&db, &backup).unwrap();
        let app = crate::with_commands(mock_builder()
            .manage(db)
            .manage(storage)
            .manage(crate::app_lock::AppLock::load(directory.path().into())))
            .build(mock_context(noop_assets())).unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        assert_eq!(call(&window, "apply_backup", json!({"token":staged.token})).unwrap()["status"], "restored");

        let list_args = json!({"expectedDbGeneration":2});
        let list = call(&window, "list_exam_arrangements", list_args.clone()).unwrap();
        let plans = list.as_array().unwrap();
        let first = plans.iter().find(|plan| plan["name"] == "Draft A").unwrap();
        let second = plans.iter().find(|plan| plan["name"] == "Draft B").unwrap();
        assert_eq!(first["id"], "9007199254740992");
        assert_eq!(second["id"], "9007199254740993");
        assert_eq!(first["revision"], second["revision"]);
        let first_args = json!({"id":first["id"],"expectedDbGeneration":2});
        let before = call(&window, "get_exam_arrangement", first_args.clone()).unwrap();
        assert_eq!(before["assignments"][0]["locked"], true);
        let opened = call(&window, "get_exam_arrangement", json!({"id":second["id"],"expectedDbGeneration":2})).unwrap();
        assert_eq!(opened["name"], "Draft B");
        assert_eq!(opened["id"], second["id"]);
        assert!(call(&window, "delete_exam_arrangement", json!({
            "id":9007199254740992_i64,"expectedRevision":second["revision"],"expectedDbGeneration":2
        })).is_err());
        call(&window, "delete_exam_arrangement", json!({
            "id":second["id"],"expectedRevision":second["revision"],"expectedDbGeneration":2
        })).unwrap();
        assert_eq!(call(&window, "list_exam_arrangements", list_args).unwrap(), json!([first]));
        assert_eq!(call(&window, "get_exam_arrangement", first_args).unwrap(), before);
    }

    #[test]
    fn restores_the_same_snapshot_and_still_revokes_import_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::new(directory.path().into()).unwrap();
        let (connection, _) = storage.open().unwrap();
        add_class(&connection, "合成班级");
        let path = directory.path().join("same.classmatehub-backup");
        write_backup(&connection, &path).unwrap();
        let database = Database(std::sync::Mutex::new(connection), Default::default());
        let backup = storage.inspect(&database, &path).unwrap();
        let sessions = crate::import_session::ImportSessions::default();
        let bytes = crate::spreadsheet::student_template().unwrap();
        let token = crate::import_session::stage_fixture(&sessions, 1, bytes);
        assert!(!token.is_empty());
        let epoch = crate::DatabaseEpoch::default();
        assert_eq!(storage.restore_with_sessions(&database, &backup.token, Some(&sessions), None, Some(&epoch)).unwrap().status, "restored");
        assert_eq!(epoch.current(), 2);
        assert!(!sessions.has_fixture(&token));
    }

    #[test]
    fn restore_rechecks_app_lock_after_acquiring_database_lock() {
        use std::sync::{Arc, Barrier};

        let directory = tempfile::tempdir().unwrap();
        let storage = Arc::new(Storage::new(directory.path().into()).unwrap());
        let (connection, _) = storage.open().unwrap();
        add_class(&connection, "锁定前原班级");
        let incoming_file = directory.path().join("incoming.classmatehub-backup");
        let mut incoming = Connection::open(&incoming_file).unwrap();
        database::initialize(&mut incoming).unwrap();
        incoming.pragma_update(None, "application_id", PRODUCT_ID).unwrap();
        add_class(&incoming, "备份新班级");
        drop(incoming);

        let database = Arc::new(Database(std::sync::Mutex::new(connection), Default::default()));
        let backup = storage.inspect(&database, &incoming_file).unwrap();
        let lock_dir = tempfile::tempdir().unwrap();
        {
            let setup_app = crate::with_commands(
                tauri::test::mock_builder()
                    .manage(crate::app_lock::AppLock::load(lock_dir.path().into())),
            )
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
            let setup_window = tauri::WebviewWindowBuilder::new(&setup_app, "main", Default::default())
                .build()
                .unwrap();
            tauri::test::get_ipc_response(
                &setup_window,
                tauri::webview::InvokeRequest {
                    cmd: "setup_app_lock".into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: setup_window.url().unwrap(),
                    body: serde_json::json!({"password":"fixture-password"}).into(),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
            .unwrap();
        }
        let sessions = Arc::new(crate::import_session::ImportSessions::default());
        let app = crate::with_commands(
            tauri::test::mock_builder()
                .manage(crate::app_lock::AppLock::load(lock_dir.path().into())),
        )
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        tauri::test::get_ipc_response(
            &window,
            tauri::webview::InvokeRequest {
                cmd: "unlock_app".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: window.url().unwrap(),
                body: serde_json::json!({"password":"fixture-password"}).into(),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .unwrap();
        let app_handle = app.handle().clone();
        let entered = Arc::new(Barrier::new(2));
        let db_guard = database.0.lock().unwrap();
        let storage_thread = Arc::clone(&storage);
        let database_thread = Arc::clone(&database);
        let sessions_thread = Arc::clone(&sessions);
        let entered_thread = Arc::clone(&entered);
        let token = backup.token.clone();
        let worker = std::thread::spawn(move || {
            let lock_state = app_handle.state::<crate::app_lock::AppLock>();
            entered_thread.wait();
            storage_thread.restore_with_sessions(
                &database_thread,
                &token,
                Some(&sessions_thread),
                Some(&lock_state),
                None,
            )
        });
        entered.wait();
        // Give the worker thread a moment to validate backup and block on database mutex, then lock app.
        std::thread::sleep(Duration::from_millis(40));
        tauri::test::get_ipc_response(
            &window,
            tauri::webview::InvokeRequest {
                cmd: "lock_app".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: window.url().unwrap(),
                body: serde_json::json!({}).into(),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .unwrap();
        drop(db_guard);
        assert_eq!(worker.join().unwrap().err().as_deref(), Some(crate::app_lock::LOCKED));
        assert_eq!(class_name(&database.connection().unwrap()), "锁定前原班级");
        assert!(!storage.marker().exists());
    }

    #[test]
    fn restores_exam_eligibility_student_levels_and_saved_desks_together() {
        use crate::scores::{self, ScoreInput, ScoreRemark};
        let temporary = tempfile::tempdir().unwrap();
        let storage = Storage::new(temporary.path().to_path_buf()).unwrap();
        let (mut live, _) = storage.open().unwrap();
        add_class(&live, "合成测试班");
        live.execute_batch("INSERT INTO seat_student(id,class_id,student_no,name) VALUES(1,1,'01','甲'),(2,1,'02','乙');
            INSERT INTO seat_exam(id,class_id,name,rank_grading) VALUES(1,1,'测试',1);
            INSERT INTO seat_exam_subject(id,exam_id,name,full_score) VALUES(1,1,'数学',10000);
            INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(1,1,'教室',1,4,'front');
            INSERT INTO seat_position(class_id,classroom_id,row_number,column_number,kind)
            VALUES(1,1,1,1,'seat'),(1,1,1,2,'aisle'),(1,1,1,3,'seat'),(1,1,1,4,'seat');
            INSERT INTO seat_student_relation(class_id,student_id,other_student_id,kind) VALUES(1,1,2,'NOT_DESKMATE')").unwrap();
        let zero = ScoreInput { student_id: 1, subject_id: 1, value: "0".into() };
        let note = ScoreRemark { student_id: 2, remark: "待补录".into() };
        scores::save_score_changes(&mut live, 1, vec![zero], vec![note], None).unwrap();
        assert_eq!(scores::sync_levels(&mut live, 1).unwrap(), 1);
        let snapshot = plans::snapshot(&live, 1, 1, Some(1)).unwrap();
        let draft = plans::generate(snapshot, 41).unwrap();
        let saved = plans::save(&mut live, draft, true).unwrap();
        let backup = temporary.path().join("exam.classmatehub-backup");
        write_backup(&live, &backup).unwrap();
        scores::save_scores(&mut live, 1, vec![ScoreInput { student_id: 2, subject_id: 1, value: "95".into() }], None).unwrap();
        let database = Database(Mutex::new(live), Default::default());
        let summary = storage.inspect(&database, &backup).unwrap();
        assert_eq!(storage.restore(&database, &summary.token).unwrap().status, "restored");
        let live = database.connection().unwrap();
        let rows = scores::score_rows(&live, 1).unwrap();
        assert_eq!((rows[0].total_score, rows[0].total_rank), (Some(0), Some(1)));
        assert_eq!((rows[1].total_rank, rows[1].remark.as_str()), (None, "待补录"));
        let students = database::list(&live, "students", Some(1)).unwrap();
        assert_eq!(students[0]["score_level"], "A");
        assert_eq!(students[1]["score_level"], "");
        let plan = plans::read(&live, saved.id.unwrap()).unwrap();
        assert_eq!(plan.snapshot, saved.snapshot);
        assert_eq!(plan.assignments, saved.assignments);
    }

    #[test]
    fn v4_backup_is_upgraded_in_staging_and_keeps_business_records() {
        let temporary = tempfile::tempdir().unwrap();
        let storage = Storage::new(temporary.path().to_path_buf()).unwrap();
        let (live, _) = storage.open().unwrap();
        add_class(&live, "恢复前");
        let db = Database(Mutex::new(live), Default::default());
        let old = database::schema_at(4).unwrap();
        old.pragma_update(None, "user_version", 4).unwrap();
        add_class(&old, "旧版班级");
        old.execute_batch("INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(1,1,'旧布局',2,2,'front');
            INSERT INTO seat_position(class_id,classroom_id,row_number,column_number,kind,desk_group) VALUES(1,1,1,1,'seat','旧分组');").unwrap();
        let backup = temporary.path().join("v4.classmatehub-backup");
        let mut backup_db = Connection::open(&backup).unwrap();
        copy_database(&old, &mut backup_db).unwrap();
        backup_db.pragma_update(None, "application_id", PRODUCT_ID).unwrap();
        drop(backup_db);
        let summary = storage.inspect(&db, &backup).unwrap();
        assert_eq!((summary.version, summary.incoming.classes), (4, 1));
        assert_eq!(storage.restore(&db, &summary.token).unwrap().status, "restored");
        let restored = db.connection().unwrap();
        assert_eq!(version(&restored).unwrap(), database::VERSION);
        assert_eq!(class_name(&restored), "旧版班级");
        assert_eq!(database::list(&restored, "positions", Some(1)).unwrap()[0]["desk_group"], "旧分组");
        assert_eq!(version(&open_readonly(&backup).unwrap()).unwrap(), 4);
    }

    #[test]
    fn restore_rechecks_and_rolls_back_after_the_new_database_was_committed() {
        let temporary = tempfile::tempdir().unwrap();
        let storage = Storage::new(temporary.path().to_path_buf()).unwrap();
        assert!(Storage::new(temporary.path().to_path_buf()).is_err());
        let (live, blocked) = storage.open().unwrap();
        assert!(!blocked);
        add_class(&live, "恢复前班级");
        let db = Database(Mutex::new(live), Default::default());
        let mut incoming = Connection::open_in_memory().unwrap();
        database::initialize(&mut incoming).unwrap();
        add_class(&incoming, "备份中的班级");
        let incoming_file = temporary.path().join("incoming.classmatehub-backup");
        write_backup(&incoming, &incoming_file).unwrap();
        let copy_source = temporary.path().join("old.classmatehub-backup");
        let file = Connection::open(&copy_source).unwrap();
        file.execute_batch(include_str!("../migrations/001_init.sql"))
            .unwrap();
        file.pragma_update(None, "user_version", 1).unwrap();
        file.pragma_update(None, "application_id", PRODUCT_ID)
            .unwrap();
        add_class(&file, "旧版班级");
        drop(file);
        let old_preview = storage.inspect(&db, &copy_source).unwrap();
        assert_eq!(old_preview.version, 1);
        assert_eq!(version(&open_readonly(&copy_source).unwrap()).unwrap(), 1);
        let corrupt = temporary.path().join("bad.classmatehub-backup");
        fs::write(&corrupt, b"bad sqlite").unwrap();
        assert!(storage.inspect(&db, &corrupt).is_err());
        assert!(storage.restore(&db, &old_preview.token).is_err());
        assert_eq!(class_name(&db.connection().unwrap()), "恢复前班级");
        let too_new =
            Connection::open(&corrupt.with_file_name("future.classmatehub-backup")).unwrap();
        too_new.pragma_update(None, "user_version", 99).unwrap();
        drop(too_new);
        assert!(storage
            .inspect(&db, &corrupt.with_file_name("future.classmatehub-backup"))
            .is_err());
        let rollback_sessions = crate::import_session::ImportSessions::default();
        let rollback_token = crate::import_session::stage_fixture(
            &rollback_sessions,
            1,
            crate::spreadsheet::student_template().unwrap(),
        );
        let rollback_epoch = crate::DatabaseEpoch::default();
        let outcome = storage
            .restore_file(&db, &incoming_file, || {
                assert_eq!(class_name(&storage.verify_live().unwrap()), "备份中的班级");
                Err("模拟提交后的校验失败".into())
            }, Some(&rollback_sessions), None, Some(&rollback_epoch))
            .unwrap();
        assert_eq!(outcome.status, "rolled_back");
        assert_eq!(rollback_epoch.current(), 2);
        assert!(!rollback_sessions.has_fixture(&rollback_token));
        assert_eq!(class_name(&db.connection().unwrap()), "恢复前班级");
        assert!(!storage.marker().exists());
        let token = storage.inspect(&db, &incoming_file).unwrap().token;
        assert_eq!(storage.restore(&db, &token).unwrap().status, "restored");
        assert_eq!(class_name(&db.connection().unwrap()), "备份中的班级");
        assert_eq!(
            class_name(&open_readonly(&storage.point()).unwrap()),
            "恢复前班级"
        );
        assert!(storage.restore(&db, &token).is_err());
    }

    #[test]
    fn startup_recovers_pending_restore_and_preserves_failed_recovery_point() {
        let temporary = tempfile::tempdir().unwrap();
        let storage = Storage::new(temporary.path().to_path_buf()).unwrap();
        let (live, _) = storage.open().unwrap();
        add_class(&live, "原数据");
        write_backup(&live, &storage.point()).unwrap();
        live.execute("UPDATE seat_class SET name='中断时的新数据'", [])
            .unwrap();
        drop(live);
        write_atomic(&storage.marker(), b"pending\n").unwrap();
        let (live, blocked) = storage.open().unwrap();
        assert!(!blocked && !storage.marker().exists());
        assert_eq!(class_name(&live), "原数据");
        drop(live);
        write_atomic(&storage.marker(), b"pending\n").unwrap();
        fs::write(storage.point(), b"simulated unreadable recovery point").unwrap();
        let (live, blocked) = storage.open().unwrap();
        let database = Database(Mutex::new(live), blocked.into());
        assert!(database.connection().is_err());
        assert!(storage.marker().exists() && storage.point().exists());
    }
}
