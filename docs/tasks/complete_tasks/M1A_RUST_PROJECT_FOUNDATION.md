# M1A · Rust 工程与仓库边界

**状态** DONE　·　**前置** M0 已冻结　·　**里程碑** M1 工程基础

先读 `docs/tasks/README.md`，按其中的隐私、回填和归档规则执行。以下路径均相对仓库根目录。

**必读基线**　`docs/initial_need/` 下的 `00_PROJECT_PROPOSAL.md`（实施顺序、仓库边界）、`01_PRODUCT_REQUIREMENTS.md`（PR-08、PR-09）、`02_SYSTEM_ARCHITECTURE.md`（运行约定、本地文件生命周期）、`07_ACCEPTANCE_CRITERIA.md`（环境与记录）。

## 目标与边界

让普通用户能从仓库根构建 `PlaytimeAtlas.exe`，查询版本并正常退出。建立后续模式和夹具可复用的测试入口。此卡不读取 Steam、不初始化数据目录、不接入数据库或托盘，也不改变许可证与 Git 对象格式。

## 实施清单

- [x] **先保护工作树。** 核对现有文件再建 `.gitignore`。覆盖 `target/`、本地构建与打包输出、私有运行目录、真实来源日志及两代日志文件名、数据库及其事务文件、密钥、报告与暂存文件、转储和本地跟踪记录。合成模板留在可审查的源码中。不得用全局忽略 `*.md`、`*.txt` 或 `*.lock` 掩盖项目文件。
- [x] **建立最小 Cargo 应用。** 在现有仓库根增加 `Cargo.toml`、`Cargo.lock`、`src/main.rs`、`src/lib.rs` 和测试。默认包名 `steam-playtime-atlas`，显式指定二进制目标 `PlaytimeAtlas`。采用可在 Windows x64 使用的稳定 Rust，记录实际工具链、edition 和选择理由。无需重复初始化 Git、生成嵌套仓库或引入多包工作区。
- [x] **划清入口边界。** 主程序只取得参数、调用可测函数、写出受控结果并返回退出码。库函数独立产生版本与结果，不能在库中直接终止进程。加入至少一个真正断言行为的单元测试及 `tests/cli.rs` 中的进程测试，后者直接启动 Cargo 构建的目标。
- [x] **版本只有一个来源。** 版本取自 Cargo 包元数据。单独 `--version` 返回 `0`，重定向标准输出得到且仅得到一行 `PlaytimeAtlas <包版本>`，标准错误为空。不得追加本机路径、用户名、构建机或时间。其他输入在本卡暂时安全退出，不能报告完成同步。完整分派在 M1B。
- [x] **保证可复建。** 为应用生成并保留锁文件。记录首次准备工具及依赖、后续锁定构建、运行测试和定位产物的步骤。新增依赖在回填写明用途，避免预装后续阶段的运行库。若修改仓库首页，仅补充已证实的构建说明，保留 M0 索引和隐私提示。
- [x] **执行下方检查。** 先在不含个人数据的 Windows 11 x64 测试环境验证。记录命令、测试数量和可执行文件位置，复查新增与已暂存内容。

## 验证方法

以下命令在仓库根执行。已有锁文件时核对差异，不为消除错误随意重新生成。首次生成锁文件属于准备步骤。

```powershell
rustc -Vv
cargo -V
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release --bin PlaytimeAtlas
```

对忽略规则做双向测试。下面仅传入路径字符串，无需创建敏感文件。逐项执行 `git check-ignore -v --no-index -- <相对路径>`，分别记录规则命中与退出码。退出码 `0` 应有预期规则，`1` 应为未忽略，其他退出码须排查。已跟踪文件另用 `git ls-files` 核查，忽略规则不会使它们自动退出版本控制。

| 预期 | 最小探针组 |
| --- | --- |
| 应忽略 | `target/debug/PlaytimeAtlas.exe`、`private/logs/gameprocess_log.txt`、`logs/gameprocess_log.previous.txt`、`logs/gameprocess_log.txt`、`playtime.db`、`playtime.db-journal`、`playtime.db-wal`、`playtime.db-shm`、`playtime.key`、`Dashboard.html`、`Dashboard.html.tmp`、`local.dmp`、`capture.etl` |
| 应保留 | `Cargo.toml`、`Cargo.lock`、`src/main.rs`、`src/lib.rs`、`tests/cli.rs`、`tests/support/fixtures.rs`、`docs/tasks/README.md`、`docs/tasks/complete_tasks/M1A_RUST_PROJECT_FOUNDATION.md` |

进程测试使用仓库外新建的本地临时工作目录，子进程单独设置空的合成 `LOCALAPPDATA`，启动前后比较目录。执行 exe 时显式等待进程结束并捕获退出码、stdout 和 stderr，不能以启动器返回值替代。记录路径时保留仓库相对部分或使用 `<临时根>`。

## 验证矩阵

每项执行后填写实际值、批次号和状态。多组输入有一组不符即为失败。首次结果若被复测替代，保存在下方复测记录中。

| ID | 方式与输入 | 通过条件 | 实际值或证据摘要 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M1A-01 | “应忽略”探针及已跟踪清单检查 | 所有应忽略项逐项命中，已跟踪内容中无私有产物。记录命中数和异常数 | 13/13 返回 0 并命中本仓库规则。已跟踪 9 份文档，私有产物 0，异常 0 | M1A-R01 | PASS |
| M1A-02 | “应保留”探针及新增文件检查 | 所有应保留项均可纳入版本控制，锁文件和任务卡可见，未修改既有仓库身份及许可 | 8/8 各返回 1，均无忽略规则命中。新源码、锁文件及原卡在工作树可见；仓库身份与许可无变更 | M1A-R01 | PASS |
| M1A-03 | 执行格式、检查与 Clippy 命令 | 三条命令均返回 0，未全局关闭诊断，记录工具链和构建目标 | 客体按本卡命令执行，退出码依次为 0、0、0。Rust/Cargo 1.100.1，x64 MSVC，Clippy 将警告视为错误 | M1A-R03 | PASS |
| M1A-04 | 执行 `cargo test --locked` | 单元与实际子进程测试均至少执行 1 项，全通过，分别记录通过、失败、忽略数 | 客体退出 0。库单测 2/0/0，CLI 子进程测试 1/0/0（通过/失败/忽略），二进制单测及文档测试均为 0 项 | M1A-R03 | PASS |
| M1A-05 | Windows x64 锁定构建后再构建一次 | 两次成功，产物名正确，锁文件内容不漂移，记录 Release 产物相对路径与字节数 | 客体两次构建退出码 0/0，验证包内 `work/target/release/PlaytimeAtlas.exe` 各 130560 字节。每次构建后锁文件摘要均等于构建前值 | M1A-R03 | PASS |
| M1A-06 | 普通用户从空目录运行 Release `--version` 两次 | 两次退出 0，版本匹配，stdout 各一行，stderr 为空，工作目录与合成用户目录无新增业务文件，进程均已退出 | 客体非提升会话，Release CLI 测试通过 1、失败 0、忽略 0。两次等待子进程退出，退出码 0/0。每次 stdout 精确匹配 `PlaytimeAtlas 0.1.0` 加 LF，stderr 均为空，各轮前后工作目录与合成用户目录均为空 | M1A-R03 | PASS |

## Codex 回填区

领取基线为 `84e3cef`。开工时 `docs/tasks/` 中的索引、五张活动卡及归档占位文件已存在且未跟踪，已跟踪文件和暂存区无差异。M1A 原卡仅一份。

| 批次 | 时间与偏移 | 提交及未提交变更 | 环境、工具与配置 | 命令或操作及退出结果 |
| --- | --- | --- | --- | --- |
| M1A-R01 | 2026-12-20 17:03–17:08 +10:00 | `84e3cef` 加未提交的忽略规则、Cargo 工程、源码、测试和任务卡 | Windows 11 x64 宿主 26300.10251，普通权限，22 逻辑处理器，UTC+10，PowerShell 5.1，稳定 Rust/Cargo 1.100.1，rustfmt 1.11.0、Clippy 0.1.100，目标 `x86_64-pc-windows-msvc` | Git 双向探针及跟踪清单逐项核对。以下为宿主构建和隔离子进程预验数据，客体结果另记。 |
| M1A-R02 | 2026-12-20 17:13 +10:00 | 同 R01 的 Cargo 清单、锁文件、两份源码及 CLI 测试 | 同 R01 宿主；离线包使用 MSVC 14.52、Windows SDK 10.0.26100.0 的链接库和随 Rust 分发的 `rust-lld` | 临时客体验证入口预跑通过，详见下方复测记录。 |
| M1A-R03 | 2026-12-20 17:15:25 +10:00 | `84e3cef` 加与工作树逐项匹配的五个候选文件（SHA-256，5/5） | 用户指定的 VMware Windows 11 x64 测试客体，构建 26300.9974，普通非提升会话。客体报告 4 个逻辑处理器、约 8 GiB 内存，UTC+10。工具链和链接器同 R02，Debug 与 Release；数据库未接入 | 用户在已登录的客体内启动离线验证包。依序执行本卡格式/检查/Clippy、锁定测试、两次锁定 Release 构建，再运行 `cargo test --locked --release --test cli`。已核对客体回传摘要、权限标志、五项指纹及矩阵断言。 |

**R01 忽略探针。** 按上方最小探针组的顺序，应忽略项各自的退出码均为 0，命中规则依次为 `/target/`、`/private/`、`logs/`、`logs/`、`*.db`、`*.db-journal`、`*.db-wal`、`*.db-shm`、`*.key`、`Dashboard.html`、`Dashboard.html.tmp`、`*.dmp`、`*.etl`。应保留组八条路径的退出码各为 1，均无输出。另检两代日志独立文件名、构建、打包、私有运行目录、产品数据目录、`.mdmp`、`.pml` 共八个补充探针，全部命中预期规则。

**R01 宿主预验。** `fmt`、`check`、`clippy -D warnings` 均退出 0。`cargo test --locked` 退出 0，库单测通过 2、失败 0、忽略 0，真实 CLI 进程测试通过 1、失败 0、忽略 0，二进制单测和文档测试均为 0 项。两次锁定 Release 构建均退出 0，`target/release/PlaytimeAtlas.exe` 两次均为 131072 字节，PE 机器类型为 x64，两次构建后锁文件摘要均与构建前一致。普通权限父进程从仓库外的空工作目录两次运行 Release 版本查询，分别等待实际进程退出。退出码 0/0，stdout 每次恰为 `PlaytimeAtlas 0.1.0` 加一个 LF，stderr 均为空。每轮前后工作目录和独立合成 `LOCALAPPDATA` 均为空。

| 用例 | 原批次与实测偏差 | 修复或解除条件 | 复测批次与结果 |
| --- | --- | --- | --- |
| 客体复测包预检（独立于产品矩阵） | 首次尝试在受限宿主沙箱内启动临时工具包的链接器被拒绝 | 用同一稳定版 Rust 和 Windows SDK 标准库，在普通 Windows 会话显式使用随 Rust 分发的 `rust-lld`。工具与输入均限本轮本地测试包 | M1A-R02，2026-12-20 17:13 +10:00，基线及源码同 R01。宿主预跑通过，格式、编译检查及 Clippy 各 0，库测试通过 2、CLI 通过 1，均无失败或忽略；两次锁定 Release 构建各 130560 字节，Release CLI 回归通过 1，实际查询两次。链接器不同，故与 R01 分别记录。 |

- 改动文件　`.gitignore`、`Cargo.toml`、`Cargo.lock`、`src/lib.rs`、`src/main.rs`、`tests/cli.rs`、`README.md`、本卡和 `docs/tasks/README.md`。
- 工程选择　单包、二进制目标 `PlaytimeAtlas`、Rust 2024 edition。使用经实测可构建的稳定工具链和标准库，运行与测试均无第三方 crate。M1A 的非版本输入统一返回 3，完整参数分派留给 M1B。
- 首次准备及复建　准备稳定版 Rust 的 Windows x64 MSVC 工具链、rustfmt、Clippy、MSVC C++ 构建工具和 Windows SDK。首次已运行 `cargo generate-lockfile --offline` 生成锁文件。后续从仓库根使用本卡验证命令和原锁文件，构建与测试可离线执行。
- 用例合计　PASS 6 / FAIL 0 / BLOCKED 0 / NOT_RUN 0。
- 隐私与工作树检查　新增源码、锁文件及任务回填已审阅。只用合成输入，未读取 Steam、初始化业务数据或加入运行库。临时验证包在仓库外，包内项目文件仅 5 项（清单、锁文件、两份源码及 CLI 测试），与工作树逐项核对摘要一致。`git diff --check` 和暂存差异检查通过，暂存区为空。
- 遗留问题与范围　M1A 无阻塞或未测项。当前可执行功能为独立版本查询。模式分派、采集、数据库、托盘和报告仍由后续任务交付。
- M1B 交接入口　`cargo build --locked --release --bin PlaytimeAtlas` 生成 `target/release/PlaytimeAtlas.exe`。`src/main.rs` 接收原生参数，调用 `src/lib.rs` 的 `version_line`，由入口负责输出与退出。`cargo test --locked --lib` 与 `cargo test --locked --test cli` 可分别回归纯函数及实际子进程。前置验收结论以本卡最终状态为准。
- 执行者与归档　Codex 实施并复核，用户在指定客体启动 R03。2026-12-20 17:17 +10:00，`docs/tasks/complete_tasks/M1A_RUST_PROJECT_FOUNDATION.md`。
