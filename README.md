# Steam Playtime Atlas

Track Steam playtime on Windows 11 x64. Atlas reads local Steam logs, keeps an encrypted history on your PC and builds a self-contained HTML report. Overlapping games count once in the overall total.

在 Windows 11 x64 上用本地 Steam 日志记录游玩时间。历史保存在本机加密库中，可按游戏、日期和场次查看。多款游戏同时运行时，总时长只计算一次。

## Windows 11 x64 · v1.1.1

**[Download for Windows x64 / 下载 Windows x64 版](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.1.1/SteamPlaytimeAtlas-v1.1.1-windows-x64.zip)** · [SHA256SUMS.txt](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.1.1/SHA256SUMS.txt) · [v1.1.1 on GitHub / 正式版](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.1.1)

ZIP SHA-256 `b768985e4e143e0368d8f025e72388acd5633bff97b179ed2cd14f5ddfd84fa9`

The Windows executable uses the Microsoft Visual C++ x64 runtime. You can upgrade directly from v1.0.0.

Windows 程序依赖 Microsoft Visual C++ x64 运行库。可从 v1.0.0 直接升级。

**Before upgrading**, exit all instances and back up the entire `%LOCALAPPDATA%\SteamPlaytimeAtlas` folder, preserving permissions. Keep `playtime.db` and `playtime.key` together. The key is protected by Windows DPAPI. Restore under the same Windows account on the same PC. An older app cannot open the migrated database. Rolling back requires restoring the complete pre-upgrade backup and loses later changes.

**升级前请退出全部实例，保留权限并备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas`。** 同一份备份里的 `playtime.db` 和 `playtime.key` 必须成对保留。密钥由 Windows DPAPI 保护，请在原机原账户恢复。旧版无法打开迁移后的库，回退需要恢复升级前的完整备份，后续修改会丢失。

1. **Open the app.** Extract the ZIP and double-click `PlaytimeAtlas.exe`. Review the first import or defer it. A single tab opens the overview after a one-time sync.
2. **Check or correct a session.** Open **Sessions**, expand a row or fill in a missing time, review the automatic preview and confirm. Choose **Confirm in bulk** to select eligible estimates. **Select all** covers the filtered list, including unloaded sessions and excluding hidden short sessions. **Confirm selected** shows the increase after overlaps. Choose **Confirm and count** to save, or press Esc to return. Each batch can be undone separately. A time interval with an uncertain local date can still count toward the total.
3. **Choose how to run.** Under **Settings → General**, you can opt into the startup chooser or background collection. Starting at sign-in is separate. Closing the last local tab normally ends an on-demand session. The standalone `Dashboard.html` is a read-only copy with **unencrypted history**.

1. **打开应用。** 解压并双击 `PlaytimeAtlas.exe`。首次可确认导入或留待稍后处理。按需模式同步一次，随后在同一标签查看概览。
2. **修改场次。** 打开「场次记录」，展开一场或直接补填缺项，核对自动预览后确认。有可确认的估算时，点「批量确认」后按需勾选。全选覆盖筛选内尚未加载的场次，跳过隐藏的短场。点「确认所选」核对去重后的净增，再点「确认计入」。Esc 逐层返回，每批可独立撤销。已计入总量但未出现在日历中的记录，请检查分日依据和所选周。
3. **选择启动方式。** 在「设置 → 常规 → 双击程序时」可改为「启动时让我选择」或「在后台运行」。登录启动需单独开启。按需模式通常在最后一个本机页面关闭后退出。单独打开的 `Dashboard.html` 是**含明文历史的只读快照**。

[简体中文 · 繁體中文 · English · 日本語](docs/design/M11/QUICKSTART.md) · [Changes and limits / 更新与限制](docs/design/M11/RELEASE_NOTES.md) · [Build and verification / 构建与验证](docs/design/M11/RELEASE.md) · [Task status / 开发进度](docs/tasks/README.md)

## Development and verification history · 开发与验收记录

**M11 · v1.1.1** Windows regression covered 44 targets with 462 tests passed and no failures. The resource test ran separately. The interactive desktop test was excluded. The unpacked EXE was tested with synthetic data and headless Edge.

**M11 · v1.1.1** 在 Windows 本机完成 44 个目标的回归，462 项通过，0 项失败。资源测试单独运行。解包后的正式程序使用合成数据及无头 Edge 验证，未覆盖真实桌面操作。

[Local regression / 本机回归](docs/design/M11/CANDIDATE_J1.md) · [Build verification / 构建核验](docs/design/M11/BUILD_J1.md) · [Source inventory / 输入清单](docs/design/M11/CANDIDATE_INPUTS_J1.sha256) · [Release verification / 发布核验](docs/design/M11/PUBLISHED.md)

<details>
<summary>Previous milestones · 历史里程碑</summary>

**M9 · v1.0.0** passed all 9 release checks. Local regression covered 409 passing tests and a separate 60-second resource sample. The Windows x64 package was rebuilt in a fresh directory and verified after download. VM, desktop and long-duration checks were outside this release’s scope.

**M9 首发验收 9 组通过。** 本机回归通过 409 项，另完成短时资源采样。正式版已在全新目录重编译并回下载核验。本轮未做虚拟机、真实桌面或长期负载测试。

[Acceptance records / 首发验收记录](docs/tasks/README.md) · [Release checksums / 发布文件摘要](docs/tasks/complete_tasks/M9C_GITHUB_RELEASE.md) · [Rebuild and release procedure / 重编译与发布手册](docs/design/M9/RUNBOOK.md)

**M8 is archived with 11 checks passed and 1 blocked.** M8D-01 still needs a Windows desktop check of the release build, tray and default browser. Independent network monitoring for T30 remains blocked and is tracked separately. [Acceptance record](docs/tasks/complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md) · [Offline VM guide](docs/design/M8/VM_HANDOFF.md)

**M7 is archived with 87 checks passed and 13 blocked.** The Windows VM passed 397 tests in each build profile on the final ordinary run. Full network isolation, independent monitoring, a second clean VM and some desktop checks remain unverified. [Windows results](docs/design/M7/VM_RESULTS.md) · [Open checks and archive](docs/tasks/README.md) · [M8 handoff](docs/tasks/complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md)

**M6 Windows tray work is archived.** Run `PlaytimeAtlas.exe --tray` to start resident collection. The final host regression passed 371 tests in each of Debug and Release. Of 73 acceptance checks, 64 passed and 9 remain blocked. [Acceptance status](docs/tasks/README.md) · [Windows results and M7 handoff](docs/tasks/complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md)

**M5 recovery verified on Windows 11 x64.** The VM passed 312 tests in each of Debug and Release. [M5 acceptance and M6 handoff](docs/tasks/complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md)

**M4 timing engine verified on Windows 11 x64.** The VM passed 231 tests in each of Debug and Release. Independent monitoring recorded zero network events for the application, test hosts and their helper processes. [M4 acceptance and M5 handoff](docs/tasks/complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md)

**M3 · Encrypted storage verified on Windows 11 x64.** The offline VM passed 148 tests in each of Debug and Release and cross-account DPAPI and recovery checks. The isolated monitoring rerun recorded zero network events for the application, test hosts and their helper processes. [M3 acceptance record and M4 handoff](docs/tasks/complete_tasks/M3I_WINDOWS_VM_ACCEPTANCE.md)

**M2 · Windows collection verified on Windows 11 x64.** Collection runs through the Rust library and a dedicated test host. The executable supports `--version` and read-only `--verify` on Windows. The collection demonstration uses synthetic files and an in-memory receiver. [Project brief](docs/initial_need/00_PROJECT_PROPOSAL.md) · [Task status](docs/tasks/README.md)

**M3A · SQLCipher build and connections verified on Windows 11 x64.** The offline VM run passed 82 Debug regression tests and five storage tests in each build profile. [M3A acceptance record](docs/tasks/complete_tasks/M3A_SQLCIPHER_BUILD_AND_CONNECTIONS.md)

**M3B · Database initialization and current-user key protection verified.** The offline Windows 11 x64 VM passed 90 Debug regression tests and eight initialization tests in each build profile. Two standard accounts independently verified file access restrictions and DPAPI user scope on synthetic data. [M3B acceptance record](docs/tasks/complete_tasks/M3B_DPAPI_AND_DATABASE_BOOTSTRAP.md)

**M3C · Versioned schema and storage types verified.** The offline Windows 11 x64 VM passed 99 Debug regression tests and nine schema tests in each build profile. The storage library rejects incompatible databases and retains only the defined structured fields. [M3C acceptance record](docs/tasks/complete_tasks/M3C_SCHEMA_AND_DATA_CONTRACTS.md)

</details>

## Build and check the version on Windows

Use stable Rust for `x86_64-pc-windows-msvc`, the MSVC C++ build tools and a Windows SDK. Prepare the locked native dependencies below. The full test suite also needs Node.js, Playwright, Edge and an independent SQLite CLI. Use isolated temporary and application data directories. See the [Windows release procedure](docs/design/M11/RELEASE.md) for the tested environment and release checks. Run them from the repository root in PowerShell with the default Cargo target directory.

```powershell
cargo test --locked --offline --all-targets
cargo build --locked --offline --release --bin PlaytimeAtlas
& .\target\release\PlaytimeAtlas.exe --version | Out-Host
$LASTEXITCODE
```

Release uses the Windows GUI subsystem. Double-clicking opens the app by default. To use the tray instead, choose **Run in the background** in Settings. Pipe or redirect output to read it from a shell. Debug builds use the console subsystem.

## Prepare the encrypted storage build

Use an x64 Developer PowerShell with MSVC `cl.exe`, `nmake.exe` and `dumpbin.exe`, the Windows SDK, and Windows-native Perl. The Windows target selects bundled SQLCipher and vendored OpenSSL through `rusqlite`. Save the Cargo cache and the build tools outside the checkout. Set `OPENSSL_SRC_PERL` to the absolute path of the chosen native `perl.exe` and `OPENSSL_RUST_USE_NASM=0` for the tested build configuration. Set `ATLAS_TEST_SQLITE3` to the absolute path of an independent, ordinary SQLite CLI for the encrypted-file negative control. The standalone Release executable uses the Windows system libraries and the x64 Microsoft Visual C++ runtime installed on the test machine.

During tool preparation, populate the cache with `cargo fetch --locked --target x86_64-pc-windows-msvc`. Once the cache is ready, run the following checks in a clean Cargo target directory.

```powershell
cargo tree -e features --locked --offline --target x86_64-pc-windows-msvc
cargo test --locked --offline --all-targets
cargo test --locked --offline --test storage_engine -- --show-output
cargo test --locked --offline --release --test storage_engine -- --show-output
```

The M1 and M2 validation records describe the original standard-library builds. The storage tests create encrypted synthetic databases in isolated temporary directories.

<details>
<summary>Historical Windows test procedures for M1–M5</summary>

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

## Verify encrypted storage on Windows 11 x64

Prepare the native tools, rustfmt, Clippy and the locked Cargo cache before disconnecting a Windows 11 x64 VM. Use a standard account in a VM with no personal data and no existing Atlas directory. Run the [M3 script](scripts/verify-m3.ps1) from the checkout or by its full path from another directory.

```powershell
$env:CARGO_TARGET_DIR = Join-Path ([IO.Path]::GetTempPath()) ('atlas-build-' + [guid]::NewGuid().ToString('N'))
& .\scripts\verify-m3.ps1
$LASTEXITCODE
```

The script builds offline, runs the M1 and M2 regressions plus eight storage targets in Debug and Release, checks the in-memory and encrypted-store G01 cases, and runs the current Release executable from a separate directory. Exit code 0 covers these automated checks. For independent monitoring, run again with `-PauseForMonitor` on the isolated network and start the observer during the pause. Cross-account DPAPI, process and network observation, and deployment results are recorded in the task index. [Task status and acceptance records](docs/tasks/README.md)

The library protects each database key with Windows DPAPI for the current user. Moving the database and its key envelope to another user or machine, reinstalling Windows, or losing the envelope can make the history unreadable.

## Verify the M4 timing engine offline

Prepare the same locked toolchain and cache as for M3. As a standard user in a disposable Windows 11 x64 VM, set an empty Cargo target directory outside the checkout as shown above. Run the timing verifier while disconnected. For the second run, use an isolated network without external routes and start the independent observer during the pause.

```powershell
& .\scripts\verify-m4.ps1
$LASTEXITCODE
& .\scripts\verify-m4.ps1 -PauseForMonitor
$LASTEXITCODE
```

The script runs the M1–M3 regressions and eight timing targets in Debug and Release. It checks the three exact G01 cases separately. The timing G01 takes five observations through encrypted persistence and a read-only reopen to one 3,600-second session. K01 checks window clipping, exclusion, persisted revision and undo. The M4 test hosts exercise the synchronization and statistics engine directly. For the current executable, see [Command-line behavior](#command-line-behavior). [M4 acceptance criteria and evidence](docs/tasks/complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md)

## Verify recovery on Windows

Reuse the locked M4 toolchain, offline cache, native Perl and independent SQLite executable. Run the automatic suite as a standard user in a disposable Windows 11 x64 VM. Keep the Cargo target directory outside the checkout.

```powershell
& .\scripts\verify-m5.ps1
$LASTEXITCODE
& .\scripts\verify-m5.ps1 -PauseForMonitor
$LASTEXITCODE
```

The verifier runs M1–M4 and eight recovery targets in Debug and Release. The three G01 cases and the R02 case run separately. R02 uses synthetic logs and clock values to recover one 7,260-second session without advancing the log cursor. M5 passed all 74 acceptance checks, including the five native VM exercises, the clean offline build and the independently observed run on an isolated network. [VM exercises](docs/tasks/complete_tasks/M5H_WINDOWS_VM_SCENARIOS.md) [Acceptance and M6 handoff](docs/tasks/complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md)

The internal engine preserves uncertain endings and requires an explicit decision before a recovery suggestion changes an archived session. M7 and M8 cover reports and editing.

</details>

## Run the Windows tray

```powershell
& .\target\release\PlaytimeAtlas.exe --tray
```

Open the notification-area menu to sync, pause, resume or exit. Resuming reads the portions of both Steam logs that are still available. Pause applies to the current resident session. Safe exit releases the watcher and process waits and preserves unfinished sessions. A repeat tray launch confirms the existing tray in the same interactive session. The instance owns writes to the current user's `%LOCALAPPDATA%\SteamPlaytimeAtlas`. First use initializes an empty data root. Normal operation requires no elevation. Double-click opens the app by default. Sign-in registration is separate and uses the current user's Run key only after an explicit choice.

The application uses a local named pipe for instance commands.

<details>
<summary>Historical tray and browser checks for M6–M8</summary>

`scripts/verify-m6.ps1` runs the automated suite on an isolated Windows host with offline dependencies. `-PauseForMonitor` adds a checkpoint for an independent observer. VM testing has ended. The remaining gaps cover a non-Windows build, account and session isolation, sign-in and startup policy, menu actions during a busy sync, and resource measurements. [Desktop tests and resource measurements](docs/tasks/complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md#资源记录表)

## Check the offline report on Windows

For M8 use `scripts/verify-m8.ps1 -Mode Quick` or `-Mode Candidate`. [Test scope, offline setup and desktop prerequisites](docs/design/M8/VALIDATION.md) explain the separate desktop gate.

Use a disposable Windows account and a prepared offline toolchain. Run `scripts/verify-m7.ps1` from any directory, then `scripts/test-m7-driver.ps1` for negative controls. The browser tests require Node, Playwright and Chrome or Edge. The [VM guide](docs/design/M7/VM_HANDOFF.md) covers candidate verification, the monitor checkpoint and the evidence returned for each case.

</details>

## Command-line behavior

Pass at most one exact, lowercase option. The table describes the current exit codes and redirected output.

| Input or outcome | Exit code | Output |
| --- | --- | --- |
| `--help` | 0 | Localized usage without initialization or collection |
| `--version` | 0 | One line on stdout, `PlaytimeAtlas <package version>` |
| `--verify` with an existing consistent database | 0 | `VERIFY_OK` on stdout |
| `--verify` without an initialized database | 1 | `VERIFY_NOT_INITIALIZED` on stderr |
| `--verify` when consistency could not be confirmed | 1 | A fixed category on stderr, such as `VERIFY_ACCESS_FAILED`, `VERIFY_BUSY`, `VERIFY_RECOVERY_REQUIRED`, `VERIFY_UNSUPPORTED`, `VERIFY_INCONSISTENT` or `VERIFY_FAILED` |
| Execution failure | 1 | `EXECUTION_FAILED` on stderr |
| Unknown, repeated, combined or extra arguments, including an empty string | 2 | `INVALID_ARGUMENT` on stderr |
| `--tray`, or no arguments with background mode selected | 0 | The first instance stays in the tray until safe exit. A later instance exits on confirmation. |
| No arguments, default settings | 0 | Sync once and open a single local tab. Stay available until the last session ends |
| No arguments, startup chooser enabled | 0 | Open the app, view an existing offline report or cancel. A missing report returns 1 and `REPORT_UNAVAILABLE_OPEN_APP_FIRST` |
| `--once` | 0 | Sync and refresh silently. A paused tray stays paused and returns `SYNC_PAUSED` |
| `--report` | 0 | Rebuild from an existing readable store without checking Steam or opening a browser |
| Report, browser or writer error | 1 | `REPORT_DATA_FAILED`, `REPORT_PUBLISH_FAILED`, `BROWSER_FAILED`, `WRITER_BUSY` or `SYNC_PAUSED` |
| `--dashboard` | 0 | Open a temporary local editor in the default browser. The standalone owner exits when its last grant expires or closes. A forwarded command returns after the owner opens the browser. |

Run `& .\target\release\PlaytimeAtlas.exe --verify | Out-Host` to check the existing database under the current user's `%LOCALAPPDATA%\SteamPlaytimeAtlas`. The check does not initialize or repair the database, read Steam, or generate a report. Exit code 0 confirms consistency of the checked database. Steam log coverage is outside this check.

Open `%LOCALAPPDATA%\SteamPlaytimeAtlas\Dashboard.html` in a modern browser. The optional startup chooser can open this file directly. In the tray, **Manage sessions** opens the local session list. Under **More**, you can view pending sessions or rebuild the offline report even while collection is paused. A missing source can still yield a usable report marked unavailable. Check coverage and the cutoff in the footer. Rebuilds without live evidence leave open sessions pending. Gaps in historical offset evidence stay unallocated. If publication fails, keep the last complete report, release any file lock and retry with `--report`. A browser launch failure leaves the file available. An open tab or copied file remains a snapshot. Reload the original to see later changes.

### Edit a local record on Windows

Double-click the app and open Sessions, or select “Manage sessions” in the tray. The explicit editor is also available with `PlaytimeAtlas.exe --dashboard`. First sync if the store is missing. A standalone editor uses the existing encrypted store without discovering Steam. The tray owner accepts edits while paused and keeps collection paused. The list of errors above also applies to opening the editor. The offline HTML stays read-only.

On the records tab, expand an archived session. Edit local dates and times to the second, check UTC offsets and optionally explain the change. Preview the totals before confirming. You can undo a revision, decide a suggestion, exclude or restore a session or game, and change the game alias. A conflict keeps the draft for review. If a reply is lost, query the original result or reopen history. A saved change remains saved if report publication fails. Release the file lock and rebuild only.

Local browsing, the first history review and editing share a temporary IPv4 loopback listener. Review access is limited to its initial scope, confirmations and undoing its own batches. Each deliberate launch grants one tab 60 seconds to exchange a one-time URL fragment, which the page removes immediately. Browser history, extensions or launch tools may still see that fragment. Never share the launch URL. A tab keeps its credentials and drafts in memory. Refreshing requires a new launch. Inactivity expires after 10 minutes and renewal is limited to an hour in total. Use **End session** for one tab or **End all editing** in the tray for all active sessions. A lost tab may time out later.

## What counts as playtime?

Suppose XXGame runs from 20:00 to 23:00 and another game runs from 21:00 to 22:00. The report will show three hours for XXGame, one hour for the other game and **three hours overall**. The shared hour counts once in the daily total.

The timing engine pairs available Steam observations into sessions, preserves short runs and flags missing or conflicting boundaries for review. It reads the effective revision and unions reliable, included intervals per game and across games. Short-session display filters leave the totals intact. Archived endpoints keep their original time evidence. Daily allocation requires historical local-date evidence across the contributing interval. An interval with reliable UTC and uncertain local dates contributes to the overall total and appears separately as unallocated time. Loading screens, idle time and time in the background count toward runtime.

## Offline workflow

- **Run `--once`** to reconcile Steam’s current and rotated logs with local history, refresh the report and exit. Resume collection first if the tray is paused.
- **Stay in the Windows tray** to follow log changes and capture process exits without a permanent application window.
- **Open `Dashboard.html`** in a browser to explore a self-contained, offline snapshot. Use the overview, calendar, session records and settings tabs. Revision history is read-only.
- **Keep the original record.** A correction adds a version with the previous and new values, the time of the change and an optional reason. Later scans leave that decision intact.

## Data stays on the PC

The offline report needs no network access. Opening the app for local browsing, history review or editing starts a temporary loopback service. The offline report never connects to it. The collector reads Steam and Windows records in place and keeps structured session data without archiving the source logs.

> **The HTML report contains readable personal history.** Database encryption does not protect this file. Keep reports, keys, databases and real logs out of public repositories.

## 中文说明

[项目需求与文档索引](docs/initial_need/00_PROJECT_PROPOSAL.md) · [当前产品设计](docs/design/M11/README.md) · [回归与发布手册](docs/design/M11/RELEASE.md)

<details>
<summary>早期版本开发和验收记录（M1–M8）</summary>

M1 工程基础和 M2 采集均已通过 Windows 11 x64 虚拟机验收。M2 的 Rust 库和测试宿主已用合成输入验证目录发现、双日志读取、增量、重放和多库名称解析。

M3 加密存储已通过 Windows 11 x64 虚拟机验收。Debug 和 Release 各通过 148 项，跨账户 DPAPI、进程中断恢复和只读核验通过。隔离观察复测中，正式程序、测试宿主及其辅助进程的网络事件均为 0。[M3 验收与 M4 交接](docs/tasks/complete_tasks/M3I_WINDOWS_VM_ACCEPTANCE.md)

可运行 `& .\target\release\PlaytimeAtlas.exe --verify | Out-Host`，核验当前用户 `%LOCALAPPDATA%\SteamPlaytimeAtlas` 中已有的加密库。通过时输出 `VERIFY_OK` 并退出 0。缺库时输出 `VERIFY_NOT_INITIALIZED` 并退出 1。权限、忙、需恢复、不兼容和不一致会返回上表所列固定类别。核验不建库、不修复、不读取 Steam、不生成报告。结果只覆盖所核验数据库的一致性。

在无个人数据的 Windows 11 x64 测试虚拟机中预先备好构建工具、rustfmt 和 Clippy。断网后用普通用户在仓库根运行 `& .\scripts\verify-m2.ps1`。退出码 0 表示 M1 回归和 M2 自动检查通过，隔离网络监测另行记录。上面的 G01 命令可单独复现首次读取、续读和冷启动。 [任务进度与验收记录](docs/tasks/README.md)

M3A 已在断网的 Windows 11 x64 虚拟机通过 SQLCipher 构建和连接验收。离线构建需预备锁定的 Cargo 缓存、MSVC C++ 工具、Windows SDK 和 Windows 原生 Perl。存储专项使用隔离的合成数据库和独立的普通 SQLite 命令行工具。

M3B 已通过当前用户密钥封装与数据库初始化验收。断网客体通过 90 项 Debug 回归，初始化专项在 Debug 和 Release 各通过 8 项。两个普通账户分别验证了原文件的访问限制和可读对照封装的 DPAPI 用户范围。[M3B 验收记录](docs/tasks/complete_tasks/M3B_DPAPI_AND_DATABASE_BOOTSTRAP.md)

M3C 已通过首版库结构、兼容性和最小留存验收。断网客体通过 99 项 Debug 回归，库结构专项在 Debug 和 Release 各通过 9 项。[M3C 验收记录](docs/tasks/complete_tasks/M3C_SCHEMA_AND_DATA_CONTRACTS.md)

复验加密存储时，预备 x64 MSVC 的 `cl.exe`、`nmake.exe`、`dumpbin.exe`、Windows SDK、Windows 原生 Perl、rustfmt、Clippy 和锁定的 Cargo 缓存。将 `OPENSSL_SRC_PERL` 指向原生 Perl 的绝对路径，将 `OPENSSL_RUST_USE_NASM` 设为 `0`，将 `ATLAS_TEST_SQLITE3` 指向独立普通 SQLite 的绝对路径。Windows 目标通过 `rusqlite` 构建 SQLCipher 和 OpenSSL，Release 程序使用 Windows 系统库及系统安装的 x64 Visual C++ 运行库。

断网后用普通测试账户在无个人数据、无既有 Atlas 目录的 Windows 11 x64 虚拟机中运行上面的 `verify-m3.ps1`。首次复建使用全新的 `CARGO_TARGET_DIR`。脚本在 Debug 和 Release 运行 M1、M2 和八个存储目标，复查两种 G01，并在独立目录运行本轮 Release 程序。退出 0 表示自动检查通过。隔离网络复测可加 `-PauseForMonitor`，在暂停时启动独立观察器。跨账户、进程、网络、分发的验收证据见任务索引。[任务进度与验收记录](docs/tasks/README.md)

每个数据库密钥由当前 Windows 用户的 DPAPI 保护。更换账户或电脑、重装 Windows、丢失密钥封装都可能导致历史无法解密。

[立项与文档索引](docs/initial_need/00_PROJECT_PROPOSAL.md) · [产品需求](docs/initial_need/01_PRODUCT_REQUIREMENTS.md) · [架构与运行方式](docs/initial_need/02_SYSTEM_ARCHITECTURE.md) · [虚拟机验收计划](docs/initial_need/07_ACCEPTANCE_CRITERIA.md)

M4 已实现双日志场次配对、加密归档、按生效修订计时和按当地日期分配。每款游戏和全局分别取可靠区间的并集，隐藏短场次仍保留原始记录与计入时长。档案保留端点依据。UTC 可靠但缺少全段当地日期依据的时长仍计入总量，同时单列未分配。M6 已接通托盘同步，M7 接通按需刷新和报告入口。

沿用上面的离线工具与空目标目录，在 Windows 11 x64 虚拟机内用普通账户断网运行 `& .\scripts\verify-m4.ps1`，检查 `$LASTEXITCODE`。第二轮在无外部路由的隔离网络运行 `& .\scripts\verify-m4.ps1 -PauseForMonitor`，暂停时启动独立观察器，并检查 `$LASTEXITCODE`。脚本在 Debug 和 Release 运行 M1–M3 及八个计时目标，三条 G01 精确回归独立计数。M4 已通过 Windows 11 x64 虚拟机验收。断网续跑、隔离监测和恢复验证均已完成。[M4 验收条件与记录](docs/tasks/complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md)

M5 将进程身份、可靠退出时点和 Windows 事件接入内部计时与恢复引擎。已归档场次的迟到证据可以形成建议，经明确确认后才更新生效版本。无法确定的终点保留待核对状态。继续复用 M4 的离线工具、锁定缓存、原生 Perl 和独立 SQLite。专用 Windows 11 x64 客体使用普通账户，构建目录放在仓库之外。

```powershell
& .\scripts\verify-m5.ps1
$LASTEXITCODE
& .\scripts\verify-m5.ps1 -PauseForMonitor
$LASTEXITCODE
```

脚本在 Debug 和 Release 执行 M1–M4 与八个恢复目标。三条 G01 和一条 R02 精确回归独立计数。R02 用合成双日志和固定时钟验证零新增观察恢复至 7260 秒，且游标保持。M5 共 74 项验收通过，覆盖五组客体现场演练、客体断网冷复建及隔离网络独立监测。[客体演练](docs/tasks/complete_tasks/M5H_WINDOWS_VM_SCENARIOS.md) [综合验收与 M6 交接](docs/tasks/complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md)

**M6 已归档，虚拟机验收结束。** 宿主 Debug 和 Release 各通过 371 项。73 项验收中 64 项通过、9 项阻塞。跨平台编译、账户与会话隔离、登录和外部启动策略、同步繁忙时的菜单操作及部分资源测量仍有证据缺口。

**M7 已归档，87 项通过、13 项阻塞。** Windows 客体普通模式复测 Debug 和 Release 各通过 397 项。正式断网、独立监测、第二台干净客体、部分桌面操作及回收仍缺证据。[回执核对与复测记录](docs/design/M7/VM_RESULTS.md) · [M8 接口交接](docs/tasks/complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md)

**M8 已归档，11 项通过、1 项阻塞。** M8D-01 仍需在 Windows 桌面验证正式 Release、托盘与默认浏览器。T30 独立网络监测另列阻塞。[验收记录](docs/tasks/complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md) · [离线客体交接](docs/design/M8/VM_HANDOFF.md)

</details>

使用 `PlaytimeAtlas.exe --tray` 启动常驻，继续支持版本查询和只读核验。托盘提供立即同步、暂停、继续补读和安全退出。暂停仅持续到本次继续或退出，继续会补读仍保留的两份日志。首次显式启动可在当前用户的专属数据根建立加密库。双击程序默认打开应用，也可以选择启动时询问或在后台运行。登录自启单独设置，默认关闭。单实例用本机命名管道确认，普通采集无需管理员权限。托盘「更多」可查看待确认场次或仅重建离线报告，暂停期间也能使用。

默认双击同步一次并打开本机页面。首次核对结束后或选择稍后时，在原标签继续浏览。启用「启动时让我选择」后可选择打开应用或仅查看已有的离线文件。已有托盘时由其处理，暂停中保持暂停。`--once` 静默同步并刷新，托盘暂停时返回 `SYNC_PAUSED`。`--report` 从已有库重建且不发现 Steam。托盘「管理记录」直达场次，`--dashboard` 保留显式编辑入口。成功退出 0，执行失败 1，参数错误 2。缺库或读库失败、写入者忙及浏览器启动失败分别提示 `REPORT_DATA_FAILED`、`WRITER_BUSY` 和 `BROWSER_FAILED`。

在「场次记录」展开一行，可按秒修改时间、选填原因。核对自动预览，必要时确认 UTC 偏移。可查看历史、撤销、处理建议、排除或恢复场次和游戏、修改别名。遇到冲突请重新读取并核对草稿。回复丢失先查询原请求或重新打开历史。记录已保存但报告更新失败时，解除文件占用后仅重建。

本机浏览、首次向导和编辑共用临时 IPv4 回环服务。向导的写入权限限于本次核对范围和本次批次撤销，独立 HTML 不连接该服务。一次性网址片段 60 秒内限一个标签兑换，页面立即清除片段，启动链路、浏览器历史或扩展仍可能看到它。请勿转发网址。授权和草稿仅存于页面内存，刷新后须重新进入。空闲 10 分钟到期，主动续期总计最长 60 分钟。可在当前标签点「结束本次浏览」，也可通过托盘「结束全部编辑」关闭所有本机会话。直接关浏览器可能延迟到超时回收。离线 HTML 始终只读。

直接打开 `%LOCALAPPDATA%\SteamPlaytimeAtlas\Dashboard.html` 可查看概览、活动日历、场次与只读修订史，并调整外观。无来源也可生成标为来源不可用的快照。请查看页尾截止时间和覆盖说明。仅重建缺少本轮存活证据时显示待核对，缺少连续当地日期依据的时长单列未分配。报告发布失败时旧页可能滞后，解除占用后用 `--report` 重建。浏览器启动失败可手动打开文件。

M11 使用[本机候选检查](scripts/m11-release.cjs)和[构建手册](docs/design/M11/RELEASE.md)。离线壁纸和材质按浏览器与报告位置保存，本机浏览与显式编辑共用本机库中的偏好。设置里可仅本页试用、清除图片或切换语言。旧 HTML 副本不会自动获得这些更改。

M7、M8 的历史验证流程见[离线验收引导](docs/design/M7/VM_HANDOFF.md)和[编辑验收手册](docs/design/M8/VALIDATION.md)。

**报告包含明文私人历史。** 离线复制件不会随原库更新。刷新原始 HTML 文件可读取最新快照，本机浏览页刷新后需重新启动应用进入。请勿公开或提交报告、日志、库和密钥。[任务状态](docs/tasks/README.md) · [Windows 实测与 M7 交接](docs/tasks/complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md)

## Project status and license

This independent project is unaffiliated with Valve. The project is licensed under the [MIT License](LICENSE). Third-party components retain their own licenses.

本项目独立开发，与 Valve 无隶属关系。项目代码采用 [MIT 许可证](LICENSE)，第三方组件保留各自的许可证。
