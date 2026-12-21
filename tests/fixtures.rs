use std::fs;
use std::io;
use std::path::Path;
use std::sync::Barrier;

#[path = "support/cli.rs"]
mod cli;
#[path = "support/fixtures.rs"]
mod fixtures;
// Keep tests of private sandbox operations in this target only.
mod sandbox {
    include!("support/sandbox.rs");

    #[test]
    fn rejects_collisions_and_nonlocal_fragments() -> io::Result<()> {
        let mut sandbox = Sandbox::new()?;
        sandbox.write("work/kept", b"existing")?;
        let before = sandbox.snapshot()?;
        assert_eq!(
            sandbox.create_root().unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            sandbox.write("work/kept", b"other").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        for fragment in [
            "",
            ".",
            "..",
            "../sentinel",
            "work/../../outside",
            "/absolute",
            r"C:\other",
            r"\\invalid\share",
            r"..\escape",
            "work/file:stream",
        ] {
            // Pure validation only, including the network-shaped sample.
            assert!(checked_relative(fragment).is_err());
        }
        assert!(sandbox.write("unowned/child", b"").is_err());
        assert!(sandbox.snapshot()? == before);
        sandbox.check_sentinel()?;
        sandbox.cleanup()
    }

    #[test]
    fn partial_setup_and_cleanup_failure_are_contained() -> io::Result<()> {
        let mut sandbox = Sandbox::new()?;
        let parent = sandbox.parent.clone();
        sandbox.create_dir("Steam Root/steamapps")?;
        sandbox.write("Steam Root/steamapps/partial", b"partial")?;
        // A pre-existing entry prevents completion and must also block directory removal.
        let existing = sandbox.root.join("work/foreign");
        File::create_new(&existing)?.write_all(b"untouched")?;
        assert_eq!(
            sandbox.create_dir("work/foreign").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(sandbox.remove_owned().is_err());
        assert!(fs::read(&existing)? == b"untouched");
        assert!(!sandbox.root.join("Steam Root/steamapps").try_exists()?);
        sandbox.check_sentinel()?;
        fs::remove_file(existing)?;
        sandbox.cleanup()?;
        assert!(!parent.try_exists()?);
        Ok(())
    }

    #[test]
    fn refuses_redirected_directories() -> io::Result<()> {
        let mut sandbox = Sandbox::new()?;
        let work = sandbox.path("work")?;
        fs::remove_dir(&work)?;
        #[cfg(windows)]
        {
            // Local NTFS junctions require no symbolic-link privilege.
            let output = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J", "work", ".."])
                .current_dir(sandbox.root())
                .output()?;
            assert!(output.status.success(), "test junction creation failed");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("..", &work)?;

        assert!(sandbox.path("work").is_err());
        assert!(sandbox.write("work/escape", b"").is_err());
        assert!(sandbox.snapshot().is_err());
        assert!(sandbox.remove_owned().is_err());
        sandbox.check_sentinel()?;
        assert!(!sandbox.parent.join("escape").try_exists()?);
        #[cfg(windows)]
        fs::remove_dir(&work)?;
        #[cfg(unix)]
        fs::remove_file(&work)?;
        fs::create_dir(work)?;
        sandbox.cleanup()
    }
}

use fixtures::{Fixture, Scenario};
use sandbox::Snapshot;

// Independent expected bytes. Never use the driver's templates as the oracle.
const P: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const C: &str = "Steam Root/logs/gameprocess_log.txt";
const S: &[u8; 54] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const T: &[u8; 66] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const U: &[u8; 57] = b"[2032-01-02 21:00:00] Remove 81000101 from running list\r\n";

fn expected_file<'a>(snapshot: &'a Snapshot, name: &str) -> &'a [u8] {
    snapshot.get(Path::new(name)).expect("missing fixture file")
}

// Report lengths and offsets only. Assertions must never dump a log line or path.
fn check_log(bytes: &[u8], length: usize, boundaries: &[usize]) {
    let ends: Vec<_> = bytes
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| (pair == b"\r\n").then_some(i + 2))
        .collect();
    assert_eq!(bytes.len(), length);
    assert_eq!(ends, boundaries);
}

#[test]
fn missing_and_empty_generations_are_distinct() -> io::Result<()> {
    let stop = [T.as_slice(), U].concat();
    for (scenario, previous, current) in [
        (Scenario::F00, None, None),
        (Scenario::F00Empty, None, Some(&b""[..])),
        (Scenario::F02, Some(S.as_slice()), None),
        (Scenario::F03, None, Some(stop.as_slice())),
    ] {
        let fixture = Fixture::new(scenario)?;
        assert!(fixture.sandbox.path("Steam Root/logs")?.is_dir());
        let files = fixture.sandbox.snapshot()?;
        assert_eq!(
            files.len(),
            usize::from(previous.is_some()) + usize::from(current.is_some())
        );
        for (name, expected) in [(P, previous), (C, current)] {
            let actual = files.get(Path::new(name)).map(Vec::as_slice);
            assert!(actual == expected, "{scenario:?} generation mismatch");
            if let Some(bytes) = actual {
                match scenario {
                    Scenario::F00Empty => check_log(bytes, 0, &[]),
                    Scenario::F02 => check_log(bytes, 54, &[54]),
                    Scenario::F03 => check_log(bytes, 123, &[66, 123]),
                    _ => unreachable!(),
                }
            }
        }
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn f01_preserves_generation_order_and_crlf() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F01)?;
    let files = fixture.sandbox.snapshot()?;
    assert_eq!(files.len(), 2);
    let previous = expected_file(&files, P);
    let current = expected_file(&files, C);
    assert!(previous == S && current == [T.as_slice(), U].concat());
    check_log(previous, 54, &[54]);
    check_log(current, 123, &[66, 123]);
    fixture.cleanup()
}

#[test]
fn f04_appends_only_the_missing_tail() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let before = fixture.sandbox.snapshot()?;
    let partial = expected_file(&before, C);
    assert_eq!(before.len(), 1);
    check_log(partial, 102, &[54]);
    assert!(partial == [S.as_slice(), &T[..48]].concat());

    fixture.advance()?;
    let after = fixture.sandbox.snapshot()?;
    let complete = expected_file(&after, C);
    assert_eq!(after.len(), 1);
    check_log(complete, 120, &[54, 120]);
    assert!(complete.starts_with(partial) && complete[102..] == T[48..]);
    assert!(fixture.advance().is_err());
    assert!(fixture.sandbox.snapshot()? == after);
    fixture.cleanup()
}

#[test]
fn f05_rotates_and_recreates_the_current_generation() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let before = fixture.sandbox.snapshot()?;
    assert_eq!(before.len(), 1);
    let original = expected_file(&before, C);
    assert!(original == S);
    check_log(original, 54, &[54]);

    fixture.advance()?;
    let after = fixture.sandbox.snapshot()?;
    assert_eq!(after.len(), 2);
    let previous = expected_file(&after, P);
    let current = expected_file(&after, C);
    assert!(previous == original && current.starts_with(previous));
    assert!(current == [S.as_slice(), T, U].concat());
    check_log(previous, 54, &[54]);
    check_log(current, 177, &[54, 120, 177]);
    fixture.cleanup()
}

#[test]
fn f06_two_libraries_share_a_name_but_not_all_ids() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F06)?;
    let files = fixture.sandbox.snapshot()?;
    assert_eq!(files.len(), 4);
    let root = fixture.sandbox.root();
    let first = root.join("Steam Root");
    let second = root.join("库 B");
    assert!(first.is_dir() && second.is_dir());
    let folders = format!(
        concat!(
            "\"libraryfolders\"\r\n{{\r\n",
            "\t\"0\"\r\n\t{{\r\n\t\t\"path\"\t{:?}\r\n\t}}\r\n",
            "\t\"1\"\r\n\t{{\r\n\t\t\"path\"\t{:?}\r\n\t}}\r\n",
            "}}\r\n"
        ),
        first, second
    );
    let vdf = expected_file(&files, "Steam Root/steamapps/libraryfolders.vdf");
    assert!(vdf == folders.as_bytes());
    assert_eq!(vdf.windows(2).filter(|pair| *pair == b"\r\n").count(), 11);
    for (relative, id) in [
        ("Steam Root/steamapps/appmanifest_81000101.acf", "81000101"),
        ("库 B/steamapps/appmanifest_81000101.acf", "81000101"),
        ("库 B/steamapps/appmanifest_81000102.acf", "81000102"),
    ] {
        let expected = format!(
            "\"AppState\"\r\n{{\r\n\t\"appid\"\t\"{id}\"\r\n\t\"name\"\t\"XXGame\"\r\n}}\r\n"
        );
        let manifest = expected_file(&files, relative);
        assert!(manifest == expected.as_bytes());
        check_log(manifest, 57, &[12, 15, 36, 54, 57]);
    }
    fixture.cleanup()
}

#[test]
fn f07_detects_the_marker_only_in_controlled_inputs() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F07)?;
    let marker = fixture.marker.as_deref().expect("missing F07 marker");
    assert!(!marker.is_empty());
    let contains = |bytes: &[u8]| {
        bytes
            .windows(marker.len())
            .any(|chunk| chunk == marker.as_bytes())
    };
    let argument = fixture.invalid_argument().expect("missing F07 argument");
    let positive = format!("test control {marker}");
    assert!(contains(positive.as_bytes()) && contains(argument.as_bytes()));
    let before = fixture.sandbox.snapshot()?;
    assert_eq!(before.len(), 1);
    let log = expected_file(&before, C);
    check_log(log, 33, &[33]);
    assert!(contains(log) && log == format!("unknown {marker}\r\n").as_bytes());

    let work = fixture.sandbox.path("work")?;
    let user_data = fixture.sandbox.path("LocalAppData")?;
    let output = cli::run_cli(&work, &user_data, &[argument])?;
    let summary = format!(
        "F07 exit={:?} stdout={} stderr={}",
        output.status.code(),
        output.stdout.len(),
        output.stderr.len()
    );
    assert!(
        !contains(&output.stdout) && !contains(&output.stderr) && !contains(summary.as_bytes())
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty() && output.stderr == b"INVALID_ARGUMENT\n");
    assert!(fixture.sandbox.snapshot()? == before);
    assert!(fs::read_dir(work)?.next().is_none());
    println!("{summary}");
    fixture.cleanup()
}

#[test]
fn simultaneous_cases_are_independent_and_reproducible() -> io::Result<()> {
    for scenario in [
        Scenario::F00,
        Scenario::F00Empty,
        Scenario::F01,
        Scenario::F02,
        Scenario::F03,
        Scenario::F04,
        Scenario::F05,
        Scenario::F06,
        Scenario::F07,
        Scenario::G01,
        Scenario::G01Marked,
        Scenario::G01Libraries,
    ] {
        let start = Barrier::new(2);
        let create = || {
            start.wait();
            Fixture::new(scenario)
        };
        let (first, second) = std::thread::scope(|scope| {
            let worker = scope.spawn(create);
            let second = create();
            (worker.join().expect("fixture worker failed"), second)
        });
        let mut first = first?;
        let second = second?;
        assert!(first.sandbox.root() != second.sandbox.root());
        if matches!(scenario, Scenario::F07 | Scenario::G01Marked) {
            assert!(first.marker != second.marker);
        }
        assert!(
            first.normalized_snapshot()? == second.normalized_snapshot()?,
            "{scenario:?}"
        );
        let original = second.sandbox.snapshot()?;
        if matches!(scenario, Scenario::F04 | Scenario::F05) {
            first.advance()?;
            assert!(second.sandbox.snapshot()? == original);
        }
        first.cleanup()?;
        second.sandbox.check_sentinel()?;
        assert!(second.sandbox.snapshot()? == original);
        second.cleanup()?;
    }
    Ok(())
}
