# Steam Playtime Atlas

A lightweight, privacy-first Steam playtime tracker for Windows, built with Rust, SQLite and standalone HTML dashboards.

**M1 · Engineering foundation verified on Windows 11 x64.** The Windows executable recognizes the launch modes below. Only `--version` is operational. Atlas cannot yet collect real playtime or recover your history. The lifecycle tests use synthetic files and a separate test process. [Project brief](docs/initial_need/00_PROJECT_PROPOSAL.md) · [Task status](docs/tasks/README.md)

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

Steam Playtime Atlas 是一款面向 Windows 的本地 Steam 游戏时间记录工具。M1 工程基础已通过 Windows 11 x64 虚拟机验收。当前版本仅支持查询版本号，双击会静默退出。按需执行和常驻启停通过合成数据与独立测试宿主验证，尚不能采集或恢复真实游戏历史。后续将支持保留每款游戏的独立时长、合并全局重叠时间，以及逐场修正和撤销。

在无个人数据的 Windows 11 x64 测试虚拟机中预先备好构建工具、rustfmt 和 Clippy。断网后用普通用户在仓库根运行 `& .\scripts\verify-m1.ps1`。退出码 0 表示自动检查通过，桌面双击和隔离网络监测需另行核对。详见[任务进度与验收记录](docs/tasks/README.md)。

[立项与文档索引](docs/initial_need/00_PROJECT_PROPOSAL.md) · [产品需求](docs/initial_need/01_PRODUCT_REQUIREMENTS.md) · [架构与运行方式](docs/initial_need/02_SYSTEM_ARCHITECTURE.md) · [虚拟机验收计划](docs/initial_need/07_ACCEPTANCE_CRITERIA.md)

## Project status and license

This independent project is unaffiliated with Valve. No project license has been selected.
