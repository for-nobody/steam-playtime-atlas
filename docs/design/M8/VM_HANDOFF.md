# Steam Playtime Atlas · M8 离线客体验收

**给维护者和干净 Windows 客体里的 Codex**　2026-12-25。先转移主包，校验后解压，打开根目录 `CODEX-PROMPT.txt` 交给客体 Codex。交回一份经审核的 `RECEIPT.md` 即可。打包时 12 组为 11 PASS、0 FAIL、1 BLOCKED、0 NOT_RUN。唯一阻塞为 **M8D-01**。**T30** 独立列为 BLOCKED。

**归档说明**　维护者已授权将 M8 通过项和阻塞项一并归档，证据缺口不变。仓库中的 [M8D 原卡](../../tasks/complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md) 已移入 `complete_tasks/`。已封存的 R14 主包仍用归档前路径，按包内清单原样验证。请勿替换包内文件或改写清单。

## 1　转移与核对

- 必需文件为 `PlaytimeAtlas-M8-VM.zip` 和同名 `.zip.sha256`。另记发送端的 ZIP 指纹，存放在独立可信位置。校验文件可发现传输损坏，同送的文件无法独立证明来源。只在受控环境内部转移，勿公开分发。
- 主包含正式 Release、两个预编译测试程序、应用本地 x64 VC 运行库、Node、Playwright、源代码和文档快照。Windows、Edge、虚拟化设施、Codex 及独立系统观察器由客体提供。无需 Git、Rust、Visual Studio 或互联网。可选 `PlaytimeAtlas-M8-Build.zip` 仅供有开发工具的独立客体重建。
- 发送端 Git 基线为 `0993f59c5a207058b7eed97d20eb9f7d6034c948`。含未提交改动，以 `CODE.sha256` 和 `CHANGES.txt` 为准。`BUILD.txt` 记录构建来源。正式候选 SHA-256 为 `CF0A1BCA4237D6D2F45E1060CBD793FDD910AE87A3B2C3F6B17DAEDFFBB274F7`。已重映射构建路径，历史 R12 的指纹不同。不得替换二进制、混用不同候选的现场结果或从 HEAD 重新导出。
- 使用空的本地 NTFS 目录，避开共享、同步、重解析点、项目和已有数据。下文以 `C:\A8` 为例，若不允许普通用户写入，改用有权使用的短路径。不要为解压或测试提权。在存放 ZIP 的目录用 Windows PowerShell 5.1 x64 运行下列命令。**先核对显示值与独立记录，再执行第二段**。不一致立即停止。

```powershell
$zip = '.\PlaytimeAtlas-M8-VM.zip'
$actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
if ($actual -cne ((Get-Content -LiteralPath "$zip.sha256" -Raw) -split '\s+')[0]) { throw 'ZIP mismatch' }
$actual
```

```powershell
if (Test-Path -LiteralPath C:\A8) { throw 'Use a new destination' }
Expand-Archive -LiteralPath $zip -DestinationPath C:\A8
Set-Location -LiteralPath C:\A8
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode Check
if ($LASTEXITCODE -ne 0) { throw 'Stop and verify the package' }
Get-Content -LiteralPath .\CODEX-PROMPT.txt -Raw -Encoding UTF8
```

`Check` 逐一校验文件清单和候选，不启动产品。每个模式重新校验。仅在允许执行本地已核验脚本的环境用上述进程级参数，禁止改全局策略、解锁系统限制、关闭防护或忽略报错。扫描工具若改动文件，改用完整可信副本，保留环境阻塞。

## 2　执行范围与准备

1. 在解压根读 `source/docs/tasks/README.md` 的 M8 段、`source/docs/design/M8/M8-Local-Editing-Plan.md`、`source/docs/design/M8/VALIDATION.md`（尤其 §7）、索引链接的 M8D 原卡（R14 主包中为 `source/docs/tasks/M8D_PRODUCT_AND_ACCEPTANCE.md`）、`source/docs/initial_need/07_ACCEPTANCE_CRITERIA.md` 的 T30。任务为固定候选补证。保持解压目录原样，不在其中写笔记。不要在此运行旧批次脚本、直接双击 EXE、启动整套开发验收、复开 M6/M7、执行 M9 长跑或做发布操作。
2. 使用干净可回滚的 Windows 11 x64 普通用户交互桌面，空白账户、无真实 Steam 安装和注册信息、无历史应用数据、无浏览器同步和个人资料。确认本地时间正常，Edge 已完成首次启动，默认浏览器已能使用。关闭其他测试，准备好终端及托盘溢出菜单。先做快照。所有输入限合成 XXGame。只改 LOCALAPPDATA 无法隔离 Steam 发现。发现真实数据立即停用该客体，不清理用户目录。
3. 桌面和失败分支要在虚拟化边界断开全部非回环网络，禁用主客体共享目录、剪贴板同步和其他传输通道。只有 T30 第二轮可用专用无出口网络。若 Codex 依赖网络，在测试前保存本地说明，断网后由现场人员运行，完成观察、退出程序和敏感数据隔离后再恢复控制通道。不得为保留会话给产品开外网。
4. 每个命令从解压根用新进程运行。`Run-M8.ps1` 默认在本地临时目录新建随机工作目录，也可追加 `-Work C:\A8Run1` 指向包外、父目录已存在的新路径。仅本地记住控制台给出的目录。预先通读操作时限。候选目标 600 秒，含人工约 120 秒及启动、清理、故障处置。准备、冷构建、独立 T30 单列计时。记录完整墙钟及超支原因，不删减检查，不无条件重复跑。

## 3　M8D-01 正常桌面

满足上述条件且现场人员就位后优先运行一次。该开关确认允许在此客体进行合成同步、启动托盘和打开系统默认浏览器。无需先跑 Auto。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode Desktop -ConfirmCleanVM
$LASTEXITCODE
```

自动阶段有一次无头 Edge 会话，执行三条界面流程。之后按终端提示操作。窗口从对应动作触发起计时，勿等网络助手答复。

|窗口|现场操作与证据|
|---|---|
|22 秒|看到独立编辑页，用页内关闭编辑按钮退出，不点保存。核对独立进程和监听消失。|
|25 秒|原托盘出现，程序再启动、同步并转发打开。核对只有一个托盘，转发只打开一个标签。用托盘暂停采集，保留编辑标签。|
|50 秒|等自动再次打开的新标签，再从托盘点一次「打开本机编辑」。核对各次独立打开、同一托盘所有者。到场次记录展开唯一的合成场次，排除该场次、预览、明确确认保存一次。可用中文输入法核对可选原因和键盘焦点，不记录内容。用托盘「结束全部编辑」。|
|15 秒|确认各页失效且不再显示敏感数据，监听消失，原托盘仍运行并处于暂停。退出托盘，核对进程结束。|
|20 秒|终端询问时，仅现场确已核对上述流程才键入 `PASS` 并回车。缺证时留空，记录未观察项、脚本退出和原因。禁止预填、自动回车或猜测。|

程序核对 Release 缺库零建库、非编辑入口、PID 归属、仅一个 IPv4 回环监听且无 IPv6、暂停状态与双游标不动、版本恰增 1、两类生命周期。现场需核对默认浏览器、标签、菜单和反馈。不要将注入启动器的延时写作真实桌面实测。关停时延未测则明列。只手动关掉本轮新标签，不终止其他浏览器。脚本报错后先隔离并检查本轮残留，必要时回滚快照。

**原生失败分支**　若另有已断网、可还原且系统本身无法拉起默认浏览器的干净快照，用相同主包单测。不要改协议关联、注册表、权限、防火墙或破坏浏览器来制造失败。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode Failure -ConfirmCleanVM
$LASTEXITCODE
```

期望产品退出 1、固定 `BROWSER_FAILED`、无残留监听、业务版不变。记录真实可见反馈，区分启动失败和已拉起后页面加载失败。若成功打开，立即在页内关闭，本次无法证明失败撤销。缺环境或未复现则保留该子项 BLOCKED。测试宿主注入和本子项分列。仅这一个子项，不加主编号。

**排障**　仅缺交互桌面或排查基础测试时可在隔离环境运行 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode Auto`。无真实系统浏览器启动或托盘操作。正常预期退出 2，M8D-01 阻塞。主包 Auto 选择 32 项 Rust，Desktop 再加 1 项，含共用浏览器测试。开发机的格式、编译、Git 检查与另 9 个旧回归已单列执行。不要合并计数。

## 4　T30 单独观察

须有预先批准的独立全机观察器，能归因到进程树和浏览器页面，观察 DNS、TCP、UDP、阻断前尝试、回环与监听、文件范围和丢失事件。包中 `Observe.ps1` 仅驱动功能。缺观察器可完成 D01。不要为验收临时安装驱动、修改网络策略、探测公网或抓取正文、命令行和完整网址。

每轮均先校时、记录空白基线，在隔离实验环境用独立工具做已批准的正对照，确认被阻断的尝试也能按来源识别。另起正式观察窗口，覆盖启动前至关闭和清理后。第一轮断开非回环网络。第二轮还原干净快照，仅接专用隔离交换机，无网关或其他外部路由，禁止连接宿主、局域网、互联网、NAT 或桥接。脚本的网卡检查不能证明隔离。仅满足对应条件时执行相应一行，使用独立新工作根。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode T30Offline -ConfirmCleanVM -ConfirmObserver
```

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Run-M8.ps1 -Mode T30Isolated -ConfirmCleanVM -ConfirmObserver -ConfirmIsolatedNetwork
```

1. 驱动生成两份合成日志、6 行、两个不同应用和同名 XXGame。仅对子进程设置发现根和数据根，依次运行 `--once`、`--verify`、`--report`。观察采集和本地名称解析。
2. 终端停下时从本轮工作目录的 `app\SteamPlaytimeAtlas\Dashboard.html` 直接打开本地文件，查看四页、无编辑写入口、无主动探测，再关闭。确认观察仍在进行，终端输入 `EDIT` 以主动运行 `--dashboard`。
3. 90 秒内仅排除一个已归档场次，预览、确认一次，页内关闭编辑。等待再次核验及清单复核。期望两款游戏、两个场次、版号 +1、源文件零变化。`observation.txt` 的 `observer_verdict=PENDING` 须由独立证据补足，不改原件。
4. 分开记录应用与子进程、页面、浏览器后台、观察和测试工具。只允许主动编辑的本机回环。两轮都要有功能和观察证据。缺基线、正对照、归因、任一环境或发生未解释丢失时，相关部分保持 BLOCKED。仅有断网、无头页面拦截、端口快照或脚本退出 0 均不足以证明无外联尝试。实际产品或页面外联、泄露、越权、误写、错算或重复入库记 FAIL，停止受影响步骤并保留客体内证据。

## 5　回传与收尾

- 每次检查 `$LASTEXITCODE`。Auto / Desktop / Failure 的 `summary.json` 含所选步骤和分组，`run.txt` 应有 `post_check=ok`、候选指纹、退出码和耗时。0 表示所选脚本范围通过，2 表示仍阻塞，1 表示失败或不完整。T30 只给功能记录，另记外层耗时。校验失败、超时、缺回执或清理失败均须记录，不能判通过。
- 在包外编辑 `RECEIPT.md` 副本。按相同指纹核对实际批次、子例和人工观察，保留首次失败与复测，区分环境缺证和实际缺陷。M8D-01 缺必测证据仍为 BLOCKED。D02 与 D03 共用流程。A–D 固定 12 组，T30 单列。现场只回填证据，由原工作树维护者复核。若需重开，按索引流程处理同一张原卡，保留此前批次和归档决定。
- 仅带回经人工审核的脱敏回执。其他数据均留在隔离客体，含路径、URL、片段、端口、凭据、命令行、截图、浏览器资料、数据库和密钥、报告、输入、日志及跟踪。无需回传整个工作目录。核对自有进程及监听结束后按实验室流程恢复快照，不批量清理系统目录。

## 6　可选离线重建

仅诊断用。按第 1 节同样核对 Build ZIP 及独立指纹，解压至新目录如 `C:\B8`。另需已安装的 x64 MSVC C++ 工具及 Windows SDK，在全新的 VS x64 Developer PowerShell 中运行，保留客体隔离。

```powershell
. C:\B8\Enter-Build.ps1 -Kit C:\A8 -Work C:\B8w
cargo.exe build --locked --offline --release --bin PlaytimeAtlas -j 4
```

使用专用 Cargo 缓存和静态 OpenSSL。工作根必须全新、短且位于包外。重建不覆盖验收候选，单记新哈希、工具版本与耗时。缺开发环境不影响主包验收。
