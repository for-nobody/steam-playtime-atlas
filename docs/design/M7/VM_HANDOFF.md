# Playtime Atlas · Windows 客体验收引导

本页保留原离线包的执行流程和当时的活动卡路径。M7 已于 2026-12-25 经授权归档，实际结果与阻塞见[回执核对](VM_RESULTS.md)。当前仓库原卡位置见[任务索引](../../tasks/README.md)。

## 给客体 Codex 的任务

在可回滚、无个人数据的 Windows 11 x64 普通测试账户中，按本引导完成 M7I 正式入口、M7J 独立验收和 M7K 现场验证。先核对原始 ZIP 的 SHA-256，再读 `source/docs/tasks/README.md`、活动原卡、M6I 交接、`source/docs/design/M7/` 下的设计全文、原图、追踪表和 VALIDATION.md。保持传入候选只读。用独立工作目录中的 RECEIPT.md 回报每一行的实际值、命令、证据编号、异常、未测原因和复测。不要改原卡、提交、推送、开启编辑服务或重开 M6。归档由宿主收到回执并核对后按依赖执行。

- 主测试客体 A 负责构建、正式入口、托盘、故障、视觉及监听观察。另一个可还原的纯净客体 B 只接收一份合成 Dashboard.html。不得把整包、数据库、执行文件和密钥放入 B。B 的观察在 A 的回执中单列。
- 先在独立快照预置 x64 MSVC Build Tools、Windows SDK、x64 Visual C++ 运行库、默认浏览器 Edge 或 Chrome、可记录进程与网络尝试的独立观察器和离线工具。安装与管理员监测由客体管理侧准备。普通账户跑产品。包中 tools 提供便携 Rust、Perl、独立 SQLite、Node 与 Playwright，cache 只有锁定构建所需的本地 Cargo 索引和 16 个已核验的压缩依赖，适用 x86_64-pc-windows-msvc。离线解析元数据时使用 --filter-platform x86_64-pc-windows-msvc。其他平台的 9 个依赖不在包内。OpenSSL 所需 Text::Template 在锁定的 openssl-src 包内。保留第三方工具原有权利，仅在本次内部测试环境使用。
- 客体断网前准备好本地任务说明与脚本。若 Codex 本身需要联网，先离线落盘执行计划，断网时由客体脚本与现场操作者执行，结束观察后才恢复控制通道。不要为了使用 Codex 给产品所在网络开外网。缺独立观察器、正对照或第二台干净客体时对应行记 BLOCKED。不得把仅断网当成零尝试。
- 仓库快照不含 .git。HEAD、变更清单、锁文件和代码指纹见 BUILD.txt、CHANGES.txt 与 MANIFEST.sha256。验证标识使用压缩包哈希、清单哈希、源码指纹和实际使用的 exe 哈希。不要把不同文件或不同编译路径的哈希混作同一实物。candidate 是宿主离线候选，samples 为纯合成测试页，review 是宿主截图，均不能充当客体实测。

## A · 准备和离线构建

在 A 上先用 Get-FileHash -Algorithm SHA256 比对传输前后压缩包及同名 .sha256。校验不符立即停用。只在空目录解压到短路径，例如 `C:\A7`。保留原始包，禁止解压到已有文件上。先拍摄干净快照，使用普通权限 x64 VS Developer PowerShell 5.1。执行前核对系统时间、偏移、显示与字体、缩放、网络和可用空间。确认系统没有 Steam、个人库、同名进程或自启项。不要清空现有用户目录来满足条件。若会话禁止执行脚本，核对来源后按客体管理策略使用获准的临时 PowerShell 会话，保留 VS 环境。不要永久更改执行策略。

先执行下列普通模式。浏览器选项随预装情况使用 msedge 或 chrome。下面的命令从包外启动，保留每组结果。先完成自动化组和监测复跑，再在独立快照测试产品。产品会创建用户数据目录，之后不要直接在同一状态下重跑自动化组。

```powershell
Set-Location C:\A7
. .\Enter-Atlas.ps1 -Work C:\M7Run -Browser msedge
& "$AtlasSource\scripts\verify-m7.ps1" *> "$AtlasWork\offline.txt"
$offline = $LASTEXITCODE
Get-Content "$AtlasWork\offline.txt" -Tail 16
if ($offline) { throw "offline exit $offline" }
& "$AtlasSource\scripts\test-m7-driver.ps1"
if ($LASTEXITCODE) { throw 'negative controls failed' }
Get-FileHash "$AtlasWork\target\release\PlaytimeAtlas.exe"
foreach ($n in 1..6) {
    & "$AtlasSource\scripts\verify-m$n.ps1" *> "$AtlasWork\m$n.txt"
    $status = $LASTEXITCODE
    Write-Host "M$n exit=$status"
    Get-Content "$AtlasWork\m$n.txt" -Tail 4
    if ($status) { throw "M$n failed" }
}
& "$AtlasKit\Verify-Kit.ps1"
```

首次构建可能耗时较长。Enter-Atlas 只对当前会话设置工具和隔离工作路径，要求新目录。已进入的会话重跑驱动即可使用热缓存。核对两个配置的逐目标发现、执行、通过、失败、忽略及过滤数，单列名称去重和 G01 三组、R02、L01、Q01、V01、P01、U01、T16、T22。脚本会在工作目录 tmp 下为每轮生成唯一的 atlas-evidence-*，含生成页与 audit 对照。上述循环复跑 verify-m1.ps1 至 verify-m6.ps1。另在 source 下按 VALIDATION §5 执行普通模式并核对热缓存。若失败，保留原批次，继续独立项。

在外网无出口、与其它主机隔离的专用观察网络复测。可复用已审核的独立 ETW 观察器，包内没有该工具。预检必须覆盖阻断前的尝试、DNS、TCP/UDP 及回环监听和文件操作。端口快照只能辅助判定。同一候选从构建到部署记录 SHA-256。独立观察器先做空白基线和可归因的独立测试工具正对照，记录时钟、PID/进程树、连接尝试、监听、DNS、阻断、丢失计数。启动第二轮，构建结束后在观察器实际工作时输入 RECORDING。监测模式也在 source 内和包外各跑一轮。另在已启动的独立观察下运行正式候选和直接打开 HTML。分列主程序、子进程、浏览器页面目标、浏览器后台和工具。保留本地原始附件，回执只填脱敏摘要和证据编号。

```powershell
& "$AtlasSource\scripts\verify-m7.ps1" -PauseForMonitor
if ($LASTEXITCODE) { throw 'monitored run failed' }
```

## A · 现场顺序

1. 在干净快照下把指定候选的 PlaytimeAtlas.exe 单独复制到仓库和构建目录之外的带中文、空格及 # 的目录。记录指纹和文件数。优先用本次冷构建并通过双模式的同一 Release，禁止在现场组之间切换。宿主候选如另测须独立编号。PowerShell 调用 GUI 子系统程序时用管道接 Out-Host 或用 Start-Process -Wait -PassThru 取退出码。常驻启动只取进程号，完成退出操作后再等结束。先测 --version、缺库 --verify / --report、--dashboard 和冲突参数。对照 VALIDATION §1，确认不建库也不打开浏览器。再测无来源首次双击、退出、打开次数和覆盖提示。
2. 运行 `& "$AtlasKit\New-XXGame.ps1" -Work $AtlasWork`。它只新建 synthetic 下的 Steam 结构。两个 ID 的显示名均为 XXGame。旧日志 2 行，当前日志 4 行。若只做命令行定向，可在专用会话将进程级 ProgramFiles(x86) 指向 synthetic，退出会话即还原。实际 Explorer 双击在专用客体为测试账户配置 HKCU 的 Software\Valve\Steam 下 SteamPath 指向合成 Steam 目录，先确认键不存在并保存快照，禁止覆盖已有设置。结束时还原快照。历史样例不具备真实时区证据，不能强制升级为正式计时。
3. 对照 M7I-01 至 10。在该可还原环境按项测试默认常驻偏好和当前用户自启启停并核对实际状态。无参数偏好关与开、三次 --once、半行后补齐、上一代轮换、改源后 --report、--verify、重复 --tray、暂挂、恢复和安全退出逐一记录。可按 tests/resident_product.rs 中 START_2、STOP_2 的日志语法追加全新合成 PID，分两次写完一行，保留换行。核对两代源字节、版本、覆盖与业务场数。真实时间组先等待托盘完成初次核对，再按客体当地实际时刻写入启动、停止、移除三行，分别等待处理。不能使用发行参数注入时间。无证据时保留未决。
4. 记录托盘菜单、待确认数量、仅重建、定位、默认打开次数、重复启动、并发命令与暂停回执。对照正式退出码。T19 限丢弃环境，在发布前后真实中断与拒绝共享删除读者下比较前后报告、哈希、--verify、版本及恢复。用可丢弃小卷或指定注入验证空间不足，不填满系统盘。区分原生与注入。保留用户副本，解锁后仅 --report。
5. 从 A 本轮证据取独立合成 dashboard.html 给 B。双方核对同一份 V01 原件。A 可在自有工作目录另复制 corrected.html 替换该工作副本，对照周总量 29 小时和 33 小时 15 分，原证据只读。另测现场程序的新版本。在 A 重建后分别比对副本与原页。按 VALIDATION 的 V-A 至 V-H、四图与色板做实机核验，分别记 Windows DPI 和浏览器 100%、150%、200%，实测键盘、触控或降级、动效过程、焦点、白光、静止、背景、日期层级、返回和历史。图 04 仅验证已有版本。检查 U01 纯文本、标题、URL、属性、错误和网络。页面只读，无编辑和写回。
6. 在另一 PowerShell 窗口执行 `& C:\A7\Measure-Atlas.ps1 -ProcessId <托盘进程号> -Image <部署程序绝对路径>`，把占位符换为本轮实值。脚本核对进程与映像，稳定 5 分钟后观察 30 分钟。若性能计数器不可用，记录缺口再用独立观察工具补测。-Smoke 只是工具自测。按 07 记录归一化 CPU、私有工作集、提交、峰值、句柄、GPU、业务写入和浏览器单列。分别测空闲、长单场和频繁切换。空闲组首扫后全程不点菜单，测完追加一行再确认监听仍有效。记录空闲 CPU ≤ 0.05%、稳态私有工作集 ≤ 15 MB 和主程序 ≤ 10 MB 各项是否达标，另记总分发体积。T22 比对 3652 个起始日、7304 场、两次修订、重复新增 0、去重 7304 小时。12 小时稳定性独立交 M9。
7. 退出测试应用，查进程、句柄、暂存、注册表、自启与目录。复验 Verify-Kit.ps1。先导出脱敏回执到隔离交接区，再还原快照并补还原结果。严禁带回真实路径、凭据、账号、用户目录、数据库、密钥、HTML、原始日志、完整网络跟踪和未经复核的桌面图。

## B · 只带一页

B 无应用、库、密钥、服务和网络。由现场人员按本段操作，说明可通过独立控制台阅读。确认仅一份合成 Dashboard.html。记录文件 SHA-256、默认浏览器和系统时区。直接双击，在 file 模式点完四页、换主题、查 3 月 27 日 V2 历史（S325）、从日历点到场次再后退。改文件名和路径，在另一时区重新加载，核对记录当地读数。A 更新后核对 B 文件哈希和显示值仍独立。完成后还原环境。只将观察摘要写入回执。
