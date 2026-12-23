#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The guest exercise imports the internal recovery and storage modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/recovery_child.rs"]
mod recovery_child;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/recovery_scenarios.rs"]
mod scenarios;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;

use std::io;
use std::path::PathBuf;

#[test]
fn exercise_manual() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if !args
        .windows(2)
        .any(|items| items == ["--exact", "exercise_manual"])
    {
        return Ok(());
    }
    let Ok(case) = std::env::var("ATLAS_M5_CASE") else {
        return Ok(());
    };
    let phase = std::env::var("ATLAS_M5_PHASE").map_err(io::Error::other)?;
    if phase == "Preflight" {
        sandbox::packaged_temporary_parent()
            .map_err(|error| io::Error::other(format!("M5H runtime temp: {:?}", error.kind())))?;
        println!("M5H runtime_temp=local fixture_created=0");
        return Ok(());
    }
    let root = PathBuf::from(std::env::var_os("ATLAS_M5_ROOT").ok_or(io::ErrorKind::InvalidInput)?);
    let candidate = std::env::var("ATLAS_M5_CANDIDATE").map_err(io::Error::other)?;
    let lab = scenarios::Lab::checked(root, case, candidate)?;
    match phase.as_str() {
        "Prepare" => lab.prepare(),
        "Arm" => lab.arm(),
        "Verify" => lab.verify(),
        "Cleanup" => lab.cleanup(),
        _ => Err(io::Error::other("M5H unsupported manual phase")),
    }
}

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}
