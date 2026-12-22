use super::*;
use serde_json::json;
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindow, WebviewWindowBuilder,
};

pub(crate) fn call(window: &WebviewWindow<MockRuntime>, command: &str, body: Value) -> Result<Value, Value> {
    get_ipc_response(window, InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: window.url().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    }).map(|body| body.deserialize::<Value>().unwrap())
}

#[test]
fn app_lock_credentials_and_settings_survive_restart() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("app-lock.json");
    let builder = || with_commands(mock_builder().manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let setup = {
        let app = builder();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        assert_eq!(call(&window, "app_lock_status", json!({})).unwrap()["enabled"], false);
        assert!(!path.exists());
        for password in ["短密码", "      ", "valid\tpassword"] {
            assert!(call(&window, "setup_app_lock", json!({"password":password})).is_err());
        }
        assert!(call(&window, "setup_app_lock", json!({"password":"fixture","idleTimeoutMinutes":6})).is_err());
        let response = call(&window, "setup_app_lock", json!({
            "password":" 多语言密码 ", "idleTimeoutMinutes":5
        })).unwrap();
        let on_disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk["version"], 1);
        assert_eq!(on_disk["idle_timeout_minutes"], 5);
        for field in ["password_hash", "recovery_hash"] {
            assert!(on_disk[field].as_str().unwrap().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        }
        assert_ne!(on_disk["password_hash"], on_disk["recovery_hash"]);
        response
    };
    let code = setup["recovery_code"].as_str().unwrap();
    assert!(code.split('-').count() == 4 && code.split('-').all(|part| part.len() == 4));

    let app = builder();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let status = call(&window, "app_lock_status", json!({})).unwrap();
    assert_eq!(status["locked"], true);
    assert_eq!(status["idle_timeout_minutes"], 5);
    assert_eq!(status.as_object().unwrap().len(), 6);
    assert!(call(&window, "unlock_app", json!({"password":"多语言密码"})).is_err());
    assert_eq!(call(&window, "unlock_app", json!({"password":" 多语言密码 "})).unwrap()["locked"], false);

    assert!(call(&window, "change_app_lock_password", json!({"currentPassword":"incorrect","newPassword":"fixture-B"})).is_err());
    call(&window, "change_app_lock_password", json!({"currentPassword":" 多语言密码 ","newPassword":"fixture-B"})).unwrap();
    let status = call(&window, "update_app_lock_settings", json!({"idleTimeoutMinutes":30})).unwrap();
    assert_eq!(status["idle_timeout_minutes"], 30);
    let regenerated = call(&window, "regenerate_recovery_code", json!({"currentPassword":"fixture-B"})).unwrap();
    let replacement = regenerated["recovery_code"].as_str().unwrap();
    assert_ne!(replacement, code);
    call(&window, "lock_app", json!({})).unwrap();
    assert!(call(&window, "recover_app_lock", json!({"recoveryCode":code,"newPassword":"fixture-C"})).is_err());
    let normalized = replacement.to_ascii_lowercase().replace('-', " ");
    assert!(call(&window, "recover_app_lock", json!({"recoveryCode":normalized,"newPassword":"short"})).is_err());
    let recovered = call(&window, "recover_app_lock", json!({"recoveryCode":normalized,"newPassword":"fixture-C"})).unwrap();
    assert_ne!(replacement, recovered["recovery_code"]);
    assert_eq!(recovered["status"]["locked"], false);
    assert_eq!(recovered["status"]["idle_timeout_minutes"], 30);
    call(&window, "lock_app", json!({})).unwrap();
    assert!(call(&window, "recover_app_lock", json!({"recoveryCode":replacement,"newPassword":"fixture-D"})).is_err());
    assert!(call(&window, "unlock_app", json!({"password":"fixture-B"})).is_err());
    call(&window, "unlock_app", json!({"password":"fixture-C"})).unwrap();
    assert!(call(&window, "disable_app_lock", json!({"currentPassword":"fixture-B"})).is_err());
    assert_eq!(call(&window, "disable_app_lock", json!({"currentPassword":"fixture-C"})).unwrap()["enabled"], false);
    assert!(!path.exists());
    assert_eq!(call(&window, "lock_app", json!({})).unwrap_err(), "尚未开启应用锁");
}

#[test]
fn locked_dispatch_denies_everything_except_authentication_and_preserves_restore_block() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database(Mutex::new(Connection::open_in_memory().unwrap()), AtomicBool::new(true));
    let app = with_commands(mock_builder().manage(db).manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    assert_eq!(call(&window, "lock_app", json!({})).unwrap()["locked"], true);
    for command in [
        "future_command", "desktop_status", "dashboard_summary", "list_records", "save_record",
        "recovery_status", "apply_backup", "retry_rollback", "export_backup", "inspect_backup",
        "export_plan_workbook", "export_plan_image", "export_scores", "export_records", "download_update_asset", "run_ai",
        "generate_rotation_plan", "regenerate_rotation_plan", "evaluate_rotation",
        "lock_app", "setup_app_lock", "change_app_lock_password", "regenerate_recovery_code",
        "update_app_lock_settings", "disable_app_lock",
    ] {
        assert_eq!(call(&window, command, json!({})).unwrap_err(), app_lock::LOCKED, "{command}");
    }
    assert_eq!(call(&window, "app_lock_status", json!({})).unwrap()["locked"], true);
    let mut ran = false;
    assert_eq!(app_lock::with_unlocked(app.handle(), || { ran = true; Ok(()) }).unwrap_err(), app_lock::LOCKED);
    assert!(!ran);
    assert_eq!(call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap()["locked"], false);
    assert!(app.state::<Database>().1.load(std::sync::atomic::Ordering::Acquire));
    assert!(app_lock::ensure_unlocked(app.handle()).is_ok());
    assert!(call(&window, "dashboard_summary", json!({})).is_err());
}

#[test]
fn protected_ipc_rejects_reads_and_writes_when_app_lock_is_missing() {
    let mut connection = Connection::open_in_memory().unwrap();
    database::initialize(&mut connection).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    for (command, payload) in [
        ("dashboard_summary", json!({})),
        ("generate_rotation_plan", json!({})),
        ("regenerate_rotation_plan", json!({})),
        ("evaluate_rotation", json!({})),
        ("list_records", json!({"resource":"classes","classId":null})),
        ("save_record", json!({
            "resource":"classes", "expected":null,
            "data":{"name":"测试班","school_stage":"小学","grade":"一年级","term":"上学期","subjects":"语文","active":1}
        })),
    ] {
        assert_eq!(call(&window, command, payload).unwrap_err(), "应用锁暂不可用", "{command}");
    }
    let database = app.state::<Database>();
    assert!(database::list(&database.connection().unwrap(), "classes", None).unwrap().is_empty());
}

#[test]
fn rotation_ipc_round_trips_context_statistics_locks_and_guarded_activation() {
    let directory = tempfile::tempdir().unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    database::initialize(&mut db).unwrap();
    db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES(1,'测试班','','','');
        INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(1,1,'测试教室',2,2,'front');
        INSERT INTO seat_student(id,class_id,student_no,name) VALUES(1,1,'001','测试甲'),(2,1,'002','测试乙');
        INSERT INTO seat_position(id,class_id,classroom_id,row_number,column_number,kind,desk_group)
          VALUES(1,1,1,1,1,'seat',''),(2,1,1,1,2,'seat',''),(3,1,1,2,1,'seat',''),(4,1,1,2,2,'seat','')").unwrap();
    let base = plans::generate(plans::snapshot(&db, 1, 1, None).unwrap(), 1).unwrap();
    let base = plans::save(&mut db, base, true).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(db), Default::default()))
        .manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let draft = call(&window, "generate_rotation_plan", json!({
        "basePlanId": base.id, "historyPlanIds": [base.id, base.id],
        "examId": null, "keepLocks": true, "seed": 17
    })).unwrap();
    assert!(draft["plan"]["id"].is_null());
    assert_eq!(draft["context"]["reference_plan_ids"], json!([base.id]));
    assert_eq!(draft["context"]["previous_assignments"], json!(base.assignments));
    assert_eq!(draft["report"]["baseline_soft_score"], 0);
    let mut adjusted = draft["plan"].clone();
    let removed = adjusted["assignments"].as_array_mut().unwrap().pop().unwrap();
    adjusted["assignments"][0]["locked"] = json!(true);
    let evaluated = call(&window, "evaluate_rotation", json!({
        "plan": adjusted, "context": draft["context"]
    })).unwrap();
    assert_eq!(evaluated["comparison_status"], "incomplete");
    assert_eq!(evaluated["seated_count"], 1);
    let regenerated = call(&window, "regenerate_rotation_plan", json!({
        "plan": adjusted, "context": draft["context"], "seed": 18
    })).unwrap();
    assert_eq!(regenerated["context"], draft["context"]);
    assert_eq!(regenerated["plan"]["assignments"][0], adjusted["assignments"][0]);
    assert_eq!(regenerated["plan"]["assignments"][1]["student_id"], removed["student_id"]);
    let saved = call(&window, "save_plan", json!({
        "plan": regenerated["plan"], "confirm": false
    })).unwrap();
    let stale = call(&window, "save_plan", json!({
        "plan": saved, "confirm": true, "expectedActive": {"id": base.id, "revision": base.revision + 1}
    })).unwrap_err();
    assert_eq!(stale, "当前启用方案已变更，请重新生成轮换草稿后再确认启用");
    let confirmed = call(&window, "save_plan", json!({
        "plan": saved, "confirm": true, "expectedActive": {"id": base.id, "revision": base.revision}
    })).unwrap();
    assert_eq!(confirmed["id"], saved["id"]);
    assert_eq!(confirmed["confirmed"], true);
    assert_eq!(call(&window, "open_plan", json!({"id": base.id})).unwrap()["archived"], true);
}

#[test]
fn score_review_ipc_requires_app_lock_state_and_round_trips_after_unlock() {
    let directory = tempfile::tempdir().unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    database::initialize(&mut db).unwrap();
    db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES(1,'测试班','','','');
        INSERT INTO seat_student(id,class_id,student_no,name) VALUES(1,1,'001','测试甲');
        INSERT INTO seat_exam(id,class_id,name) VALUES(1,1,'第一次'),(2,1,'第二次');
        INSERT INTO seat_exam_subject(id,exam_id,name,full_score) VALUES(11,1,'数学',10000),(21,2,'数学',15000);
        INSERT INTO seat_student_score(exam_id,student_id,class_id,total_score,total_rank,total_grade)
          VALUES(1,1,1,0,1,'E'),(2,1,1,15000,1,'A');
        INSERT INTO seat_student_score_detail(exam_id,student_id,exam_subject_id,status,score,subject_rank,subject_grade)
          VALUES(1,1,11,'scored',0,1,'E'),(2,1,21,'scored',15000,1,'A')").unwrap();
    let requests = [
        ("score_distribution", json!({"examId":1,"subjectId":11})),
        ("compare_exams", json!({"classId":1,"baseExamId":1,"targetExamId":2,"subjectName":"数学"})),
        ("student_score_trend", json!({"classId":1,"studentId":1,"subjectName":null})),
        ("list_review_students", json!({"classId":1})),
    ];
    let missing = with_commands(mock_builder()).build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&missing, "main", Default::default()).build().unwrap();
    for (command, args) in &requests {
        assert_eq!(call(&window, command, args.clone()).unwrap_err(), "应用锁暂不可用");
    }
    let app = with_commands(mock_builder().manage(Database(Mutex::new(db), Default::default()))
        .manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    call(&window, "lock_app", json!({})).unwrap();
    for (command, args) in &requests {
        assert_eq!(call(&window, command, args.clone()).unwrap_err(), app_lock::LOCKED);
    }
    call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap();
    let [distribution, comparison, trend, students] = requests.map(|(command, args)| call(&window, command, args).unwrap());
    assert_eq!(distribution["zero_score_count"], 1);
    assert_eq!(distribution["rows"][0]["status"], "scored");
    assert_eq!(comparison["comparable_scale"], "rate_only");
    assert_eq!(comparison["rows"][0]["rate_delta_bp"], 10000);
    assert_eq!(trend["points"][0]["score_rate_bp"], 0);
    assert_eq!(trend["points"][1]["exam_name"], "第二次");
    assert_eq!(students[0]["name"], "测试甲");
}

#[test]
fn export_commit_rechecks_the_lock_before_creating_or_replacing_a_file() {
    let directory = tempfile::tempdir().unwrap();
    let mut connection = Connection::open_in_memory().unwrap();
    database::initialize(&mut connection).unwrap();
    connection.execute(
        "INSERT INTO seat_class(id,name,school_stage,grade,term,subjects,active) VALUES(1,'测试班','初中','七年级','上学期','数学',1)",
        [],
    ).unwrap();
    connection.execute(
        "INSERT INTO seat_student(id,class_id,student_no,name,active) VALUES(1,1,'001','测试甲',1)",
        [],
    ).unwrap();
    let exam_id = scores::save_exam(&mut connection, scores::Exam {
        id: 0,
        class_id: 1,
        name: "期中".into(),
        exam_date: "2026-11-01".into(),
        remark: String::new(),
        rank_grading: true,
        is_current: true,
        thresholds: [90, 80, 70, 60],
        subjects: vec![scores::Subject {
            id: 0,
            name: "数学".into(),
            full_score: 10000,
            counts_toward_total: true,
        }],
    }, None).unwrap();
    let score_template = spreadsheet::score_template(&connection, exam_id).unwrap();
    let app = with_commands(mock_builder().manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    let new_file = directory.path().join("new.xlsx");
    let existing_file = directory.path().join("existing.xlsx");
    let original = b"original workbook fixture";
    let workbook = spreadsheet::records_workbook("classes", &[json!({"name":"测试班"})]).unwrap();
    std::fs::write(&existing_file, original).unwrap();

    // Simulate a lock after the save dialog's check and before temporary file creation or rename.
    let empty_dir = tempfile::tempdir().unwrap();
    let untouched_empty = empty_dir.path().join("locked.xlsx");
    let missing_parent = directory.path().join("missing-parent-must-not-be-touched").join("locked.xlsx");
    app_lock::ensure_unlocked(app.handle()).unwrap();
    call(&window, "lock_app", json!({})).unwrap();
    for bytes in [&workbook, &score_template] {
        for path in [&new_file, &existing_file, &untouched_empty, &missing_parent] {
            assert_eq!(plan_export::persist_locked_bytes(app.handle(), path, bytes).unwrap_err(), app_lock::LOCKED);
        }
    }
    assert!(!new_file.exists());
    assert_eq!(std::fs::read_dir(empty_dir.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read(&existing_file).unwrap(), original);

    call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap();
    plan_export::persist_locked_bytes(app.handle(), &existing_file, &workbook).unwrap();
    assert_eq!(std::fs::read(&existing_file).unwrap(), workbook);
    plan_export::persist_locked_bytes(app.handle(), &new_file, &score_template).unwrap();
    assert_eq!(std::fs::read(&new_file).unwrap(), score_template);
}

#[test]
fn unreadable_or_invalid_app_lock_config_fails_closed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("app-lock.json");
    let valid = {
        let app = with_commands(mock_builder().manage(app_lock::AppLock::load(directory.path().into())))
            .build(mock_context(noop_assets())).unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
        serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap()
    };
    let mut invalid_hash = valid.clone();
    invalid_hash["recovery_hash"] = json!("$argon2id$v=19$m=999999,t=2,p=1$not-a-valid-hash");
    let mut version = valid;
    version["version"] = json!(2);
    let verify = |directory: &std::path::Path| {
        let app = with_commands(mock_builder().manage(app_lock::AppLock::load(directory.into())))
            .build(mock_context(noop_assets())).unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let status = call(&window, "app_lock_status", json!({})).unwrap();
        for property in ["enabled", "locked", "corrupted"] {
            assert_eq!(status[property], true);
        }
        assert_eq!(call(&window, "about_info", json!({})).unwrap_err(), app_lock::LOCKED);
        for (command, args) in [
            ("unlock_app", json!({"password":"fixture-password"})),
            ("recover_app_lock", json!({"recoveryCode":"ABCD-ABCD-ABCD-ABCD","newPassword":"fixture-new"})),
        ] {
            assert!(call(&window, command, args).unwrap_err().as_str().unwrap().contains("app-lock.json"));
        }
    };
    for contents in ["{".to_string(), invalid_hash.to_string(), version.to_string()] {
        std::fs::write(&path, contents).unwrap();
        verify(directory.path());
    }
    let unreadable = tempfile::tempdir().unwrap();
    std::fs::create_dir(unreadable.path().join("app-lock.json")).unwrap();
    verify(unreadable.path());
}

#[test]
fn model_discovery_only_sends_credentials_for_the_selected_service() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn models_service(count: usize) -> (String, std::thread::JoinHandle<Vec<Option<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1/chat/completions", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut received = Vec::new();
            for _ in 0..count {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
                assert!(lines.next().unwrap().starts_with("GET /v1/models "));
                let auth = lines.take_while(|line| !line.is_empty())
                    .filter_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("authorization").then(|| value.trim().to_owned())
                    }).last();
                received.push(auth);
                let body = r#"{"data":[{"id":"demo"}]}"#;
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            received
        });
        (endpoint, worker)
    }

    let storage = tempfile::tempdir().unwrap();
    let app = with_commands(mock_builder()
        .manage(ai::AiState::new(storage.path().into(), "test.endpoint".into()))
        .manage(app_lock::AppLock::disabled()))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let (a, received_a) = models_service(1);
    let (b, received_b) = models_service(2);
    let fetch = |endpoint: &str, key: Value| call(&window, "fetch_ai_models", json!({
        "profile":{"id":0,"name":"测试","provider":"CUSTOM","active":true,
            "settings":{"endpoint":endpoint,"model":"demo","timeout_seconds":5}},
        "key":key, "useSavedKey":false
    }));
    let key_a = json!({"endpoint":a,"value":"fixture-A"});
    assert_eq!(fetch(&a, key_a.clone()).unwrap(), json!(["demo"]));
    assert!(fetch(&b, key_a).is_err());
    assert_eq!(fetch(&b, Value::Null).unwrap(), json!(["demo"]));
    assert_eq!(fetch(&b, json!({"endpoint":b,"value":"fixture-B"})).unwrap(), json!(["demo"]));
    assert_eq!(received_a.join().unwrap(), vec![Some("Bearer fixture-A".into())]);
    assert_eq!(received_b.join().unwrap(), vec![None, Some("Bearer fixture-B".into())]);
}

#[test]
fn commands_accept_frontend_payloads_and_preserve_data_across_copy() {
    let mut connection = Connection::open_in_memory().unwrap();
    database::initialize(&mut connection).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default()))
        .manage(app_lock::AppLock::disabled()))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    assert_eq!(call(&window, "desktop_status", json!({})).unwrap(), "本地服务已连接");

    let class_id = call(&window, "save_record", json!({
        "resource":"classes", "expected":null,
        "data":{"name":"测试班","school_stage":"小学","grade":"一年级","term":"上学期","subjects":"语文","active":1}
    })).unwrap().as_i64().unwrap();
    let student_id = call(&window, "save_record", json!({
        "resource":"students", "expected":null,
        "data":{"class_id":class_id,"student_no":"001","name":"测试学生","gender":"","height":170,"eyesight":"","discipline":"","notes":"","active":1}
    })).unwrap().as_i64().unwrap();
    let second_student = call(&window, "save_record", json!({
        "resource":"students", "expected":null,
        "data":{"class_id":class_id,"student_no":"002","name":"另一位学生","gender":"","height":null,"eyesight":"","discipline":"","notes":"","active":1}
    })).unwrap().as_i64().unwrap();
    let relation = json!({"class_id":class_id,"student_id":second_student,"other_student_id":student_id,"kind":"NOT_DESKMATE","active":1});
    call(&window, "save_record", json!({"resource":"relations","data":relation,"expected":null})).unwrap();
    assert!(call(&window, "save_record", json!({"resource":"relations","data":relation,"expected":null})).is_err());
    let classroom_id = call(&window, "save_record", json!({
        "resource":"classrooms", "expected":null,
        "data":{"class_id":class_id,"name":"测试教室","rows":2,"columns":2,"podium":"front","active":1}
    })).unwrap().as_i64().unwrap();
    call(&window, "save_layout", json!({
        "classId":class_id, "classroomId":classroom_id, "expectedRows":2, "expectedColumns":2,
        "changes":[
            {"row_number":1,"column_number":1,"expected":null,"kind":"seat","desk_group":"第一组","active":1},
            {"row_number":1,"column_number":2,"expected":null,"kind":"aisle","desk_group":"","active":1}
        ]
    })).unwrap();
    assert!(call(&window, "save_layout", json!({
        "classId":class_id, "classroomId":classroom_id, "expectedRows":2, "expectedColumns":2,
        "changes":[{"row_number":1,"column_number":1,"expected":null,"kind":"aisle","desk_group":"","active":1}]
    })).is_err());
    let front_rule = json!({"type":"FRONT_ROW","student_id":student_id,"max_row":1}).to_string();
    call(&window, "save_record", json!({
        "resource":"rules", "expected":null,
        "data":{"class_id":class_id,"name":"前排","kind":"HARD","weight":1,"config":front_rule,"active":1}
    })).unwrap();

    let students = call(&window, "list_records", json!({"resource":"students","classId":class_id})).unwrap();
    let original = students[0].clone();
    let mut updated = original.clone();
    updated["name"] = json!("更新学生");
    call(&window, "save_record", json!({"resource":"students","data":updated,"expected":original})).unwrap();
    assert!(call(&window, "save_record", json!({"resource":"students","data":updated,"expected":original})).is_err());

    let copied = call(&window, "copy_class", json!({
        "options":{"source_id":class_id,"name":"新学期","term":"下学期","students":true,"relations":true,"rules":true,"classrooms":true}
    })).unwrap();
    assert_eq!(copied["skipped_rules"], 0);
    assert_eq!(copied["adjusted_rules"], 0);
    let copied = copied["class_id"].as_i64().unwrap();
    let copied_students = call(&window, "list_records", json!({"resource":"students","classId":copied})).unwrap();
    let copied_rules = call(&window, "list_records", json!({"resource":"rules","classId":copied})).unwrap();
    let copied_positions = call(&window, "list_records", json!({"resource":"positions","classId":copied})).unwrap();
    let copied_relations = call(&window, "list_records", json!({"resource":"relations","classId":copied})).unwrap();
    let config: Value = serde_json::from_str(copied_rules[0]["config"].as_str().unwrap()).unwrap();
    assert_eq!(copied_students[0]["name"], "更新学生");
    assert_ne!(copied_students[0]["id"], student_id);
    assert_eq!(config["student_id"], copied_students[0]["id"]);
    assert_eq!(copied_positions.as_array().unwrap().len(), 2);
    assert_eq!(copied_relations.as_array().unwrap().len(), 1);
    assert_eq!(copied_relations[0]["student_id"], copied_students[0]["id"]);
    assert_eq!(copied_relations[0]["other_student_id"], copied_students[1]["id"]);
}

#[test]
fn ipc_can_disable_legacy_rule_without_changing_its_config() {
    let mut connection = Connection::open_in_memory().unwrap();
    database::initialize(&mut connection).unwrap();
    connection.execute(
        "INSERT INTO seat_class(id,name,school_stage,grade,term,subjects,active) VALUES(1,'测试班','','','','',1)", []
    ).unwrap();
    let config = r#"  {"type":"FRONT_ROW"}  "#;
    connection.execute(
        "INSERT INTO seat_rule(class_id,name,kind,weight,config,active) VALUES(1,'旧规则','HARD',1,?1,1)", [config]
    ).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default()))
        .manage(app_lock::AppLock::disabled()))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let original = call(&window, "list_records", json!({"resource":"rules","classId":1})).unwrap()[0].clone();
    let mut disabled = original.clone();
    disabled["active"] = json!(0);
    call(&window, "save_record", json!({"resource":"rules","data":disabled,"expected":original})).unwrap();
    let stored = call(&window, "list_records", json!({"resource":"rules","classId":1})).unwrap()[0].clone();
    assert_eq!(stored["config"], config);
    assert_eq!(stored["active"], 0);
    let mut enabled = stored.clone();
    enabled["active"] = json!(1);
    assert!(call(&window, "save_record", json!({"resource":"rules","data":enabled,"expected":stored})).is_err());
}

#[test]
fn ipc_persists_complete_class_data_across_reopening() {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target")
        .join(format!("phase2-ipc-reopen-{}-{stamp}.db", std::process::id()));
    let resources = ["students", "classrooms", "positions", "rules", "relations"];
    let (class_id, before) = {
        let mut connection = Connection::open(&path).unwrap();
        database::initialize(&mut connection).unwrap();
        let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default()))
            .manage(app_lock::AppLock::disabled()))
            .build(mock_context(noop_assets())).unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let class_id = call(&window, "save_record", json!({
            "resource":"classes","expected":null,
            "data":{"name":"测试班","school_stage":"小学","grade":"一年级","term":"上学期","subjects":"语文","active":1}
        })).unwrap().as_i64().unwrap();
        let student = |number| call(&window, "save_record", json!({
            "resource":"students","expected":null,
            "data":{"class_id":class_id,"student_no":number,"name":"测试学生","gender":"","height":170,"eyesight":"","discipline":"","notes":"","active":1}
        })).unwrap().as_i64().unwrap();
        let first = student("001");
        let second = student("002");
        call(&window, "save_record", json!({
            "resource":"relations","expected":null,
            "data":{"class_id":class_id,"student_id":first,"other_student_id":second,"kind":"NOT_DESKMATE","active":1}
        })).unwrap();
        call(&window, "save_record", json!({
            "resource":"rules","expected":null,
            "data":{"class_id":class_id,"name":"前排","kind":"HARD","weight":1,
                "config":json!({"type":"FRONT_ROW","student_id":first,"max_row":1}).to_string(),"active":1}
        })).unwrap();
        let classroom = call(&window, "save_record", json!({
            "resource":"classrooms","expected":null,
            "data":{"class_id":class_id,"name":"教室","rows":2,"columns":2,"podium":"front","active":1}
        })).unwrap().as_i64().unwrap();
        call(&window, "save_layout", json!({
            "classId":class_id,"classroomId":classroom,"expectedRows":2,"expectedColumns":2,
            "changes":[
                {"row_number":1,"column_number":1,"expected":null,"kind":"seat","desk_group":"第一组","active":1},
                {"row_number":1,"column_number":2,"expected":null,"kind":"aisle","desk_group":"","active":1}
            ]
        })).unwrap();
        let before = resources.iter().map(|resource|
            call(&window, "list_records", json!({"resource":resource,"classId":class_id})).unwrap()
        ).collect::<Vec<_>>();
        (class_id, before)
    };
    let mut connection = Connection::open(&path).unwrap();
    database::initialize(&mut connection).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default()))
        .manage(app_lock::AppLock::disabled()))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    for (index, resource) in resources.iter().enumerate() {
        assert_eq!(call(&window, "list_records", json!({"resource":resource,"classId":class_id})).unwrap(), before[index]);
    }
    let copied = call(&window, "copy_class", json!({
        "options":{"source_id":class_id,"name":"新学期","term":"下学期","students":true,"relations":true,"rules":true,"classrooms":true}
    })).unwrap()["class_id"].as_i64().unwrap();
    let students = call(&window, "list_records", json!({"resource":"students","classId":copied})).unwrap();
    let rules = call(&window, "list_records", json!({"resource":"rules","classId":copied})).unwrap();
    let positions = call(&window, "list_records", json!({"resource":"positions","classId":copied})).unwrap();
    let config: Value = serde_json::from_str(rules[0]["config"].as_str().unwrap()).unwrap();
    assert_eq!(config["student_id"], students[0]["id"]);
    assert_eq!(positions[0]["desk_group"], "第一组");
    assert_eq!(positions[1]["kind"], "aisle");
}

#[test]
fn ipc_rule_and_relation_lifecycle_rejects_conflicts_and_cross_class_links() {
    let mut connection = Connection::open_in_memory().unwrap();
    database::initialize(&mut connection).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(connection), Default::default()))
        .manage(app_lock::AppLock::disabled()))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let new_class = |name| call(&window, "save_record", json!({
        "resource":"classes","expected":null,
        "data":{"name":name,"school_stage":"","grade":"","term":"","subjects":"","active":1}
    })).unwrap().as_i64().unwrap();
    let class_id = new_class("一班");
    let other_class = new_class("二班");
    let new_student = |class_id, number| call(&window, "save_record", json!({
        "resource":"students","expected":null,
        "data":{"class_id":class_id,"student_no":number,"name":"测试学生","gender":"","height":null,"eyesight":"","discipline":"","notes":"","active":1}
    })).unwrap().as_i64().unwrap();
    let first = new_student(class_id, "001");
    let second = new_student(class_id, "002");
    let outsider = new_student(other_class, "001");
    let relation = json!({"class_id":class_id,"student_id":second,"other_student_id":first,"kind":"NOT_DESKMATE","active":1});
    call(&window, "save_record", json!({"resource":"relations","expected":null,"data":relation})).unwrap();
    let original = call(&window, "list_records", json!({"resource":"relations","classId":class_id})).unwrap()[0].clone();
    assert_eq!(original["student_id"], first);
    assert_eq!(original["other_student_id"], second);
    let mut edited = original.clone();
    edited["kind"] = json!("NOT_ADJACENT");
    edited["active"] = json!(0);
    call(&window, "save_record", json!({"resource":"relations","expected":original,"data":edited})).unwrap();
    let disabled = call(&window, "list_records", json!({"resource":"relations","classId":class_id})).unwrap()[0].clone();
    assert_eq!(disabled["kind"], "NOT_ADJACENT");
    assert_eq!(disabled["active"], 0);
    let mut invalid = disabled.clone();
    invalid["student_id"] = json!(outsider);
    assert!(call(&window, "save_record", json!({"resource":"relations","expected":disabled,"data":invalid})).is_err());
    let mut enabled = disabled.clone();
    enabled["active"] = json!(1);
    call(&window, "save_record", json!({"resource":"relations","expected":disabled,"data":enabled})).unwrap();
    assert_eq!(call(&window, "list_records", json!({"resource":"relations","classId":class_id})).unwrap()[0]["active"], 1);

    let config = json!({"type":"VISION_FRONT","extra":"保留参数"}).to_string();
    call(&window, "save_record", json!({
        "resource":"rules","expected":null,
        "data":{"class_id":class_id,"name":"视力","kind":"SOFT","weight":10,"config":config,"active":1}
    })).unwrap();
    let original_rule = call(&window, "list_records", json!({"resource":"rules","classId":class_id})).unwrap()[0].clone();
    let mut edited_rule = original_rule.clone();
    edited_rule["weight"] = json!(25);
    edited_rule["active"] = json!(0);
    call(&window, "save_record", json!({"resource":"rules","expected":original_rule,"data":edited_rule})).unwrap();
    let disabled_rule = call(&window, "list_records", json!({"resource":"rules","classId":class_id})).unwrap()[0].clone();
    assert_eq!(disabled_rule["weight"], 25);
    assert_eq!(disabled_rule["config"], config);
    let mut enabled_rule = disabled_rule.clone();
    enabled_rule["active"] = json!(1);
    call(&window, "save_record", json!({"resource":"rules","expected":disabled_rule,"data":enabled_rule})).unwrap();
    assert_eq!(call(&window, "list_records", json!({"resource":"rules","classId":class_id})).unwrap()[0]["active"], 1);
}

#[test]
fn third_phase_commands_fail_closed_and_import_tokens_do_not_survive_locking() {
    const COMMANDS: &[&str] = &[
        "open_import_workbook", "inspect_import_sheet", "preview_mapped_import",
        "commit_mapped_import", "discard_import_session", "list_group_inputs", "generate_groups", "export_groups",
    ];
    let missing = with_commands(mock_builder()).build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&missing, "main", Default::default()).build().unwrap();
    for command in COMMANDS {
        assert_eq!(call(&window, command, json!({})).unwrap_err(), "应用锁暂不可用");
    }

    let directory = tempfile::tempdir().unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    database::initialize(&mut db).unwrap();
    db.execute("INSERT INTO seat_class (id,name,school_stage,grade,term) VALUES(1,'班','','','')", []).unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(db), Default::default()))
        .manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    let bytes = spreadsheet::records_workbook("students", &[json!({"student_no":"0012","name":"甲"})]).unwrap();
    let sessions = app.state::<import_session::ImportSessions>();
    let session = import_session::stage_fixture(&sessions, 1, bytes.clone());
    let inspect_args = json!({"sessionToken":session,"sheetIndex":0,"headerRow":1});
    let inspected = call(&window, "inspect_import_sheet", inspect_args.clone()).unwrap();
    let preview = call(&window, "preview_mapped_import", json!({
        "sessionToken":session,"sheetIndex":0,"headerRow":1,"mappings":inspected["suggested_mappings"],"updateExisting":false
    })).unwrap();
    assert_eq!(preview["total_errors"], 0);
    let commit_args = json!({"sessionToken":session,"previewToken":preview["preview_token"]});
    call(&window, "lock_app", json!({})).unwrap();
    for command in COMMANDS {
        assert_eq!(call(&window, command, json!({})).unwrap_err(), app_lock::LOCKED);
    }
    call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap();
    assert_eq!(call(&window, "commit_mapped_import", commit_args).unwrap_err(), "导入会话已失效，请重新选择文件");
    assert_eq!(call(&window, "list_records", json!({"resource":"students","classId":1})).unwrap(), json!([]));

    let session = import_session::stage_fixture(&sessions, 1, bytes);
    let preview = call(&window, "preview_mapped_import", json!({
        "sessionToken":session,"sheetIndex":0,"headerRow":1,"mappings":inspected["suggested_mappings"],"updateExisting":false
    })).unwrap();
    let commit_args = json!({"sessionToken":session,"previewToken":preview["preview_token"]});
    call(&window, "commit_mapped_import", commit_args.clone()).unwrap();
    assert_eq!(call(&window, "commit_mapped_import", commit_args).unwrap_err(), "预检已失效，请重新预检");
    let students = call(&window, "list_group_inputs", json!({"classId":1})).unwrap();
    assert_eq!(students["students"][0]["student_no"], "0012");
    let result = call(&window, "generate_groups", json!({"request":{
        "class_id":1,"mode":"random","sizing":{"kind":"by_count","group_count":1},"seed":"18446744073709551615"
    }})).unwrap();
    assert_eq!(result["seed"], "18446744073709551615");
    assert_eq!(result["groups"][0]["member_ids"], json!([students["students"][0]["id"]]));
}

#[test]
fn group_inputs_read_only_active_classroom_relationships_and_export_uses_locked_writer() {
    let directory = tempfile::tempdir().unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    database::initialize(&mut db).unwrap();
    db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES (1,'一班','','',''),(2,'二班','','','');
        INSERT INTO seat_student(id,class_id,student_no,name,active) VALUES (1,1,'A','甲',1),(2,1,'B','乙',1),(3,1,'C','丙',0),(4,2,'D','丁',1),(5,1,'E','戊',1);
        INSERT INTO seat_student_relation(class_id,student_id,other_student_id,kind,active) VALUES
        (1,1,2,'NOT_DESKMATE',1),(1,1,2,'NOT_ADJACENT',1),(1,1,3,'NOT_DESKMATE',1),
        (1,2,5,'PREFER_DESKMATE',1),(1,1,5,'NOT_DESKMATE',0);").unwrap();
    let app = with_commands(mock_builder().manage(Database(Mutex::new(db), Default::default()))
        .manage(app_lock::AppLock::load(directory.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let result = call(&window, "list_group_inputs", json!({"classId":1})).unwrap();
    let ids: Vec<_> = result["students"].as_array().unwrap().iter().map(|row| row["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, [1, 2, 5]);
    assert_eq!(result["avoid_pair_count"], 1);
    assert_eq!(result["prefer_pair_count"], 1);
    assert_eq!(result["relations"][0], json!({"first":1,"second":2,"kind":"avoid_pair"}));
    let export: Vec<groups::ExportGroup> = serde_json::from_value(json!([
        {"name":"测试组","members":[{"display_name":"测试同学","is_leader":true}]}
    ])).unwrap();
    let workbook = groups::workbook(&export, None).unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    let file = directory.path().join("groups.xlsx");
    std::fs::write(&file, b"original").unwrap();
    call(&window, "lock_app", json!({})).unwrap();
    assert_eq!(plan_export::persist_locked_bytes(app.handle(), &file, &workbook).unwrap_err(), app_lock::LOCKED);
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap();
    plan_export::persist_locked_bytes(app.handle(), &file, &workbook).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), workbook);
}
#[test]
fn exam_room_ipc_is_fail_closed_and_drafts_round_trip_after_unlock() {
    let temporary = tempfile::tempdir().unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    database::initialize(&mut db).unwrap();
    db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES(1,'Class A','','','');
        INSERT INTO seat_student(id,class_id,student_no,name) VALUES(1,1,'001','Candidate');
        INSERT INTO seat_classroom(id,class_id,name,rows,columns,podium) VALUES(1,1,'Room',1,2,'left');
        INSERT INTO seat_position(class_id,classroom_id,row_number,column_number,kind) VALUES(1,1,1,1,'seat');").unwrap();
    let plan = json!({
        "name":"Exam", "note":"", "strategy":"spread_class", "fill_mode":"sequential",
        "numbering_mode":"snake_column", "exam_no_prefix":"E", "next_exam_no":1, "seed":"42", "source_class_ids":[1],
        "candidates":[{"id":-1,"student_id":1,"class_id":1,"class_name":"Class A","student_no":"001",
            "student_name":"Candidate","excluded":false,"exam_no":""}],
        "rooms":[{"id":-1,"room_order":1,"room_code":"01","room_name":"Room","source_class_id":1,
            "source_classroom_id":1,"source_classroom_name":"Room","rows":1,"columns":2,"podium":"left",
            "positions":[{"row":1,"column":1,"kind":"seat","disabled":false}]}], "assignments":[]
    });
    let calls = [
        ("list_exam_room_sources", json!({})),
        ("list_exam_arrangements", json!({"expectedDbGeneration":1})),
        ("get_exam_arrangement", json!({"id":"1","expectedDbGeneration":1})),
        ("save_exam_arrangement", json!({"arrangement":plan,"expectedRevision":null,"expectedDbGeneration":1,"confirm":false})),
        ("duplicate_exam_arrangement", json!({"id":"1","newName":"Revision","expectedDbGeneration":1})),
        ("delete_exam_arrangement", json!({"id":"1","expectedRevision":1,"expectedDbGeneration":1})),
        ("generate_exam_arrangement", json!({"arrangement":plan})),
        ("validate_exam_arrangement", json!({"arrangement":plan})),
        ("export_exam_workbook", json!({"arrangementId":"1","includeNamesOnDeskLabels":false,"expectedDbGeneration":1,"locale":"en"})),
        ("export_exam_class_roster", json!({"arrangementId":"1","classId":1,"expectedDbGeneration":1,"locale":"en"})),
        ("export_exam_room_image", json!({"bytes":[],"extension":"png","roomCode":"01","expectedDbGeneration":1,"locale":"en"})),
    ];
    let missing = with_commands(mock_builder()).build(mock_context(noop_assets())).unwrap();
    let missing_window = WebviewWindowBuilder::new(&missing, "main", Default::default()).build().unwrap();
    for (command, params) in &calls {
        assert_eq!(call(&missing_window, command, params.clone()).unwrap_err(), "应用锁暂不可用", "{command}");
    }
    let app = with_commands(mock_builder().manage(Database(Mutex::new(db), Default::default()))
        .manage(app_lock::AppLock::load(temporary.path().into())))
        .build(mock_context(noop_assets())).unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    call(&window, "setup_app_lock", json!({"password":"fixture-password"})).unwrap();
    call(&window, "lock_app", json!({})).unwrap();
    for (command, params) in &calls {
        assert_eq!(call(&window, command, params.clone()).unwrap_err(), app_lock::LOCKED, "{command}");
    }
    let export_dir = tempfile::tempdir().unwrap();
    let output = export_dir.path().join("exam.pdf");
    let bytes = b"%PDF-fixture";
    assert_eq!(plan_export::persist_locked_bytes(app.handle(), &output, bytes).unwrap_err(), app_lock::LOCKED);
    assert_eq!(std::fs::read_dir(export_dir.path()).unwrap().count(), 0);

    call(&window, "unlock_app", json!({"password":"fixture-password"})).unwrap();
    assert_eq!(call(&window, calls[0].0, calls[0].1.clone()).unwrap()["classes"][0]["students"][0]["student_no"], "001");
    assert_eq!(call(&window, calls[1].0, calls[1].1.clone()).unwrap(), json!([]));
    let generated = call(&window, calls[6].0, calls[6].1.clone()).unwrap();
    assert_eq!(generated["evaluation"]["assigned_count"], 1);
    assert_eq!(call(&window, calls[7].0, json!({"arrangement":generated})).unwrap()["capacity"], 1);
    assert!(call(&window, calls[3].0, json!({"arrangement":generated,"confirm":true})).is_err());
    let saved = call(&window, calls[3].0, json!({"arrangement":generated,"expectedDbGeneration":1,"confirm":true})).unwrap();
    assert_eq!(saved["confirmed"], true);
    assert_eq!(saved["candidates"][0]["exam_no"], "E0001");
    assert_eq!(call(&window, calls[2].0, json!({"id":saved["id"],"expectedDbGeneration":1})).unwrap(), saved);
    let duplicate = call(&window, calls[4].0, json!({"id":saved["id"],"newName":"Revision","expectedDbGeneration":1})).unwrap();
    assert_eq!(duplicate["confirmed"], false);
    assert!(call(&window, calls[5].0, json!({"id":duplicate["id"],"expectedRevision":0,"expectedDbGeneration":1})).is_err());
    call(&window, calls[5].0, json!({"id":duplicate["id"],"expectedRevision":1,"expectedDbGeneration":1})).unwrap();
    assert_eq!(call(&window, calls[1].0, calls[1].1.clone()).unwrap().as_array().unwrap().len(), 1);
    assert!(call(&window, calls[8].0, json!({"arrangementId":"999","includeNamesOnDeskLabels":false,"expectedDbGeneration":1})).is_err());
    assert!(call(&window, calls[9].0, json!({"arrangementId":saved["id"],"classId":999,"expectedDbGeneration":1})).is_err());
    assert_eq!(call(&window, calls[10].0, calls[10].1.clone()).unwrap_err(), "考场打印文件格式无效");
    plan_export::persist_locked_bytes(app.handle(), &output, bytes).unwrap();
    assert_eq!(std::fs::read(output).unwrap(), bytes);

    // Simulate a database restore bumping DatabaseEpoch when both databases share the same arrangement ID and revision.
    let stale_generation = saved["db_generation"].as_u64().unwrap();
    let draft_v1 = call(&window, calls[4].0, json!({
        "id": saved["id"],
        "newName": "Before Restore Draft",
        "expectedDbGeneration": stale_generation
    })).unwrap();
    assert_eq!(draft_v1["revision"], 1);
    let generation = app.state::<DatabaseEpoch>().bump();
    for (command, params) in [&calls[1], &calls[2], &calls[4], &calls[8], &calls[9]] {
        assert_eq!(call(&window, command, params.clone()).unwrap_err(), DB_RESTORED, "{command}");
    }
    assert_eq!(call(&window, calls[10].0, json!({
        "bytes":bytes, "extension":"pdf", "roomCode":"01", "expectedDbGeneration": stale_generation
    })).unwrap_err(), DB_RESTORED);
    let mut updated_same_id = draft_v1.clone();
    updated_same_id["name"] = json!("Stale Overwrite Attempt");
    assert_eq!(
        call(&window, calls[3].0, json!({
            "arrangement": updated_same_id,
            "expectedRevision": 1,
            "expectedDbGeneration": stale_generation,
            "confirm": false
        })).unwrap_err(),
        DB_RESTORED
    );
    let mut stale_new = generated.clone();
    stale_new["id"] = json!(null);
    stale_new["name"] = json!("Stale New Draft");
    assert_eq!(
        call(&window, calls[3].0, json!({
            "arrangement": stale_new,
            "expectedRevision": null,
            "expectedDbGeneration": stale_generation,
            "confirm": false
        })).unwrap_err(),
        DB_RESTORED
    );
    assert_eq!(
        call(&window, calls[5].0, json!({
            "id": draft_v1["id"],
            "expectedRevision": 1,
            "expectedDbGeneration": stale_generation
        })).unwrap_err(),
        DB_RESTORED
    );
    let stale_export_dir = tempfile::tempdir().unwrap();
    let stale_export = stale_export_dir.path().join("stale.pdf");
    assert_eq!(
        plan_export::persist_locked_bytes_for_epoch(
            app.handle(),
            &stale_export,
            bytes,
            Some(stale_generation),
        )
        .unwrap_err(),
        DB_RESTORED
    );
    assert_eq!(std::fs::read_dir(stale_export_dir.path()).unwrap().count(), 0);
    assert_eq!(
        call(&window, calls[2].0, json!({"id": draft_v1["id"],"expectedDbGeneration":generation})).unwrap()["name"],
        "Before Restore Draft"
    );
}

#[test]
fn dashboard_insights_and_global_search_enforce_app_lock_and_db_epoch() {
    let temporary = tempfile::tempdir().unwrap();
    let storage = recovery::Storage::new(temporary.path().to_path_buf()).unwrap();
    let (db, blocked) = storage.open().unwrap();
    assert!(!blocked);
    db.execute_batch(
        "INSERT INTO seat_class(id,name,school_stage,grade,school_year,term,active)
             VALUES (1,'七年级一班','初中','初中一年级','2026-2027','上学期',1);
         INSERT INTO seat_student(id,class_id,student_no,name,eyesight,discipline,notes,active)
             VALUES (1,1,'0001','林知夏','近视','正常','靠前',1);",
    )
    .unwrap();
    let app = with_commands(
        mock_builder()
            .manage(Database(Mutex::new(db), AtomicBool::new(false)))
            .manage(storage)
            .manage(app_lock::AppLock::load(temporary.path().into())),
    )
    .build(mock_context(noop_assets()))
    .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    // Extended dashboard_summary fields work
    let summary = call(&window, "dashboard_summary", json!({})).unwrap();
    assert_eq!(summary[0]["school_year"], "2026-2027");
    assert_eq!(summary[0]["term"], "上学期");
    assert_eq!(summary[0]["draft_plans"], 0);

    // Insights and global search work while unlocked
    let insights = call(
        &window,
        "class_dashboard_insights",
        json!({"classId": 1, "expectedDbGeneration": 1}),
    )
    .unwrap();
    assert_eq!(insights["db_generation"], 1);
    assert_eq!(insights["profile_alerts"]["vision_students"][0]["name"], "林知夏");

    let search = call(
        &window,
        "global_search",
        json!({"query": "林知", "limit": 8, "expectedDbGeneration": 1}),
    )
    .unwrap();
    assert_eq!(search["students"][0]["student_no"], "0001");

    // Lock rejects both commands
    call(&window, "setup_app_lock", json!({"password": "fixture-password"})).unwrap();
    call(&window, "lock_app", json!({})).unwrap();
    assert_eq!(
        call(&window, "class_dashboard_insights", json!({"classId": 1})).unwrap_err(),
        app_lock::LOCKED
    );
    assert_eq!(
        call(&window, "global_search", json!({"query": "林知"})).unwrap_err(),
        app_lock::LOCKED
    );
    call(&window, "unlock_app", json!({"password": "fixture-password"})).unwrap();

    // DatabaseEpoch bump rejects stale expectedDbGeneration
    let next_gen = app.state::<DatabaseEpoch>().bump();
    assert_eq!(
        call(
            &window,
            "class_dashboard_insights",
            json!({"classId": 1, "expectedDbGeneration": 1})
        )
        .unwrap_err(),
        DB_RESTORED
    );
    assert_eq!(
        call(
            &window,
            "global_search",
            json!({"query": "林知", "expectedDbGeneration": 1})
        )
        .unwrap_err(),
        DB_RESTORED
    );
    assert_eq!(
        call(
            &window,
            "global_search",
            json!({"query": "林知", "expectedDbGeneration": next_gen})
        )
        .unwrap()["db_generation"],
        next_gen
    );

    // Student memos round-trip and enforce AppLock + DatabaseEpoch
    let created_memo = call(
        &window,
        "add_student_memo",
        json!({
            "classId": 1,
            "studentId": 1,
            "category": "seating",
            "content": "前排试坐观察一周",
            "expectedDbGeneration": next_gen
        }),
    )
    .unwrap();
    let memo_id = created_memo["id"].as_i64().unwrap();
    let memos = call(
        &window,
        "list_student_memos",
        json!({"classId": 1, "studentId": 1, "expectedDbGeneration": next_gen}),
    )
    .unwrap();
    assert_eq!(memos["items"].as_array().unwrap().len(), 1);
    assert_eq!(memos["items"][0]["content"], "前排试坐观察一周");

    call(&window, "lock_app", json!({})).unwrap();
    assert_eq!(
        call(&window, "list_student_memos", json!({"classId": 1, "studentId": 1})).unwrap_err(),
        app_lock::LOCKED
    );
    assert_eq!(
        call(&window, "add_student_memo", json!({"classId": 1, "studentId": 1, "category": "care", "content": "locked"})).unwrap_err(),
        app_lock::LOCKED
    );
    assert_eq!(
        call(&window, "delete_student_memo", json!({"classId": 1, "studentId": 1, "memoId": memo_id})).unwrap_err(),
        app_lock::LOCKED
    );
    call(&window, "unlock_app", json!({"password": "fixture-password"})).unwrap();

    assert_eq!(
        call(
            &window,
            "delete_student_memo",
            json!({"classId": 1, "studentId": 1, "memoId": memo_id, "expectedDbGeneration": 1})
        )
        .unwrap_err(),
        DB_RESTORED
    );
    call(
        &window,
        "delete_student_memo",
        json!({"classId": 1, "studentId": 1, "memoId": memo_id, "expectedDbGeneration": next_gen}),
    )
    .unwrap();
    assert_eq!(
        call(
            &window,
            "list_student_memos",
            json!({"classId": 1, "studentId": 1, "expectedDbGeneration": next_gen})
        )
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .len(),
        0
    );
}
