# M5C · Windows 事件只读查询

**状态** DONE　·　**前置** M5B 已归档　·　**里程碑** M5 异常恢复

**必读**　`docs/tasks/README.md`、前置卡交接和 03 的 COL-03、04 的 DB-01、05 的 REC-04、M5A 的 R01、R03、R08、R12 以及 M5B 的身份约束。编号文档位于 `docs/initial_need/`。

## 范围与准入

实现只读本机 Windows Event Log 提供者和同接口的合成输入。只有启动/结束缺失、非零退出等异常线索、系统运行边界待核对，或显式重新分析请求才允许查询。健康完整场次的普通同步须能证明查询次数为 0。正常边界的崩溃回归用已知异常线索或显式重查触发。

## 实施清单

- [x] 查询计划固定本机 Application 或 System 通道、允许的提供程序与 ID、有限 UTC 窗口及用途。区分目标运行窗口和下一次启动窗口。限定页大小、总条数、单条字节数、总等待、取消及重试，写明具体默认值和超限时的证据缺口。禁止把任意来源文本拼进查询条件或开启远程会话。
- [x] 使用 `EvtQuery`、`EvtNext`、`EvtRender` 或等效受支持接口。在创建线程使用查询句柄，分批读取，区分正常枚举结束、超时、无权限、通道缺失、截断、记录失效和字段损坏。`EvtClose` 释放查询、渲染上下文及每个事件句柄，早退时也覆盖整批。
- [x] 按通道、提供程序、事件号、版本和字段类型解析，仅提取需要的结构化值。不匹配本地化消息文本。区分事件写入进程与故障应用实例，不把 System/Execution 的记录者 PID 当作故障进程。路径若用于核对只在内存短暂处理。
- [x] 核对实例创建时间、应用关联、事件窗口和启动边界。仅时间相近、同名、同 PID、单个 1001 均不能确认崩溃。1000 缺少足够关联字段时降低可信度。启动器故障不得替代整场终点。
- [x] 将 41 的记录时间与上次事故分开，把 6008 的正文时间与事件生成时刻分开。字段不可靠、区域格式不明确或本地时间重复时，不从文本猜 UTC。同一事件多次读取、不同提供者描述同一事故、错启动周期和系统时钟回退分别测试。
- [x] 合成夹具用最小结构化字段和受控标记，另覆盖字段解码层。客体原生查询至少读取一条可独立核对的目标记录，例如当前启动的 Kernel-General 12。用独立只读工具仅比较分类和计数，不能以空查询成功替代正对照。M5H 另测真实故障。
- [x] 无权时降级，禁止改变审计、WER、通道、日志保留策略或清空事件。不得保留事件 XML、完整消息、用户、路径、转储、原生错误正文或可还原事件的记录集合。对返回对象、错误及调试格式检查隐私标记。

## 证据用途

| 通道 | 提供程序与编号 | 可支持的结论 | 禁止推出的结论 |
| --- | --- | --- | --- |
| Application | Application Error 1000 | 身份匹配时确认该进程崩溃 | 全部进程均退出或事件写入时间是精确终点 |
| Application | Windows Error Reporting 1001 | 故障报告的辅助线索 | 单独证明应用崩溃或准确结束 |
| System | Microsoft-Windows-Kernel-Power 41、EventLog 6008 | 前一运行周期可能意外中断 | 具体断电原因、游戏持续到关机或下次开机 |
| System | User32 1074、Microsoft-Windows-Kernel-General 13 | 请求关机及系统关闭过程 | 游戏正常退出或其退出时刻 |
| System | Microsoft-Windows-Kernel-General 12 等可验证启动线索 | 协助区分系统运行周期 | 仅凭单条记录断定旧游戏结束原因 |

参考 [事件查询](https://learn.microsoft.com/en-us/windows/win32/api/winevt/nf-winevt-evtquery)、[枚举结果](https://learn.microsoft.com/en-us/windows/win32/api/winevt/nf-winevt-evtnext)、[应用故障](https://learn.microsoft.com/en-us/troubleshoot/windows-server/performance/troubleshoot-application-service-crashing-behavior)、[事件 41](https://learn.microsoft.com/en-us/troubleshoot/windows-client/performance/event-id-41-restart)、[系统重启事件](https://learn.microsoft.com/en-us/troubleshoot/windows-server/performance/troubleshoot-unexpected-reboots-system-event-logs)。只在开发时查阅。

## 客体正负对照

在断网的专用 Windows 11 x64 客体，以普通账户打开已配置 M4I 离线 Rust、MSVC 和原生依赖的 PowerShell。从同一候选仓库根执行。先由系统工具独立选择一条本机 System、Kernel-General 12，再由 Rust API 在包含和排除该时刻的两个窗口核对。只回传 `M5C-07` 摘要、测试计数和退出码。事件 ID 以外的原生字段保留在客体内。

```powershell
$boot = Get-WinEvent -FilterHashtable @{
    LogName = 'System'
    ProviderName = 'Microsoft-Windows-Kernel-General'
    Id = 12
} -MaxEvents 1 -ErrorAction Stop
$env:ATLAS_TEST_RECOVERY_BOOT_NUMBER = [string]$boot.RecordId
$env:ATLAS_TEST_RECOVERY_BOOT_TICKS = [string]$boot.TimeCreated.ToUniversalTime().ToFileTimeUtc()
try {
    cargo test --locked --offline --release --test recovery_events m5c_07_native_boot_probe -- --exact --show-output
    $LASTEXITCODE
} finally {
    Remove-Item Env:ATLAS_TEST_RECOVERY_BOOT_NUMBER,Env:ATLAS_TEST_RECOVERY_BOOT_TICKS -ErrorAction SilentlyContinue
}
```

通过摘要应为 `M5C-07 native System/Kernel-General 12 independent=1 positive=1 negative=0 malformed=0 handles=0`，精确筛选应为一项通过。若系统工具缺少正对照，保留实际错误类别和退出状态。默认共同回归和专项不会要求客体参考字段，只有带独立参考的这一轮可回填 M5C-07。

## 验证矩阵

从仓库根执行入口中的 M5 共同检查，再运行新增的 `tests/recovery_events.rs`。逐行写入测试名、输入分支及实测值。零匹配、跳过或替身结果不能代替实测。

```powershell
cargo test --locked --offline --test recovery_events
cargo test --locked --offline --release --test recovery_events
```

| ID | 方式与输入 | 通过条件 | 实际值或证据摘要 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M5C-01 | 健康场次、需补证场次、显式重新分析 | 健康普通路径查询 0，其他仅查授权通道和限定窗口，重复查询有界 | m5c_01，健康、进程异常、启动边界、场次不完整、显式重查分别查询 0、1、2、3、3 次，按条件选择固定通道。非法范围被拒。 | R02 | PASS |
| M5C-02 | 1000 分别匹配主程序、启动器、同名新实例和写入者 PID | 仅可靠匹配的进程可判崩溃，其他证据不误伤主进程或整场 | m5c_02，主实例与启动器分别关联自身。同 PID 的新建实例、无故障 PID 字段均不关联。只有主实例可确认整场崩溃原因，各组仍为 7200 秒。 | R02 | PASS |
| M5C-03 | 1001 单独、1000 与 1001 重复及错误提供程序的同号事件 | 不单独定因，重复不提高可信度，错误提供程序不采信 | m5c_03，单独 1001 无故障实例关联，重复 1000 只保留一次，错误提供程序不采信，重复编号异值被清除并分类为 Stale。 | R02 | PASS |
| M5C-04 | 41、6008、旧启动的同号事件、缺少 41 | 保留真实可知程度，不取记录时间作终点。缺少事件不等于正常退出 | m5c_04，41/6008 共同和各自单独均无精确发生时间或游戏终点，上次启动同号事件未消费。仍记录疑似系统中断。 | R02 | PASS |
| M5C-05 | 1074 单独及跟随 13、下一次启动 12，时间顺序反转 | 能区分意图、实际边界和矛盾，不能推断游戏正常退出 | m5c_05，请求关机单独为未知，旧窗口 1074/13 加新区间 12 表明疑似关机。两窗口顺序无效时拒绝查询。无自动游戏正常退出。 | R02 | PASS |
| M5C-06 | 拒绝、空集、超限、超时、取消、字段缺失与多语言样例 | 失败与无匹配分开，未知保持未知，句柄归零，不无限重试，不提权 | m5c_06，注入拒绝、空集、缺通道、达上限、超时和失效，另测取消及 5 个字段坏值。原生调用前的超时和取消确按分类返回，作用域持有句柄 0。 | R02 | PASS |
| M5C-07 | 客体原生 API 查一条已知记录，再缩小至排除该记录的范围 | 正对照命中指定记录，负对照不命中，独立工具核对一致，回填通道类别和数量 | R06 同候选。System / Kernel-General 12 独立 1、宽窗候选 1，记录号与时间原值各匹配 1。精确正例 1、负例 0、损坏 0、余留句柄 0。 | R04/R06 | PASS |
| M5C-08 | 给故障路径、事件正文、未知字段及失败分支放入合成标记 | 输入正对照有效，持久结果、错误、调试输出和临时目录中标记均为 0 | m5c_08，输入正对照命中，解码结果及错误、调试输出零标记，隔离目录快照不变，无文件留存。 | R02 | PASS |

## Codex 回填区

| 批次 | 时间与偏移 | 提交及工作树范围 | 环境、工具与配置 | 命令或操作、执行数及退出结果 |
| --- | --- | --- | --- | --- |
| M5C-R01 | 2026-12-23 05:12–05:13 +10:00 | a2f85e7 加 M5A–C 实现 | Windows 11 x64 26300.10251，普通账户，E. Australia Standard Time，Rust/Cargo 1.100.1，MSVC x64，锁定的原生离线依赖 | 早期 Debug、Release 专项各 10 项通过，其中 7 项为 M5C 自动矩阵，客体入口无参考值。 |
| M5C-R02 | 2026-12-23 05:14–05:16 +10:00 | 同 R01，原生头读取使用系统属性上下文 | 同 R01，Debug 全量与 Release 专项 | 格式、全目标检查、严格 Clippy、全目标回归均退出 0。Debug 31 个目标、262 项通过。两个构建的 M5C 专项目标各 10 项通过，其中 2 项路径回归、7 项自动矩阵和 1 项等待客体参考的入口。失败、忽略、过滤均为 0。 |
| M5C-R03 | 2026-12-23 05:15–05:16 +10:00 | 同 R02，冻结本轮候选及实际 Release 专项目标 | 源码、预建测试程序、客体驱动在仓库外封包 | 两次检查 Cargo 目标及离线构建，独立解压通过全部 149 项指纹。清单 SHA-256 `7A4D17C38FA74BCF605B93CC94C49B2341B0F2BC1DBACD98706E351D624C26E7`。ZIP SHA-256 `4B8AAE27B2DFEAA0FCDF5FAB9E168960DBAB7D2DA28B1A5B95B712301E0F21A1`。未执行原生客体读取。 |
| M5C-R04 | 2026-12-23 +10:00 | 用户客体，清单对应 R03 | 专用 Windows 客体，运行包内 Release 二进制 | 候选文件 149 项核对通过。正例匹配数 0，预期 1。精确目标 1 失败、9 过滤，退出 101。 |
| M5C-R05 | 2026-12-23 05:21–05:23 +10:00 | 同 R02 加整秒候选窗与精确过滤 | 同 R02，复建 Release 专项并整理单独复测包 | 格式、全目标检查、严格 Clippy、Debug 全量及 Release 专项退出 0。全量 262 项、Release 专项 10 项通过。独立解包核对 149 项。清单 SHA-256 `80999CAFB3902299F374D9694B6D35DBF0669D9F780BB56231E1B52C9F3CD8DD`，ZIP SHA-256 `D658ED279F10C3F4C203381E6BAD58B51056594B01A748AED73239D0B0282C43`。 |
| M5C-R06 | 2026-12-23 05:24 +10:00 收到回执 | 用户专用客体，清单对应 R05 | 用户运行包内 Release，独立参照为 Get-WinEvent | 清单核对 149 项。System / Kernel-General 12 独立 1、正例 1、负例 0、损坏 0、句柄余留 0。测试 1 通过、9 过滤、0 失败、0 忽略，退出 0。 |

| 用例 | 原批次与实测偏差 | 修复或解除条件 | 复测批次 | 复测实际值与状态 |
| --- | --- | --- | --- | --- |
| M5C-07 | R04 原生正例匹配数为 0 | Windows 查询使用向外对齐到整秒的有界窗口，Rust 独立筛掉请求范围外的精确时间。复测输出分别记录宽窗候选数、记录号匹配数与原始时间相等数。 | R05/R06 | 宿主回归、客体真实正负对照均通过。 |

- 完成情况与变更文件（仓库相对路径）　起点 `a2f85e706a42` 加已验收归档的 M5A–B 与用户新增任务卡。
- 关键决定、测试入口与偏离说明　新增 `src/recovery/events.rs`、`src/recovery/events/windows.rs`、`tests/recovery_events.rs`，注册于 `src/recovery/mod.rs`。每个查询最多 72 小时、128 个事件，每页 16 个，单条渲染最多 64 KiB。计划为 3 秒的预算，单次枚举等待最多 100 毫秒，取消在发起查询和每页各条记录之间检查。本机 Win32 查询及渲染调用是同步接口。超限、超时、拒绝、缺通道和失效分别报告，自动重试为 0。
- 矩阵汇总　PASS 8 / FAIL 0 / BLOCKED 0 / NOT_RUN 0。R04 实测失败留存于复测历史。
- 共同回归、隐私核查与清理结果　R02 和 R05 已通过。事件读取仅交付已限制来源的结构化对象。标记在对照输入命中，业务输出、诊断和隔离文件无标记。封包与构建在仓库外，锁文件不变。正式可执行程序未接通事件查询。
- 遗留问题、影响及可复现的续做步骤　已取得客体原生启动事件读取对照。真实应用故障、异常断电及睡眠唤醒由 M5H 执行。
- 交接给 M5D 的事件输入、窗口与限额、身份关联及缺失分类　`events::collect` 接收明确触发、分开的 UTC 查询窗和 M5B 绑定，可区分 Boot 锚点、匹配实例和查询缺口。原生后端 `events::windows::Windows` 仅读本机，系统记录写入时刻独立于事件发生时刻。核验前的接口见代码。

仅在全卡通过后将原卡移至 `docs/tasks/complete_tasks/`，同步入口状态和链接。失败记录与复测依据一并保留。
