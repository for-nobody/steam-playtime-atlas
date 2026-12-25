#![cfg(windows)]
#![allow(
    dead_code,
    reason = "Tray presentation tests import the internal resident modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/report/mod.rs"]
mod report;
#[path = "../src/resident.rs"]
mod resident;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;

use resident::tray::{status_in, verify_menu};
use resident::{Control, Coverage, Issue, Phase, Snapshot};

#[test]
fn unknown_partial_paused_and_failed_statuses_remain_distinguishable() {
    let healthy = Snapshot {
        phase: Phase::Ready,
        coverage: Coverage::Complete,
        listening: true,
        ..Snapshot::default()
    };
    for lang in 0..4 {
        let status = |s| status_in(s, lang);
        let values = [
            status(Snapshot::default()),
            status(healthy),
            status(Snapshot {
                coverage: Coverage::Unavailable,
                ..healthy
            }),
            status(Snapshot {
                phase: Phase::Paused,
                ..healthy
            }),
            status(Snapshot {
                coverage: Coverage::Partial,
                ..healthy
            }),
            status(Snapshot {
                error: Some(Issue::Key),
                ..healthy
            }),
            status(Snapshot {
                phase: Phase::Stopping,
                ..healthy
            }),
            status(Snapshot {
                busy: true,
                ..healthy
            }),
        ];
        assert_eq!(
            values
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            values.len()
        );
        if lang == 0 {
            assert!(values[3].contains("补读"));
        }
        assert!(values.iter().all(|s| s.encode_utf16().count() < 128));
        assert!(values.iter().all(|text| text.starts_with("PlaytimeAtlas")));
    }
}

#[test]
fn repeatedly_building_native_menus_releases_all_user_handles() {
    let (before, after) = verify_menu(Control::new(|| {}), 64).unwrap();
    assert_eq!(before, after);
}
