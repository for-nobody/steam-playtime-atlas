# Steam Playtime Atlas

A lightweight, privacy-first Steam playtime tracker for Windows, built with Rust, SQLite and standalone HTML dashboards.

**M2 · Windows collection verified on Windows 11 x64.** Collection runs through the Rust library and a dedicated test host. The Windows executable recognizes the launch modes below. Only `--version` is operational. The collection demonstration uses synthetic files and an in-memory receiver. [Project brief](docs/initial_need/00_PROJECT_PROPOSAL.md) · [Task status](docs/tasks/README.md)

## Build and check the version on Windows

Use stable Rust for `x86_64-pc-windows-msvc`, the MSVC C++ build tools and a Windows SDK. The project uses the Rust standard library and the repository's `Cargo.lock`. Run these commands from the repository root in PowerShell with the default Cargo target directory.

```powershell
cargo test --locked --offline --all-targets
cargo build --locked --offline --release --bin PlaytimeAtlas
& .\target\release\PlaytimeAtlas.exe --version | Out-Host
$LASTEXITCODE
```

Release uses the Windows GUI subsystem. Double-clicking the executable exits silently. Pipe or redirect the output to read it from a shell. Debug builds use the console subsystem.

## Verify M1 on Windows 11 x64

Prepare a disposable VM with no personal Steam data, a standard user account, PowerShell 5.1 or later, the build tools above, rustfmt and Clippy. Install tools before disconnecting the network. Run the [verification script](scripts/verify-m1.ps1) from the repository root or by its full path from another directory.

```powershell
& .\scripts\verify-m1.ps1
$LASTEXITCODE
```

The script builds offline, runs the library and integration tests, checks the Release executable and verifies cleanup. It requires the default Atlas data directory to be absent. Exit code 0 covers the automated checks only. A nonzero result identifies the failing check. For desktop and network acceptance, follow the [M1E instructions](docs/tasks/complete_tasks/M1E_WINDOWS_VM_ACCEPTANCE.md). Use `-PauseForMonitor` to pause after compilation while a separate observer starts recording on an isolated network.

## Reproduce M2 collection on Windows 11 x64

Use the same offline toolchain and an isolated VM with a standard user account. M2 keeps the standard-library build and uses Windows system libraries for local file identity, registry queries and boundary digests. Run these commands from the repository root.

```powershell
& .\scripts\verify-m2.ps1
cargo test --locked --offline --release --test collection_pipeline g01_collect_and_resume -- --exact --show-output
```

The verification script runs the M1 regressions and all six M2 test targets in Debug and Release. The standalone example reads two synthetic logs, accepts five observations, resumes with zero new observations, and reads five again with a fresh receiver. Both file offsets are checked on all three runs. The test receiver keeps its state in memory for the duration of a single process. [M2 collection details](docs/tasks/complete_tasks/M2F_COLLECTION_PIPELINE.md) · [Windows acceptance results](docs/tasks/complete_tasks/M2G_WINDOWS_VM_ACCEPTANCE.md)

## M1 command-line behavior

Pass at most one exact, lowercase option. The table describes the current exit codes and redirected output. Update the matching tests when a mode becomes operational.

| Input or outcome | Exit code | Output |
| --- | --- | --- |
| `--version` | 0 | One line on stdout, `PlaytimeAtlas <package version>` |
| Execution failure | 1 | `EXECUTION_FAILED` on stderr |
| Unknown, repeated, combined or extra arguments, including an empty string | 2 | `INVALID_ARGUMENT` on stderr |
| No arguments, `--once`, `--tray`, `--dashboard`, `--report` or `--verify` | 3 | `NOT_IMPLEMENTED` on stderr |

The planned default launch will sync once and open the offline report. Explicit `--once` will run silently. The remaining modes will provide tray monitoring, local editing, report generation and read-only verification, respectively.

## What counts as playtime?

Suppose XXGame runs from 20:00 to 23:00 and another game runs from 21:00 to 22:00. The report will show three hours for XXGame, one hour for the other game and **three hours overall**. The shared hour counts once in the daily total.

Atlas will reconstruct sessions from the Steam logs still available on the PC. The earliest recoverable date depends on which logs Steam has kept. It will record start and end times, preserve short runs, and flag missing information for review. Loading screens, idle time and time in the background count toward runtime.

## Planned workflow

- **Run once** to reconcile Steam’s current and rotated logs with local history, refresh the report and exit.
- **Stay in the Windows tray** to follow log changes and capture process exits without a permanent application window.
- **Open `Dashboard.html`** in a browser to explore a self-contained, offline snapshot. Start a local editing session from the tray to confirm a recovery, correct a time or undo a change.
- **Keep the original record.** A correction adds a version with the previous and new values, the time of the change and an optional reason. Later scans leave that decision intact.

## Data stays on the PC

The application will make no Internet or LAN requests. Editing uses a short-lived service bound to `127.0.0.1`. The collector reads Steam and Windows records in place and keeps structured session data without archiving the source logs.

> **The HTML report contains readable personal history.** Database encryption does not protect this file. Keep reports, keys, databases and real logs out of public repositories.

## 中文说明

Steam Playtime Atlas 是一款面向 Windows 的本地 Steam 游戏时间记录工具。M1 工程基础和 M2 采集均已通过 Windows 11 x64 虚拟机验收。正式程序仅支持查询版本号，双击会静默退出。M2 的 Rust 库和测试宿主已用合成输入验证目录发现、双日志读取、增量、重放和多库名称解析，采集进度仅在单个测试进程内保留。后续将支持场次存储、单游戏时长、全局重叠合并及逐场修正和撤销。

在无个人数据的 Windows 11 x64 测试虚拟机中预先备好构建工具、rustfmt 和 Clippy。断网后用普通用户在仓库根运行 `& .\scripts\verify-m2.ps1`。退出码 0 表示 M1 回归和 M2 自动检查通过，隔离网络监测另行记录。上面的 G01 命令可单独复现首次读取、续读和冷启动。 [任务进度与验收记录](docs/tasks/README.md)

[立项与文档索引](docs/initial_need/00_PROJECT_PROPOSAL.md) · [产品需求](docs/initial_need/01_PRODUCT_REQUIREMENTS.md) · [架构与运行方式](docs/initial_need/02_SYSTEM_ARCHITECTURE.md) · [虚拟机验收计划](docs/initial_need/07_ACCEPTANCE_CRITERIA.md)

## Project status and license

This independent project is unaffiliated with Valve. No project license has been selected.
