#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::io;
use std::path::Path;
use steam_playtime_atlas::collection::log_events::{
    Action, AppIdentity, LineClassification as Class, LocalTimestamp, LogRole, Observation,
    SourceLine, parse_log_line,
};

const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const APP: AppIdentity = AppIdentity::Steam(81000101);

fn time(hour: u8, second: u8) -> LocalTimestamp {
    LocalTimestamp {
        year: 2032,
        month: 1,
        day: 2,
        hour,
        minute: 0,
        second,
    }
}

fn parse_file(bytes: &[u8], role: LogRole) -> Vec<Result<Observation, Class>> {
    let mut index = 0;
    let mut start = 0;
    bytes
        .split_inclusive(|&byte| byte == b'\n')
        .map(|line| {
            let end = start + line.len() as u64;
            index += 1;
            let source = SourceLine {
                role,
                bytes: start..end,
                number: index,
            };
            start = end;
            let body = line.strip_suffix(b"\r\n").expect("invalid fixture ending");
            parse_log_line(body, source)
        })
        .collect()
}

fn parse_message(message: &str, number: u64) -> Result<Observation, Class> {
    let line = format!("[2032-01-02 20:00:00] {message}");
    parse_log_line(
        line.as_bytes(),
        SourceLine {
            role: LogRole::Current,
            bytes: 0..line.len() as u64 + 2,
            number,
        },
    )
}

#[test]
fn f01_minimal_events_match_each_field() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F01)?;
    let snapshot = fixture.sandbox.snapshot()?;
    let previous = &snapshot[Path::new(PREVIOUS)];
    let current = &snapshot[Path::new(CURRENT)];
    let add = Action::Add { pid: 4101 };
    let stop = Action::StopTracking {
        pid: 4101,
        exit_code: None,
    };
    let expected = [
        (LogRole::Previous, 0..54, 1, time(20, 0), add),
        (LogRole::Current, 0..66, 1, time(21, 0), stop),
        (
            LogRole::Current,
            66..123,
            2,
            time(21, 0),
            Action::RemoveFromRunningList,
        ),
    ];
    assert_eq!((previous.len(), current.len()), (54, 123));
    let actual = parse_file(previous, LogRole::Previous)
        .into_iter()
        .chain(parse_file(current, LogRole::Current))
        .collect::<Result<Vec<_>, _>>()
        .expect("F01 observation missing");
    assert_eq!(actual.len(), expected.len());
    for (record, (role, bytes, number, time, action)) in actual.into_iter().zip(expected) {
        assert_eq!(
            record.source,
            SourceLine {
                role,
                bytes,
                number
            }
        );
        assert_eq!(record.time, time);
        assert_eq!(record.app, APP);
        assert_eq!(record.action, action);
    }
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn g01_optional_fields_and_positions_match() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let snapshot = fixture.sandbox.snapshot()?;
    let previous = &snapshot[Path::new(PREVIOUS)];
    let current = &snapshot[Path::new(CURRENT)];
    assert_eq!((previous.len(), current.len()), (233, 216));
    for (bytes, lengths) in [(previous, [114, 75, 44]), (current, [79, 80, 57])] {
        assert_eq!(
            bytes
                .split_inclusive(|&byte| byte == b'\n')
                .map(<[u8]>::len)
                .collect::<Vec<_>>(),
            lengths
        );
    }
    let add = |pid| Action::Add { pid };
    let stop = |pid, code| Action::StopTracking {
        pid,
        exit_code: Some(code),
    };
    let expected = [
        Some((LogRole::Previous, 0..114, 1, time(20, 0), add(4101))),
        Some((LogRole::Previous, 114..189, 2, time(20, 0), add(4102))),
        None,
        Some((LogRole::Current, 0..79, 1, time(20, 2), stop(4101, 0))),
        Some((LogRole::Current, 79..159, 2, time(21, 0), stop(4102, -7))),
        Some((
            LogRole::Current,
            159..216,
            3,
            time(21, 0),
            Action::RemoveFromRunningList,
        )),
    ];
    let actual: Vec<_> = parse_file(previous, LogRole::Previous)
        .into_iter()
        .chain(parse_file(current, LogRole::Current))
        .collect();
    assert_eq!(actual.len(), expected.len());
    for (record, expected) in actual.into_iter().zip(expected) {
        if let Some((role, bytes, number, time, action)) = expected {
            let record = record.expect("G01 observation missing");
            assert_eq!(
                record.source,
                SourceLine {
                    role,
                    bytes,
                    number
                }
            );
            assert_eq!(record.time, time);
            assert_eq!(record.app, APP);
            assert_eq!(record.action, action);
        } else {
            assert!(matches!(record, Err(Class::Other)));
        }
    }
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn exit_codes_are_optional_signed_and_checked() {
    let base = "AppID 81000101 no longer tracking PID 4101";
    for (tail, expected) in [
        ("", None),
        (", exit code 0", Some(0)),
        (", exit code -7", Some(-7)),
        (", exit code +7", Some(7)),
        (", exit code -2147483648", Some(i32::MIN)),
        (", exit code 2147483647", Some(i32::MAX)),
    ] {
        let event = parse_message(&format!("{base}{tail}"), 1).expect("stop missing");
        assert_eq!(
            event.action,
            Action::StopTracking {
                pid: 4101,
                exit_code: expected
            }
        );
    }
    for tail in [
        ", exit code 2147483648",
        ", exit code -2147483649",
        ", exit code -",
        ", exit code 0 extra",
        ",exit code 0",
        ", exit code --7",
        ", exit status 0",
    ] {
        assert!(matches!(
            parse_message(&format!("{base}{tail}"), 1),
            Err(Class::InvalidExitCode)
        ));
    }
}

#[test]
fn timestamps_and_identity_never_coerce_bad_values() {
    let valid = |stamp: &str| {
        let record = format!("[{stamp}] AppID 81000101 adding PID 4101");
        parse_log_line(
            record.as_bytes(),
            SourceLine {
                role: LogRole::Previous,
                bytes: 0..record.len() as u64 + 2,
                number: 1,
            },
        )
    };
    assert!(valid("2000-02-29 23:59:59").is_ok());
    for stamp in [
        "1900-02-29 20:00:00",
        "2032-04-31 20:00:00",
        "2032-00-02 20:00:00",
        "2032-01-00 20:00:00",
        "0000-01-02 20:00:00",
        "2032-01-02 24:00:00",
        "2032-01-02 00:60:00",
        "2032-01-02 00:00:60",
        "2032-01-02 00:00:00Z",
        "2032/01/02 00:00:00",
        "2032-01-2 00:00:00",
        "2032-01-02 00:0８:00",
    ] {
        assert!(matches!(valid(stamp), Err(Class::InvalidTimestamp)));
    }
    for pid in ["0", "", "-1", "+1", "4101x", "4294967296", "９"] {
        assert!(matches!(
            parse_message(&format!("AppID 81000101 adding PID {pid}"), 1),
            Err(Class::InvalidPid)
        ));
    }
    for (id, expected) in [
        ("4294967295", AppIdentity::Steam(u32::MAX)),
        ("4294967296", AppIdentity::UnverifiedUnsigned(1 << 32)),
        (
            "18446744073709551615",
            AppIdentity::UnverifiedUnsigned(u64::MAX),
        ),
        ("-8", AppIdentity::UnverifiedNegative(-8)),
        ("-9", AppIdentity::UnverifiedNegative(-9)),
        (
            "-9223372036854775808",
            AppIdentity::UnverifiedNegative(i64::MIN),
        ),
    ] {
        assert_eq!(
            parse_message(&format!("AppID {id} adding PID 4101"), 1)
                .expect("identity missing")
                .app,
            expected
        );
    }
    for id in [
        "0",
        "-0",
        "+1",
        "game:1",
        "18446744073709551616",
        "-9223372036854775809",
    ] {
        assert!(matches!(
            parse_message(&format!("Remove {id} from running list"), 1),
            Err(Class::InvalidAppIdentity)
        ));
    }
}

#[test]
fn same_second_records_keep_order_and_app_identity() {
    for (index, (message, app, action)) in [
        (
            "AppID 81000101 no longer tracking PID 4101",
            APP,
            Action::StopTracking {
                pid: 4101,
                exit_code: None,
            },
        ),
        (
            "Remove 81000101 from running list",
            APP,
            Action::RemoveFromRunningList,
        ),
        (
            "AppID 81000101 adding PID 4101",
            APP,
            Action::Add { pid: 4101 },
        ),
        (
            "AppID 81000102 adding PID 4101",
            AppIdentity::Steam(81000102),
            Action::Add { pid: 4101 },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let line = index as u64 + 1;
        let event = parse_message(message, line).expect("same-second observation missing");
        assert_eq!(event.source.number, line);
        assert_eq!(event.time, time(20, 0));
        assert_eq!(event.app, app);
        assert_eq!(event.action, action);
    }
}

#[test]
fn unrelated_and_unknown_messages_do_not_invent_events() {
    for text in [
        "SSGL: AppID 81000101 adding PID 4101",
        "notice Remove 81000101 from running list",
        "XXGame gameprocess client starting",
        "Steam client boot after PID exit",
    ] {
        assert!(matches!(parse_message(text, 1), Err(Class::Other)));
    }
    assert!(matches!(
        parse_message("AppID 81000101 not adding PID 4101", 2),
        Err(Class::UnsupportedSyntax)
    ));
    assert!(matches!(
        parse_message("AppID 81000101 adding PID 4101 as a tracked processZZ", 3),
        Err(Class::UnsupportedSyntax)
    ));
    let command =
        "AppID 81000101 adding PID 4101 as a tracked process \"Remove 81000102 from running list\"";
    let observed = parse_message(command, 4).expect("adding observation missing");
    assert_eq!(
        (observed.app, observed.action),
        (APP, Action::Add { pid: 4101 })
    );
    assert_eq!(
        parse_message("Remove 81000101 from running list", 5)
            .expect("remove missing")
            .action,
        Action::RemoveFromRunningList
    );
}

#[test]
fn private_tails_and_errors_expose_only_structured_data() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01Marked)?;
    let marker = fixture.marker.as_deref().expect("missing control marker");
    let snapshot = fixture.sandbox.snapshot()?;
    let previous = &snapshot[Path::new(PREVIOUS)];
    assert_eq!(previous.len(), 233 + 2 * (marker.len() - 4));
    let contains = |bytes: &[u8]| {
        bytes
            .windows(marker.len())
            .any(|part| part == marker.as_bytes())
    };
    assert_eq!(
        previous
            .windows(marker.len())
            .filter(|part| *part == marker.as_bytes())
            .count(),
        2
    );
    let invalid = format!("AppID 81000101 no longer tracking PID 4101, exit code {marker}");
    assert!(
        contains(invalid.as_bytes()),
        "invalid input lacks its control marker"
    );

    let observed = parse_file(previous, LogRole::Previous);
    assert_eq!(observed.iter().filter(|result| result.is_ok()).count(), 2);
    assert!(matches!(observed.get(2), Some(Err(Class::Other))));
    let failed = parse_message(&invalid, 4);
    assert!(matches!(failed, Err(Class::InvalidExitCode)));
    let invalid_utf8 = [0xff];
    assert!(matches!(
        parse_log_line(
            &invalid_utf8,
            SourceLine {
                role: LogRole::Previous,
                bytes: 0..2,
                number: 1
            }
        ),
        Err(Class::InvalidEncoding)
    ));
    let diagnostic = format!("{observed:?} {failed:?}");
    assert!(
        !contains(diagnostic.as_bytes()),
        "private marker returned by parser"
    );
    assert!(!diagnostic.contains("XXGame") && !diagnostic.contains("Synthetic"));
    assert!(
        fixture.sandbox.snapshot()? == snapshot,
        "fixture files changed"
    );
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}
