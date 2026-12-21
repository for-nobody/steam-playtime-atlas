#![cfg(windows)]

#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use steam_playtime_atlas::collection::app_names::{
    FormatIssue, LibrarySet, MetadataIssue, NameInputs, NameSource,
};
use steam_playtime_atlas::collection::local_path::{LocalDirectory, PathIssue};
use steam_playtime_atlas::collection::log_events::AppIdentity;

const A: AppIdentity = AppIdentity::Steam(81000101);
const B: AppIdentity = AppIdentity::Steam(81000102);
const VDF: &str = "Steam Root/steamapps/libraryfolders.vdf";
const MAIN: &str = "Steam Root/steamapps/appmanifest_81000101.acf";
const SECOND_A: &str = "库 B/steamapps/appmanifest_81000101.acf";
const SECOND_B: &str = "库 B/steamapps/appmanifest_81000102.acf";

fn libraries(fixture: &Fixture) -> io::Result<LibrarySet> {
    let root = fixture.sandbox.path("Steam Root")?;
    let root =
        LocalDirectory::open(&root).map_err(|_| io::Error::other("source fixture rejected"))?;
    Ok(LibrarySet::discover(&root))
}

fn manifest(id: u32, name: &str) -> String {
    let name = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" }}\n")
}

fn write_vdf(fixture: &Fixture, body: &str) -> io::Result<()> {
    let vdf = fixture.sandbox.path(VDF)?;
    fs::write(vdf, format!("\"libraryfolders\" {{\n{body}\n}}\n"))
}

#[test]
fn f06_keeps_same_name_different_ids_and_deduplicates_libraries() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F06)?;
    let before = fixture.sandbox.snapshot()?;
    let set = libraries(&fixture)?;
    assert_eq!(set.discovery.libraries, 2);
    assert_eq!(set.discovery.duplicate_libraries, 1);
    let result = set.resolve([A, A, B], &NameInputs::default());
    assert_eq!(result.apps.len(), 2);
    assert_eq!(result.diagnostics.manifest_opens, 4);
    for id in [A, B] {
        let resolved = &result.apps[&id];
        assert_eq!(resolved.source, NameSource::Manifest);
        assert!(resolved.text == "XXGame");
        assert!(!resolved.conflicting_manifests);
    }
    drop(set);
    assert!(
        fixture.sandbox.snapshot()? == before,
        "source bytes changed"
    );
    fixture.cleanup()
}

#[test]
fn both_folder_layouts_handle_escaping_and_choose_stable_conflicts() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F06)?;
    let third = "库 C/steamapps/appmanifest_81000101.acf";
    fixture.sandbox.create_dir("库 C")?;
    fixture.sandbox.create_dir("库 C/steamapps")?;
    fixture
        .sandbox
        .write(third, manifest(81000101, "XXGame C").as_bytes())?;
    fs::write(
        fixture.sandbox.path(SECOND_A)?,
        manifest(81000101, "XXGame \"B\""),
    )?;
    fixture
        .sandbox
        .rename(MAIN, "Steam Root/steamapps/parked")?;
    let main = fixture.sandbox.path("Steam Root")?;
    let second = fixture.sandbox.path("库 B")?;
    let third = fixture.sandbox.path("库 C")?;
    let nested = format!("\"2\" {{ \"unrelated\" {{ \"path\" \"bad\" }} \"path\" {second:?} }}");
    let older = format!("\"3\" {third:?}");
    let duplicate = format!("\"4\" {second:?}\n\"0\" {main:?}");
    for entries in [
        format!("{nested}\n{older}\n{duplicate}"),
        format!("{older}\n{duplicate}\n{nested}"),
    ] {
        write_vdf(
            &fixture,
            &format!("// synthetic layout\n{entries}\n\"unknown\" {{ \"0\" \"ignored\" }}"),
        )?;
        let set = libraries(&fixture)?;
        assert_eq!(set.discovery.libraries, 3);
        assert_eq!(set.discovery.duplicate_libraries, 2);
        let names = set.resolve([A], &NameInputs::default());
        assert!(names.apps[&A].text == "XXGame \"B\"");
        assert!(names.apps[&A].conflicting_manifests);
    }
    fixture
        .sandbox
        .rename("Steam Root/steamapps/parked", MAIN)?;
    let report = libraries(&fixture)?.resolve([A], &NameInputs::default());
    assert!(report.apps[&A].text == "XXGame");
    assert!(report.apps[&A].conflicting_manifests);
    fixture.cleanup()
}

#[test]
fn unavailable_vdf_library_and_manifest_keep_usable_fallbacks() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F06)?;
    fixture
        .sandbox
        .rename(VDF, "Steam Root/steamapps/parked-vdf")?;
    let inputs = NameInputs {
        known_names: [(B, "XXGame B".into())].into(),
        ..Default::default()
    };
    let set = libraries(&fixture)?;
    assert_eq!(
        set.discovery.issues[&MetadataIssue::Path(PathIssue::Missing)],
        1
    );
    let names = set.resolve([A, B], &inputs);
    assert_eq!(names.apps[&A].source, NameSource::Manifest);
    assert_eq!(names.apps[&B].source, NameSource::KnownName);
    drop(set);
    fixture.sandbox.write(VDF, b"\"libraryfolders\" { \"0\"")?;
    let set = libraries(&fixture)?;
    assert_eq!(
        set.discovery.issues[&MetadataIssue::Format(FormatIssue::Malformed)],
        1
    );
    assert_eq!(
        set.resolve([A], &inputs).apps[&A].source,
        NameSource::Manifest
    );
    drop(set);
    let missing = fixture.sandbox.root().join("missing");
    let second = fixture.sandbox.path("库 B")?;
    write_vdf(&fixture, &format!("\"1\" {missing:?}\n\"2\" {second:?}"))?;
    let set = libraries(&fixture)?;
    assert_eq!(
        set.discovery.issues[&MetadataIssue::Path(PathIssue::Missing)],
        1
    );
    let locked = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(fixture.sandbox.path(SECOND_B)?)?;
    let names = set.resolve([A, B], &inputs);
    assert_eq!(names.apps[&A].source, NameSource::Manifest);
    assert_eq!(names.apps[&B].source, NameSource::KnownName);
    assert_eq!(
        names.diagnostics.issues[&MetadataIssue::Path(PathIssue::SharingConflict)],
        1
    );
    drop(locked);
    assert_eq!(
        set.resolve([B], &inputs).apps[&B].source,
        NameSource::Manifest
    );
    drop(set);
    fixture.cleanup()
}

#[test]
fn invalid_manifest_data_is_rejected_with_bounds_and_no_raw_output() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F06)?;
    fixture
        .sandbox
        .rename(VDF, "Steam Root/steamapps/parked-vdf")?;
    let set = libraries(&fixture)?;
    let path = fixture.sandbox.path(MAIN)?;
    let endings = [
        (
            manifest(81000102, "XXGame wrong identity"),
            MetadataIssue::IdentityMismatch,
        ),
        (manifest(81000101, "  "), MetadataIssue::EmptyName),
        (
            manifest(81000101, &"a".repeat(4097)),
            MetadataIssue::Format(FormatIssue::FieldTooLong),
        ),
        (
            "sub {".repeat(18) + &"}".repeat(18),
            MetadataIssue::Format(FormatIssue::TooDeep),
        ),
        (
            "x a\n".repeat(4097),
            MetadataIssue::Format(FormatIssue::TooManyFields),
        ),
        ("oversize".repeat(40_000), MetadataIssue::FileTooLarge),
        (
            "AppState { appid 81000101 nested { name XXGame }".into(),
            MetadataIssue::Format(FormatIssue::Malformed),
        ),
        (
            "AppState { appid 81000101 nested { name XXGame } }".into(),
            MetadataIssue::Format(FormatIssue::Malformed),
        ),
        (
            "AppState { appid 81000101 name XXGame name Other }".into(),
            MetadataIssue::Format(FormatIssue::Malformed),
        ),
    ];
    for (input, issue) in endings {
        fs::write(&path, input)?;
        let result = set.resolve([A], &NameInputs::default());
        assert_eq!(result.apps[&A].source, NameSource::Placeholder);
        assert_eq!(result.diagnostics.issues.get(&issue), Some(&1));
        assert!(
            !format!("{result:?}").contains("XXGame"),
            "manifest text leaked"
        );
    }
    fs::write(
        &path,
        b"\xef\xbb\xbfAppState { nested { name Other } appid 81000101 name \"XXGame\" }",
    )?;
    assert!(set.resolve([A], &NameInputs::default()).apps[&A].text == "XXGame");
    drop(set);
    fixture.cleanup()
}

#[test]
fn aliases_manifest_verified_cache_prior_name_then_identifier() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F06)?;
    let set = libraries(&fixture)?;
    let mut inputs = NameInputs {
        aliases: [(B, "XXGame alias".into())].into(),
        verified_cache: [(B, "XXGame cache".into())].into(),
        known_names: [(B, "XXGame previous".into())].into(),
    };
    let first = set.resolve([B], &inputs);
    assert_eq!(first.apps[&B].source, NameSource::Alias);
    assert_eq!(first.diagnostics.manifest_opens, 0);
    inputs.aliases.remove(&B);
    assert_eq!(
        set.resolve([B], &inputs).apps[&B].source,
        NameSource::Manifest
    );
    fixture
        .sandbox
        .rename(SECOND_B, "库 B/steamapps/uninstalled")?;
    assert_eq!(
        set.resolve([B], &inputs).apps[&B].source,
        NameSource::VerifiedCache
    );
    inputs.verified_cache.remove(&B);
    let known = set.resolve([B], &inputs);
    assert_eq!(known.apps[&B].source, NameSource::KnownName);
    assert!(known.apps[&B].text == "XXGame previous");
    inputs.known_names.remove(&B);
    let fallback = set.resolve([B], &inputs);
    assert_eq!(fallback.apps[&B].source, NameSource::Placeholder);
    assert!(fallback.apps[&B].text == "AppID 81000102");
    drop(set);
    fixture.cleanup()
}

#[test]
fn nonstandard_ids_are_independent_and_names_are_only_text() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F06)?;
    let first = AppIdentity::UnverifiedNegative(-9);
    let second = AppIdentity::UnverifiedUnsigned(1 << 32);
    let ordinary = AppIdentity::Steam(81000999);
    let alias = "<b>XXGame & A</b> \"name\"";
    let inputs = NameInputs {
        aliases: [(A, alias.into()), (ordinary, "\t ".into())].into(),
        ..Default::default()
    };
    let names = libraries(&fixture)?.resolve([first, second, ordinary, A, B], &inputs);
    assert_eq!(names.apps.len(), 5);
    for id in [first, second, ordinary] {
        assert_eq!(names.apps[&id].source, NameSource::Placeholder);
    }
    assert!(names.apps[&first].text != names.apps[&second].text);
    assert!(names.apps[&A].text == alias);
    assert!(!format!("{names:?}").contains(alias));
    assert_eq!(names.diagnostics.manifest_opens, 4);
    fixture.cleanup()
}

#[test]
fn dangerous_library_paths_and_junctions_do_not_block_safe_libraries() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F06)?;
    let root = fixture.sandbox.root();
    let redirected = root.join("redirected");
    let status = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J", "redirected", ".."])
        .current_dir(root)
        .output()?;
    assert!(status.status.success(), "test junction failed");
    let normal = fixture.sandbox.path("库 B")?;
    let write = write_vdf(
        &fixture,
        &format!(
            r#""1" "\\\\synthetic.invalid\\share"
"2" {redirected:?}
"3" "C:relative"
"4" {normal:?}"#
        ),
    );
    let set = write.and_then(|_| libraries(&fixture));
    fs::remove_dir(redirected)?;
    let set = set?;
    assert_eq!(set.discovery.libraries, 2);
    assert_eq!(
        set.discovery.issues[&MetadataIssue::Path(PathIssue::InvalidPath)],
        2
    );
    assert_eq!(
        set.discovery.issues[&MetadataIssue::Path(PathIssue::ReparsePoint)],
        1
    );
    let names = set.resolve([A, B], &NameInputs::default());
    assert_eq!(names.diagnostics.manifest_opens, 4);
    assert!(
        names
            .apps
            .values()
            .all(|entry| entry.source == NameSource::Manifest)
    );
    drop(set);
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn repeated_observations_use_one_manifest_lookup_per_identity_and_library() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F06)?;
    let before = fixture.sandbox.snapshot()?;
    let set = libraries(&fixture)?;
    let names = set.resolve(
        (0..20_000).map(|i| if i % 2 == 0 { A } else { B }),
        &NameInputs::default(),
    );
    assert_eq!(names.diagnostics.manifest_opens, 4);
    assert_eq!(names.diagnostics.bytes_read, 171);
    assert_eq!(names.apps.len(), 2);
    assert!(!format!("{names:?}").contains("XXGame"));
    drop(set);
    assert!(
        fixture.sandbox.snapshot()? == before,
        "source files changed"
    );
    fixture.sandbox.check_sentinel()?;
    assert!(before.contains_key(Path::new(VDF)));
    fixture.cleanup()
}
