# M11 · v1.1.1 回归与发布手册

v1.1.1 已于 2026-12-26 发布。[发布回执](PUBLISHED.md)列出发行提交、下载地址、摘要和未登录回下载结果。下文保留本版构建与发布流程。

从公开版 v1.0.0 直接升级到 v1.1.1。跳过 v1.1.0 的标签、草稿与正式发布。保留内部候选库兼容测试和 M10G 原归档。第 1.2 节记录本次人工审核包的特殊流程，第 4 节说明正式发布及核验。旧版驱动锁定历史版本，只用于参考。

## 1　M11H 交付准备

- 根包 Cargo.toml、Cargo.lock、程序版本、报告及本轮工具统一为 1.1.1。新增 `scripts/m11-release.cjs` 的 check、test、record、build、audit 和 `scripts/package-m11.ps1` 的参数及负例。拒绝版本错误、路径冲突、目标缺失、旧 EXE、旧指南、空结果或测试被过滤。审核模式可以在无真实资产时运行合成负例。
- `docs/design/M11/QUICKSTART.md` 用简中、繁中、英文、日文写明首次导入、双击直达概览、可选 Win32 选择框的开关和只读范围、点开场次修改、帮助与撤销、关闭或超时退出、托盘、如何备份和恢复。区分主动双击应用的临时本机浏览和只读文件，说明浏览时按需进程的存续、无持续采集以及离线 HTML 含可读的游玩历史。`RELEASE_NOTES.md` 中英双语，以公开的 v1.0.0 为比较起点，汇总 M10、M11，写清兼容性、已知限制和本轮真实覆盖。先核实证据再写数字。
- 升级前退出所有实例，备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas`。保留配套 playtime.db 和 playtime.key。核对实际目录与 DPAPI 当前 Windows 用户限制。仅用合成副本测 v1 库升级、内部 v2 库重开、升级中断恢复及旧 HTML 独立浏览。不许拿旧程序直接打开已迁移库试回退。
- 比对工作树与完整输入，在 `CANDIDATE_INPUTS.sha256` 固定仓库相对路径、SHA-256 和清单生成规则。涵盖 Cargo 清单和锁、.cargo、编译入口、源码及所有嵌入文件、测试、脚本、引用的夹具、许可证和随包说明。包含尚未跟踪但实际参与的文件，拒绝额外输入和路径歧义。归档动作、执行记录、签收清单自身和纯进度文档单列，不形成自引用。记录工具版本、配置及构建参数，敏感路径脱敏。
- 验收脚本要绑定输入指纹及候选 EXE 哈希。校验编译前后、采样前后和打包前后输入。功能、嵌入资源、构建配置、依赖、实际测试链改变需在同版重跑 I。仅发布说明修订可单列差异复审，随包变更重新打包、核验和解包冒烟。不得回写旧测试的结果。

### 1.1　旧断言和新入口的对应关系

驱动枚举全部测试目标和实际用例名，再检查每个结果和专项回执。以下为索引，无实测成绩。测试名省略模块限定前缀。

| 路径 | 主要检查 | M11 入口与保留的断言 |
| --- | --- | --- |
| S1、S2 | m10b_original_endpoints_and_exceptions、m10b_live_review | 资格、微秒、例外、建议与拒写，普通提交用自动预览 |
| S3、S4 | m10c_selection、m10c_chunks、m10c_scale | 明确进入批量，加载替代固定六行翻页。保留范围、跨日、隐藏项和 2048／1024 真实提交与撤销 |
| S5、S6 | m10c_failure_stale_and_undo、m10c_independent_edits_and_conflicts、m8d_02_03_browser | 原子写、失败注入、重放、回执、并发、撤销和锁报告重建 |
| S7 | tests/support/upgrade.rs、m11f_migration_preserves_v1_and_v2_settings_and_interruptions | v1 升级、v2 重开、设置、旧副本、异常中断与重试 |
| S8、S14 | m10e_authority、tests/support/m11_authority.rs、m10e_tray_paused | 受限导入换授为浏览，原票失效。覆盖单场、整批、暂停、过期与拒绝 |
| S9 | m10d_calendar_choices、m10d_calendar_projections、m10_calendar_visibility | 13 组实际结果比独立答案，另测日期不足、D2 双日和夏令时 |
| S10、S13 | tests/support/m10_startup.rs | 首次、稍后、部分、重开、并发、故障和不生成报告。正常结束后同页浏览，取消多余的完成点击 |
| S11、S17 | m10e_languages、m10e_first_foreground、tests/report/{browser,state}.cjs | 四语各测离线、完整编辑、引导、本机浏览，保留导航位置、缩放和窄屏 |
| S12 | test、record、build、audit、smoke 与 K 回下载 | 同版资源与独立构建，逐资产核对，正式发布与本地包装分开 |
| S15、S16 | m10e_wallpaper、m11f_preferences、tests/report/wall.cjs | 壁纸、材质、重启与清除，离线与库隔离 |
| P1～P4 | m11b_welcome、m11b_large、m11a_processed_v01_opens_once_and_cancels_without_revisions、browser.cjs | 默认单次、导入、补填、返回与帮助，保留数据库对照 |
| P5～P7 | m11g_standalone_process_reclaims_last_tab、m11_smoke::isolated_product、m11a_03_idle_and_absolute_clock | 只读、两标签、丢包、超时和按需成品进程。无头浏览器与产品资源分记 |
| P8 | m11g_dialog_layout_and_keys、m11g_unshown_menu_order_and_dispatch、tests/support/m11_entry.rs | Win32 结构与键位、按偏好派发、只读与取消。原生窗口人工操作单列 |

### 1.2　发布前增量 M11J1

[批量确认决议](BATCH_CONFIRMATION.md) 优先。旧 I、J 卡和原 220 项清单仅用于历史对照。新批次执行以下步骤，保留新旧两套回执。任务卡、归档记录和独立交接文档不参与编译。

1. 先实测五项界面修正、日常与首次流程。运行 `m10::m11j1_concurrent` 和 `m10_startup::m11_batch` 下五个用例，保留 S3、S4、四语、权限和故障对照。边界覆盖 191、192、193、1,024、2,048、10,000 和 10,001 场。筛选内全选只选当前有权确认的估算，详情自动计算净增，每批单独保存和撤销。
2. 在 Windows 本机按第 2 节完整执行 check、test、record。验证本次 224 项输入、59 个必需用例和两个专项组。新候选产生独立的 `m11-j1-test.json`、`m11-j1-record.json`、`m11-j1-inputs.sha256`。
3. 本次不提交源码。在同一候选环境执行 `node scripts/m11-release.cjs freeze-j1`。仅允许基准 28da88d、空暂存区以及审查内的变更和新增项。逐项对照原清单及本次实测清单，向仓库外独立目录复制原始字节，输出 `CANDIDATE_INPUTS_J1.sha256`。任何清单或输入漂移都应停止并核查。
4. 按第 3 节切换到从未存在的外部目标，将本次构建命令换成 `node scripts/m11-release.cjs build-j1`。编译器从封存副本读取，保留路径裁剪和全部正式检查。继续执行 notices、封包、audit 和 smoke，以解包 EXE 复测新增入口、确认、撤销和离线副本。见[新候选](CANDIDATE_J1.md)及[新构建](BUILD_J1.md)。
5. J1 在交付本地包后停止，等待人工审核。维护者审核通过并授权后才执行 M11K。先在原基准、空暂存区执行 audit，再将实际发行提交的每项输入与封存副本和清单比对，并重新核对两份资产、标签和草稿。原基准提交不含 J1。常规 build 仍要求已提交的发行来源。

## 2　M11I 本机无虚拟机回归

用 Windows 11 x64 普通用户的 x64 Developer PowerShell，Rust stable `x86_64-pc-windows-msvc`、MSVC、cl、nmake、dumpbin、Windows SDK、原生 Perl、Node、Playwright 和无头 Edge。沿用 [M9 环境准备](../M9/RUNBOOK.md) 第 1～3 节的环境、路径裁剪和采样方法。改用外部短路径和本轮驱动。保持 .cargo/config.toml 与默认特性，锁定依赖离线构建 vendored SQLCipher 与 OpenSSL。预先配置 OPENSSL_SRC_PERL、OPENSSL_RUST_USE_NASM=0、ATLAS_TEST_SQLITE3 独立普通 CLI，必要时从仓库外设置 NODE_PATH。确认 Rust 路径映射及本轮目标的 MSVC /d1trimfile 生效。

隔离测试子进程的 TEMP、LOCALAPPDATA、应用数据根、合成 Steam、浏览器资料与输出目录，禁止改动个人资料和系统登记。验证根路径后启动。只执行 [验证方案](VALIDATION.md) 范围内的本机任务，不调用 VM、真实桌面或全局 ignored。保留原来的真实桌面、系统级独立网络和长时间测试限制。

```powershell
function Invoke-AtlasM11Step([string]$Mode) {
    & node.exe .\scripts\m11-release.cjs $Mode
    if ($LASTEXITCODE -ne 0) { throw "M11 failed in $Mode" }
}
Invoke-AtlasM11Step check
Invoke-AtlasM11Step test
Invoke-AtlasM11Step record
```

驱动对每条子命令检查退出码、实际命中、失败和忽略。test 至少包括以下操作，并补跑未被 Cargo 覆盖的前端、四语、合成数值、真实投影、托盘与验收专项。保留两套独立答案与产品结果的区别。

```text
cargo fmt --all --check
cargo clippy --locked --offline --release --all-targets -- -D warnings
cargo test --locked --offline --release --all-targets -- --test-threads=2 --format pretty
```

常规全目标中仅允许原 desktop::m8d_01_desktop 与 m9_resources::record 按预期忽略。record 单独命中一次资源用例，参数如下。

```text
cargo test --locked --offline --release --test resident_product -- --ignored --exact m9_resources::record --nocapture --test-threads=1
```

采用 test 的同一候选 EXE。预热 15 秒，约 60 秒窗口，每 5 秒采点，记录真实样本数、核数归一化 CPU、平均及峰值私有工作集、峰值私有提交、写入、句柄、线程、退出。另记 EXE 与 HTML 字节、报告重建、首次引导分段耗时与撤权、S4 和 2048 场批量、筛选滚动与背景切换开销。补测 P1～P8 和四语 16 路。浏览器、临时本机浏览、编辑和常驻进程分别报告，给出环境和与旧版可比性。异常调查后复测。在 CANDIDATE.md 记录各项实测、修复历史和未测项。I 通过后才开始 J。

## 3　M11J 干净重编译与封包

1. 核对待发行来源、Git 差异、输入清单和锁定工具链。选择仓库外从未存在的 CARGO_TARGET_DIR，CARGO_INCREMENTAL=0，更新路径裁剪参数。保留锁定依赖源码，拒绝旧构建目录、编译缓存包装器和测试 EXE。执行 `Invoke-AtlasM11Step build`，内部运行 `cargo build --locked --offline --release --bin PlaytimeAtlas`。记录起止、构建来源和原生依赖本轮编译证明。
2. 核验版本输出 `PlaytimeAtlas 1.1.1`、x64、dumpbin 导入表及链接、隐私、UTF-8 与 UTF-16LE 私人路径、PDB 和体积。依据实际链接依赖和分发条款核对 LICENSE 及 THIRD-PARTY-NOTICES.txt，不接受占位声明。记录正式 EXE 的 SHA-256，核对与测试版差异原因，不假设两次构建必然逐字节相同。
3. 将 I 的目标路径保留为 `ATLAS_M11_TEST_DIR`，build 前切换 `CARGO_TARGET_DIR` 和 CL 中对应的精确路径，保持同一个映射父目录与 Rust 参数。使用 `node scripts/m11-release.cjs notices $noticePath` 从锁定包和同版 Rust 发行许可生成声明，逐项审核。若工具链缺少版权文件，`ATLAS_M11_RUST_SYSROOT` 可指向同版且通过二进制比对的完整工具链。以下三个变量分别来自已核验的正式 EXE 摘要、已审核声明文件与全新外部输出路径。打包器从本轮目标和指定来源取文件，不扫描目录猜测最新版。

```powershell
& .\scripts\package-m11.ps1 -ExpectedExeSha $releaseSha -NoticeFile $noticePath -OutDir $outDir
if ($LASTEXITCODE -ne 0) { throw 'M11 packaging failed' }
Invoke-AtlasM11Step audit
Invoke-AtlasM11Step smoke
```

`SteamPlaytimeAtlas-v1.1.1-windows-x64.zip` 根目录严格四项，PlaytimeAtlas.exe、LICENSE、THIRD-PARTY-NOTICES.txt、QUICKSTART.md。拒绝绝对路径、重复或嵌套条目和额外文件。外置 `SHA256SUMS.txt` 仅一行，由小写 64 位 ZIP 摘要、两个空格和 ZIP 文件名组成。全新目录解包，逐文件与审核来源对照，核实程序版本并按 J 卡运行隔离冒烟，从成品实际验证双击至原处修改、关页回收及独立文件不连接。核对设置存储与启动选择派发，保留原生窗口人工交互未测说明。任何偏差都不上传。在 BUILD.md 记录正式产物、命令、工具链、清单和实测。

### 3.1　用正式程序做隔离前台验收

运行 `node scripts/m11-release.cjs smoke`。驱动先复核成品及候选指纹，用 `tests/support/m11_smoke.rs` 锁住解包 EXE，再以无参数子进程启动它。受信任的父进程负责本机浏览器派发，采用以下仅对子进程生效的约定，禁止写入用户环境。

- 在专用临时目录内建立全新的 `ATLAS_ISOLATED_ROOT`，将 `LOCALAPPDATA` 设为它的直接子目录 `LocalAppData`。将 `ATLAS_ISOLATED_STEAM` 设为同级的另一独立目录，放入合成来源。全部使用本地绝对路径。程序固定目录和父级句柄、核对文件身份、拒绝重解析路径，禁止回退到日常 Steam 发现，也不跟随其他库目录。
- 设 `ATLAS_ISOLATED_PIPE=stdin`，把父进程创建的专用匿名管道写端作为子进程的标准输入句柄。仅经此管道投递一次 UTF-8 本机启动地址，换行结束。父进程直接把它交给隔离的浏览器，禁止在命令行、终端、日志、截图、文件或其他通道中保存地址。标准输出、标准错误均不携带地址。
- 任一隔离变量存在即要求完整配置。仅支持默认的「直接打开应用」偏好，缺少必要条件、已占用、启动失败时中止，不启动真实桌面、托盘或其他浏览器，也不读写登录登记或打开系统文件夹。查询帮助和版本仍独立。核验、仅重建由驱动另启进程，指定相同独立数据根，不传上述三项。
- 校验、采集、时钟、单写入者、数据库、临时回环服务、单次兑换、授权范围、超时和确认保存沿用正式实现。原生选择框视觉效果和桌面接管仍需另行实测。该入口只用于受信任的本机调用，独立目录不得放入日常库、其他用户文件或真实日志。

## 4　M11K GitHub 正式版

1. 按任务索引页尾和维护者已给授权执行，缺少发布授权时只做本地与只读工作。核实账号、远端 `for-nobody/steam-playtime-atlas`、目标分支、当前工作流、合并后提交和 J 输入清单。查询本地及远端标签、草稿与正式版，失败不推断为不存在。同名内容不一致停下核对，不强推、不移动标签、不改旧版。
2. 获准后只推核准的来源与 `v1.1.1` 注释标签，远端解引用核对实际提交。核查自动化会否重复触发发布。创建或续验正确草稿，标题 `Steam Playtime Atlas 1.1.1`。附审核后的双语说明与两份自有资产，平台自动源码归档另计。重新下载草稿的 ZIP 和摘要，逐字节核验。
3. 核验成功后发布稳定版，非预发布并设为 Latest。未登录访问公开链接，核实仓库、版本、提交和 Latest，重新下载两文件，核实摘要、解包和 EXE。公开后遇故障记录为已公开待核验，恢复查询与核验，禁止重发或移签。
4. 确认公开后更新首页及 PUBLISHED.md，登记真实链接、提交、校验、升级说明、实测、限制及时间。事后文档提交不移动已发标签。核对 M10G 仍为 DEFERRED、v1.0.0 完好，回填索引并归档 K。
