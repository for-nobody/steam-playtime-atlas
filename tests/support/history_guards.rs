use super::{
    APP, AppPolicyEdit, Decision, DecisionEdit, Store, Suggestion, bootstrap, ending, initial,
    original, replace,
};
use rusqlite::{Connection, Error, ErrorCode, types::Value};
use std::io;

const HISTORY: &[(&str, &str)] = &[
    ("sessions", "archived_utc_micros"),
    ("revisions", "reason"),
    ("recovery_suggestions", "rule_version"),
    ("suggestion_decisions", "decided_utc_micros"),
    ("app_policy_history", "reason"),
    ("write_requests", "result_data_version"),
    ("session_values", "excluded"),
    ("time_points", "utc_micros"),
];

fn seed(store: &mut Store) {
    store.append_original(&original(2)).unwrap();
    replace(store, 11, 0, &ending(23, 0));
    replace(store, 12, 1, &ending(23, 30));
    store
        .add_suggestion(Suggestion {
            id: [21; 16],
            session: [1; 16],
            basis_revision: 2,
            rule_version: 1,
            candidate: &ending(23, 45),
        })
        .unwrap();
    store
        .decide_suggestion(DecisionEdit {
            request: [31; 16],
            suggestion: [21; 16],
            expected_revision: 2,
            action: Decision::Reject,
        })
        .unwrap();
    store
        .append_app_policy(AppPolicyEdit {
            request: [41; 16],
            app: APP,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    for test_request in [51u8, 52] {
        store
            .test_connection()
            .execute(
                "INSERT INTO write_requests VALUES (?1,1,?2,0)",
                ([test_request; 16], [0; 32]),
            )
            .unwrap();
    }
}

fn setting(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn image(db: &Connection) -> Vec<Vec<Vec<Value>>> {
    HISTORY
        .iter()
        .map(|(table, _)| {
            let mut stmt = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = stmt.column_count();
            stmt.query_map([], |row| {
                (0..columns).map(|column| row.get(column)).collect()
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
        })
        .collect()
}

fn constrained(error: Error) {
    assert!(
        matches!(error, Error::SqliteFailure(code, _) if code.code == ErrorCode::ConstraintViolation)
    );
}

#[test]
fn m3d_02_append_only_tables_and_parents_refuse_mutation() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    seed(&mut store);
    let before = image(store.test_connection());
    let version = store.state().unwrap().data_version;
    let guards = HISTORY
        .iter()
        .flat_map(|(table, column)| {
            [
                format!("UPDATE {table} SET {column}={column}"),
                format!("DELETE FROM {table}"),
            ]
        })
        .chain([
            "DELETE FROM games".to_owned(),
            "DELETE FROM runtime_state".to_owned(),
        ])
        .collect::<Vec<_>>();
    for sql in &guards {
        let tx = store.test_connection().transaction().unwrap();
        tx.execute("UPDATE runtime_state SET data_version=data_version+1", [])
            .unwrap();
        if sql == "DELETE FROM time_points" {
            // M3E can prune unreferenced runtime points. Foreign keys still
            // reject removing any point belonging to archived history.
            constrained(
                tx.execute(sql, [])
                    .expect_err("runtime removed a historical point"),
            );
        } else {
            assert!(
                tx.prepare(sql).is_err(),
                "runtime guard accepted mutation at prepare"
            );
        }
        drop(tx);
        assert!(image(store.test_connection()) == before);
        assert_eq!(store.state().unwrap().data_version, version);
    }
    drop(store);
    let mut raw = bootstrap::open_existing(&fixture.parent(), false, |_| Ok(true)).unwrap();
    let db = &mut raw.connection;
    db.pragma_update(None, "recursive_triggers", true).unwrap();
    assert_eq!(setting(db, "PRAGMA foreign_keys"), 1);
    for sql in &guards {
        let tx = db.transaction().unwrap();
        tx.execute("UPDATE runtime_state SET data_version=data_version+1", [])
            .unwrap();
        constrained(
            tx.execute(sql, [])
                .expect_err("database accepted historical mutation"),
        );
        drop(tx);
        assert!(image(db) == before);
        assert_eq!(
            setting(db, "SELECT data_version FROM runtime_state"),
            version as i64
        );
    }
    println!(
        "M3D-02 immutable_tables=8 parent_deletes=2 runtime_denied=18 constraint_denied=18 staged_rollbacks=36 unchanged=true"
    );
    Ok(())
}

struct ConflictKey {
    table: &'static str,
    columns: &'static str,
    select: &'static str,
    update: &'static str,
}

// Every arm leaves the other keys distinct where the v1 constraints permit it.
// The revision parent and suggestion composite cases share their primary key
// by construction. Their explicitly targeted UPSERTs exercise those indexes.
const KEYS: &[ConflictKey] = &[
    ConflictKey {
        table: "sessions",
        columns: "history_seq",
        update: "archived_utc_micros",
        select: "history_seq,zeroblob(16),device_id,app_id,account_id,original_value,zeroblob(32),0 FROM sessions WHERE history_seq=1",
    },
    ConflictKey {
        table: "sessions",
        columns: "session_id",
        update: "archived_utc_micros",
        select: "9,session_id,device_id,app_id,account_id,original_value,zeroblob(32),0 FROM sessions WHERE history_seq=1",
    },
    ConflictKey {
        table: "sessions",
        columns: "dedup_key",
        update: "archived_utc_micros",
        select: "9,zeroblob(16),device_id,app_id,account_id,original_value,dedup_key,0 FROM sessions WHERE history_seq=1",
    },
    ConflictKey {
        table: "revisions",
        columns: "session_id,revision_no",
        update: "reason",
        select: "session_id,revision_no,parent_no,?1,operation,before_value,after_value,0,'XXGame control' FROM revisions WHERE revision_no=1",
    },
    ConflictKey {
        table: "revisions",
        columns: "session_id,parent_no",
        update: "reason",
        select: "session_id,revision_no,parent_no,?1,operation,before_value,after_value,0,'XXGame control' FROM revisions WHERE revision_no=2",
    },
    ConflictKey {
        table: "revisions",
        columns: "request_id",
        update: "reason",
        select: "?2,1,NULL,request_id,operation,before_value,after_value,0,'XXGame control' FROM revisions WHERE revision_no=1",
    },
    ConflictKey {
        table: "recovery_suggestions",
        columns: "suggestion_id",
        update: "rule_version",
        select: "suggestion_id,?2,NULL,candidate_value,2,zeroblob(32) FROM recovery_suggestions WHERE rule_version=1",
    },
    ConflictKey {
        table: "recovery_suggestions",
        columns: "suggestion_id,session_id",
        update: "rule_version",
        select: "suggestion_id,session_id,basis_revision_no,candidate_value,2,zeroblob(32) FROM recovery_suggestions WHERE rule_version=1",
    },
    ConflictKey {
        table: "recovery_suggestions",
        columns: "session_id,evidence_key",
        update: "rule_version",
        select: "zeroblob(16),session_id,basis_revision_no,candidate_value,2,evidence_key FROM recovery_suggestions WHERE rule_version=1",
    },
    ConflictKey {
        table: "suggestion_decisions",
        columns: "suggestion_id,decision_no",
        update: "decided_utc_micros",
        select: "suggestion_id,session_id,decision_no,action,revision_no,?1,0 FROM suggestion_decisions WHERE decision_no=1",
    },
    ConflictKey {
        table: "suggestion_decisions",
        columns: "request_id",
        update: "decided_utc_micros",
        select: "suggestion_id,session_id,9,action,revision_no,request_id,0 FROM suggestion_decisions WHERE decision_no=1",
    },
    ConflictKey {
        table: "app_policy_history",
        columns: "app_id,version",
        update: "reason",
        select: "app_id,version,?1,before_excluded,after_excluded,0,'XXGame control' FROM app_policy_history WHERE version=1",
    },
    ConflictKey {
        table: "app_policy_history",
        columns: "request_id",
        update: "reason",
        select: "app_id,9,request_id,before_excluded,after_excluded,0,'XXGame control' FROM app_policy_history WHERE version=1",
    },
    ConflictKey {
        table: "write_requests",
        columns: "request_id",
        update: "result_data_version",
        select: "request_id,request_kind,zeroblob(32),9 FROM write_requests WHERE result_data_version=3",
    },
    ConflictKey {
        table: "time_points",
        columns: "point_id",
        update: "utc_micros",
        select: "point_id,local_date,local_micros,0,offset_minutes,zone_kind,zone_name,daylight,precision,source FROM time_points WHERE point_id=1",
    },
    ConflictKey {
        table: "session_values",
        columns: "value_id",
        update: "excluded",
        select: "value_id,start_point,end_point,last_reliable_point,completeness,end_reason,reason_confidence,1 FROM session_values WHERE value_id=1",
    },
];

fn attempt(db: &Connection, sql: &str) -> rusqlite::Result<usize> {
    let mut statement = db.prepare(sql)?;
    match statement.parameter_count() {
        0 => statement.execute([]),
        1 => statement.execute([[51u8; 16]]),
        _ => statement.execute([[51u8; 16], [2; 16]]),
    }
}

fn selected_rows(db: &Connection, select: &str) -> i64 {
    let mut statement = db
        .prepare(&format!("SELECT count(*) FROM (SELECT {select})"))
        .unwrap();
    match statement.parameter_count() {
        0 => statement.query_row([], |row| row.get(0)),
        1 => statement.query_row([[51u8; 16]], |row| row.get(0)),
        _ => statement.query_row([[51u8; 16], [2; 16]], |row| row.get(0)),
    }
    .unwrap()
}

#[test]
fn m3d_03_all_history_conflict_keys_reject_replacement_and_upsert() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    seed(&mut store);
    let before = image(store.test_connection());
    let version = store.state().unwrap().data_version;
    drop(store);
    let raw = bootstrap::open_existing(&fixture.parent(), false, |_| Ok(true)).unwrap();
    let db = &raw.connection;
    db.pragma_update(None, "recursive_triggers", true).unwrap();
    assert_eq!(setting(db, "PRAGMA recursive_triggers"), 1);
    assert_eq!(setting(db, "PRAGMA foreign_keys"), 1);
    for key in KEYS {
        assert_eq!(
            selected_rows(db, key.select),
            1,
            "{} / {}",
            key.table,
            key.columns
        );
        for verb in ["REPLACE", "INSERT OR REPLACE"] {
            let sql = format!("{verb} INTO {} SELECT {}", key.table, key.select);
            constrained(attempt(db, &sql).expect_err("replace accepted historical conflict"));
            assert!(image(db) == before);
        }
        let sql = format!(
            "INSERT INTO {} SELECT {} ON CONFLICT ({}) DO UPDATE SET {}=excluded.{}",
            key.table, key.select, key.columns, key.update, key.update,
        );
        constrained(attempt(db, &sql).expect_err("upsert accepted historical conflict"));
        assert!(image(db) == before);
    }
    drop(raw);
    let mut store = Store::open_write(&fixture.parent()).unwrap();
    let db = store.test_connection();
    for setting_change in [
        "PRAGMA recursive_triggers=OFF",
        "PRAGMA foreign_keys=OFF",
        "PRAGMA ignore_check_constraints=ON",
        "PRAGMA writable_schema=ON",
        "DROP TRIGGER sessions_no_delete",
        "CREATE TEMP TABLE probe(value)",
        "ATTACH ':memory:' AS probe",
        "UPDATE sqlite_schema SET sql=NULL",
    ] {
        assert!(
            db.prepare(setting_change).is_err(),
            "runtime authorized a protection change"
        );
    }
    assert_eq!(setting(db, "PRAGMA recursive_triggers"), 1);
    assert_eq!(setting(db, "PRAGMA foreign_keys"), 1);
    let mut statement = db.prepare("SELECT count(*) FROM sessions").unwrap();
    for _ in 0..2 {
        assert_eq!(
            statement.query_row([], |row| row.get::<_, i64>(0)).unwrap(),
            2
        );
    }
    drop(statement);
    for key in KEYS {
        let replacements = [
            format!(
                "REPLACE INTO {} SELECT * FROM {} WHERE true",
                key.table, key.table
            ),
            format!(
                "INSERT OR REPLACE INTO {} SELECT * FROM {} WHERE true",
                key.table, key.table
            ),
        ];
        for sql in replacements {
            constrained(attempt(db, &sql).expect_err("runtime replacement accepted"));
        }
        let sql = format!(
            "INSERT INTO {} SELECT * FROM {} WHERE true ON CONFLICT ({}) DO UPDATE SET {}=excluded.{}",
            key.table, key.table, key.columns, key.update, key.update,
        );
        assert!(db.prepare(&sql).is_err(), "runtime prepared an upsert");
    }
    assert!(image(db) == before);
    assert_eq!(store.state().unwrap().data_version, version);
    println!(
        "M3D-03 keys=16 sessions=3 revisions=3 suggestions=3 decisions=2 policies=2 requests=1 values=1 points=1 database_replaces=32 database_upserts=16 runtime_replaces=32 runtime_upserts=16 protection_changes=8 prepared_reuse=2 reopened=true"
    );
    Ok(())
}
