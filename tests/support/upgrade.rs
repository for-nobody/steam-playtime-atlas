use super::*;
use schema::{Store, history::AliasEdit, verification::verify_read_only};

#[test]
fn m10a_languages() {
    use schema::locale::{resolve, text, windows};
    for (i, tags) in [
        vec!["zh-CN", "zh", "zh_sg", "ZH-Hans-HK"],
        vec!["zh-TW", "zh-hk", "zh-mo", "zh-Hant-CN", "zh-HK-u-nu-latn"],
        vec!["en", "en-GB", "en-AU"],
        vec!["ja", "ja-JP"],
    ]
    .iter()
    .enumerate()
    {
        for tag in tags {
            assert_eq!(resolve(0, &["xx", "en--bad", tag]), i);
        }
        assert_eq!(windows(i as u8 + 1), i);
        assert_eq!(resolve(99, tags), i);
        assert!(!text(i, "settings.title").is_empty());
    }
    assert_eq!(resolve(255, &[]), 2);
    assert_eq!(text(3, "does.not.exist"), "This message is unavailable.");
}

#[test]
fn m10a_encrypted_v1_upgrade_and_failures() -> io::Result<()> {
    let mut case = Case::new()?;
    let v = vault::Fixture::new()?;
    case.store = Store::test_initialize_v1(&v.parent()).unwrap();
    case.vault = v;
    case.corrected(true);
    let suggestion = proposed(&mut case)?;
    let edit = || DecisionEdit {
        request: [61; 16],
        suggestion,
        expected_revision: 1,
        action: Decision::Accept,
    };
    let receipt = case.store.decide_suggestion(edit()).unwrap();
    assert_eq!(receipt.revision, Some(2));
    case.store
        .set_alias(AliasEdit {
            request: [72; 16],
            app: APP,
            alias: Some("XXGame A"),
        })
        .unwrap();
    case.store
        .append_app_policy(AppPolicyEdit {
            request: [73; 16],
            app: harness::OTHER,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    case.store
        .set_resident_preferences((false, false), (true, false))
        .unwrap();
    let mut estimated = cases::initial(Some(d(20, 0)));
    estimated.end = Some(d(22, 0));
    estimated.completeness = domain::Completeness::Complete;
    estimated.end.as_mut().unwrap().source = TimeSource::Estimated;
    case.original([77; 16], APP, estimated.clone());
    case.store
        .test_runtime_write()
        .unwrap()
        .stage_open(&schema::runtime::OpenSession {
            id: [78; 16],
            app: APP,
            account: None,
            state: schema::runtime::OpenState::Tracking,
            start: Some(d(22, 5)),
            end_candidate: None,
            last_reliable: None,
            processes: BTreeMap::new(),
        })
        .unwrap()
        .commit()
        .unwrap();
    let state = case.store.state().unwrap();
    let cursor = case.store.restore_cursor().unwrap();
    let path = case.vault.parent();
    let revisions = case.count("revisions");
    let requests = case.count("write_requests");
    drop(case.store);
    let old = case.vault.0.snapshot()?;
    verify_read_only(&path).unwrap();
    let mut ro = Store::open_read_only(&path).unwrap();
    assert_eq!(ro.display().unwrap(), Default::default());
    assert!(ro.state().unwrap() == state);
    assert_eq!(ro.resident_preferences().unwrap(), (true, false));
    assert_eq!(ro.language(1), Err(StoreIssue::ReadOnly));
    drop(ro);
    assert!(old == case.vault.0.snapshot()?);
    for stage in 1..=3 {
        assert_eq!(
            Store::test_migration(&path, stage),
            Err(StoreIssue::Cancelled)
        );
        verify_read_only(&path).unwrap();
        let mut ro = Store::open_read_only(&path).unwrap();
        assert_eq!(
            ro.test_connection()
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(ro.state().unwrap() == state);
    }
    case.store = Store::open_write(&path).unwrap();
    assert_eq!(case.store.display().unwrap(), Default::default());
    case.store.language(4).unwrap();
    case.store.guide(1).unwrap();
    case.store.guide(2).unwrap();
    case.store.appearance(16, 75, Some(None), None).unwrap();
    case.reopen();
    assert_eq!(case.store.display().unwrap().locale, 4);
    assert_eq!(case.store.display().unwrap().guide, 2);
    assert_eq!(case.store.display().unwrap().blur, 16);
    assert_eq!(case.store.resident_preferences().unwrap(), (true, false));
    assert_eq!(
        case.store.game(APP).unwrap().unwrap().alias.as_deref(),
        Some("XXGame A")
    );
    assert!(case.store.current_session([77; 16]).unwrap().1 == estimated);
    assert_eq!(case.store.decide_suggestion(edit()).unwrap(), receipt);
    assert!(case.store.state().unwrap() == state);
    assert!(case.store.restore_cursor().unwrap() == cursor);
    assert_eq!(case.count("write_requests"), requests);
    assert_eq!(case.count("revisions"), revisions);
    assert_eq!(case.count("app_policy_history"), 1);
    assert_eq!(case.count("open_sessions"), 1);
    verify_read_only(&path).unwrap();
    println!(
        "S7 revisions={revisions} requests={requests} version={} cursor={} interrupted=3",
        state.data_version, state.cursor_version
    );
    Ok(())
}
