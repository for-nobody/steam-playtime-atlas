# Steam Playtime Atlas · Codex 任务入口

从仓库根目录执行。先读本文的当前里程碑、隐私和任务流程，再打开指定的任务卡。**每次按卡交付，逐项回填，符合归档条件后将原卡移入 `docs/tasks/complete_tasks/`。** 本页长期留在 `docs/tasks/`。

## M11 · 体验优化与 v1.1.1

<!-- M11J1 begin -->
**发布前增量**　[M11J1 · 批量确认](complete_tasks/M11J1_BATCH_CONFIRMATION.md)　·　[交互与复测](../design/M11/BATCH_CONFIRMATION.md)

**M11J1 状态**　DONE　·　清单 10/10，PASS 10、FAIL 0、BLOCKED 0、NOT_RUN 0。

**M11J1 已归档。** 见[增量实测](../design/M11/CANDIDATE_J1.md)和[成品审核](../design/M11/BUILD_J1.md)。增量统计与主卡分开，复查用 `node scripts/m11-j1.cjs check`。
<!-- M11J1 end -->


**当前版本路线**　v1.0.0 → v1.1.1。跳过 v1.1.0，保留 M10F 内部候选和 M10G 的 DEFERRED 历史。下方早期里程碑说明仅供查证。旧发版指令不作为本轮操作入口。

[开工与范围](../design/M11/README.md) · [启动与操作引导](../design/M11/INTERACTION.md) · [逐页决议](../design/M11/UX.md) · [合成验收](../design/M11/VALIDATION.md) · [回归与发布](../design/M11/RELEASE.md)

**当前卡**　M11 已全部完成并归档。共 11 张主卡，清单 77/77，验收 PASS 77、FAIL 0、BLOCKED 0、NOT_RUN 0。

| 卡号 | 原卡 | 前置 | 清单 | 验收组 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M11A | [启动与权限基线、共用组件与四语](complete_tasks/M11A_BASELINE_AND_SHARED_UI.md) | M10F 修复版基线 | 7/7 | 7 | DONE |
| M11B | [欢迎卡片与一次确认导入](complete_tasks/M11B_FIRST_RUN.md) | M11A | 8/8 | 8 | DONE |
| M11C | [场次记录、游戏档案与筛选](complete_tasks/M11C_SESSION_BROWSER.md) | M11A | 8/8 | 8 | DONE |
| M11D | [单场编辑、自动预览和批量管理](complete_tasks/M11D_EDIT_AND_BATCH.md) | M11B、M11C | 8/8 | 8 | DONE |
| M11E | [概览、活动日历与游戏分析](complete_tasks/M11E_OVERVIEW_AND_CALENDAR.md) | M11B、M11C | 7/7 | 7 | DONE |
| M11F | [设置分层、偏好持久化与外观](complete_tasks/M11F_SETTINGS_AND_PREFERENCES.md) | M11A | 7/7 | 7 | DONE |
| M11G | [托盘、按需浏览与关闭回收](complete_tasks/M11G_TRAY_AND_ENTRY_POINTS.md) | M11D、M11E、M11F | 7/7 | 7 | DONE |
| M11H | [四语交付文案与 1.1.1 构建工具](complete_tasks/M11H_RELEASE_TOOLING.md) | M11G | 5/5 | 5 | DONE |
| M11I | [无虚拟机回归、体验验收与资源记录](complete_tasks/M11I_LOCAL_REGRESSION.md) | M11H | 9/9 | 9 | DONE |
| M11J | [干净重编译与本地发布包](complete_tasks/M11J_CLEAN_BUILD_AND_PACKAGE.md) | M11I | 6/6 | 6 | DONE |
| M11K | [GitHub 正式发布与回下载](complete_tasks/M11K_GITHUB_RELEASE.md) | M11J | 5/5 | 5 | DONE |

### 发布进度

2026-12-26，[v1.1.1](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.1.1) 已作为稳定版发布。发行提交 [`9f0f56b`](https://github.com/for-nobody/steam-playtime-atlas/commit/9f0f56b88735eccf704934a3de00bd63c1d27210) 包含 M11J1。草稿、正式版及未登录下载均与审核包一致。见[发布核验](../design/M11/PUBLISHED.md)、[输入清单](../design/M11/CANDIDATE_INPUTS_J1.sha256)、[双语发布说明](../design/M11/RELEASE_NOTES.md)和[四语指南](../design/M11/QUICKSTART.md)。

M11A～K 与 M11J1 均已归档。原[候选](../design/M11/CANDIDATE.md)和[构建](../design/M11/BUILD.md)仅作历史对照。进度检查用 `node scripts/m11-plan.cjs check` 和 `node scripts/m11-j1.cjs check`。

## M10 · v1.1.0 历史记录确认与国际化

**M10 历史指示（2026-12-25）**　M10G 暂缓执行，按专项授权归档。隐私审查通过后可将项目修改提交到 GitHub。正式重编译、打包、标签和发布均等待维护者另行决定。本条优先于下列任务包中的自动发布安排。

**第 2 版**　首次双击 EXE 可在同一标签内直接确认。删除「外观／设置」的无关场次预览，保留概览统计。修复导航蓝条错位和背景恢复。[启动与背景专项](../design/M10/STARTUP_AND_BACKGROUND.md) 取代旧版手动换页流程。若已领取任务，保留既有实现和回填，先合并修改，再复验受影响项。

**M10 的 7 张原卡均已归档，当前没有在办卡。** M10A–F 已完成，确认后的日期显示修复通过复测。M10G 暂缓执行（DEFERRED）。清单 36/41。验收 PASS 36、FAIL 0、BLOCKED 0、NOT_RUN 5。1.1.0 已交付本机测试候选，尚未发布。[候选指纹、回归与资源记录](../design/M10/CANDIDATE.md) · [四语指南](../design/M10/QUICKSTART.md)。M9 曾合并的 M10 仅指首发旧排期。本节启动 v1.0.0 之后的新功能里程碑，覆盖下方历史阶段关于后续编号和任务的安排。

[产品要求与首次历史导入向导](../design/M10/README.md) · [历史、批量事务与分日](../design/M10/ENGINEERING.md) · [四语规范](../design/M10/I18N.md) · [验收手册](../design/M10/VALIDATION.md) · [构建与正式发布](../design/M10/RELEASE.md)

| 卡号 | 原卡 | 前置交付 | 清单 | 验收组 | 状态 |
| --- | --- | --- | ---: | ---: | --- |
| M10A | [国际化基础与旧库升级](complete_tasks/M10A_I18N_AND_STORAGE.md) | M9 归档基线 | 5/5 | 5/5 | DONE |
| M10B | [单场确认与估算筛选](complete_tasks/M10B_CONFIRM_ESTIMATES.md) | A | 5/5 | 5/5 | DONE |
| M10C | [跨页批量确认与整批撤销](complete_tasks/M10C_BATCH_CONFIRM_AND_UNDO.md) | A、B | 5/5 | 5/5 | DONE |
| M10D | [历史时区确认与日历分配](complete_tasks/M10D_HISTORICAL_CALENDAR.md) | B、C | 5/5 | 5/5 | DONE |
| M10E | [单页向导、四语、外观与导航修复](complete_tasks/M10E_IMPORT_WIZARD_AND_LOCALES.md) | A–D | 11/11 | 11/11 | DONE |
| M10F | [1.1.0 候选、回归与资源记录](complete_tasks/M10F_REGRESSION_AND_RESOURCES.md) | A–E | 5/5 | 5/5 | DONE |
| M10G | [干净构建与 GitHub 正式发布](complete_tasks/M10G_BUILD_AND_RELEASE.md) | A–F 全部通过 | 0/5 | 0/5 | DEFERRED |

### 维护者交接范围

> 本次仅提交通过隐私审查的代码、测试、脚本和文档。保留现有 1.0.0 发布和历史验收记录。未收到恢复发布的明确指示前，保持 M10G 归档状态，不创建标签、草稿或 Release，不上传资产。

### 执行和判定

- 快照参考 `bae812101b762ae50bf50d85ff1b70b7de487846`，领取时登记实际 HEAD 和已有改动。先跑 `node scripts/m10-reference.cjs` 核对固定样例。此步骤只能校验样例和原有 JS 统计。A–E 可先做针对性测试，F 复核最终同版候选，G 才进入发布。
- 简体中文、繁體中文、English、日本語均须完整支持。独立 HTML 只读。仅符合条件的首次交互允许启动范围受限的临时本机向导，完整编辑仍须主动开启。保留原始 V0 不变、追加修订及全局去重。编辑服务沿用 M8 的限定范围。参考词条和合成数据不包含产品运行时依赖。
- E 卡 11 项实施和 11 组验收，其余每卡各 5 项和 5 组，保留原编号。子样例、语言、复测和回归次数另记。按下方流程同步本节计数、当前卡和链接。必须以对应环境的实际结果回填，未运行不得写 PASS。
- 沿用 M9 的 Windows 11 x64 本机、自动化合成输入、无头浏览器与短时资源记录范围。本轮不要求 VM、独立系统级网络监测、真实用户桌面和长时间负载。M6 的 9 项、M7 的 13 项、M8 的 1 项和另列 T30 保持历史状态。发现实际缺陷先修复，不能以旧阻塞为由忽略。
- 本轮止于本机候选。若维护者以后要求进入 M10G，先核对前置条件和实际权限。缺失 Windows、远端身份或工具时记录相应 BLOCKED，禁止假造回执。任务包附 [界面补丁](../design/M10/dashboard-ui.patch)。按专项第 5 节在 A 改动界面前检查并合并。若已存在 M10 改动，按差异移植。E 和 F 验收时须覆盖最终实现。

---

## M9 已结束 · 首次正式发布

**2026-12-25，3 张原卡全部完成并归档，当前没有在办卡。** [GitHub v1.0.0 正式版](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.0.0) 已发布并核对 Latest。标签指向 [`7351f69`](https://github.com/for-nobody/steam-playtime-atlas/commit/7351f69952139b02427c5d8c472f5946856cd43f)，发布后的报告单独提交。[Windows 11 x64 ZIP](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.0.0/SteamPlaytimeAtlas-v1.0.0-windows-x64.zip) · [SHA256SUMS.txt](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.0.0/SHA256SUMS.txt)

本轮合并原 M9、M10，项目版本为 `1.0.0`，许可证为 MIT。实施清单完成 **15/15**。验收 **PASS 9、FAIL 0、BLOCKED 0、NOT_RUN 0**。范围限于本机回归、短时资源记录、全新目录重编译及发布核验。虚拟机相关项目未执行，不计入本轮分母。性能调优、长时间稳定性和扩展平台测试留待后续版本。本节更新 M0 的阶段安排以及下方旧交接中的排期。

[执行手册](../design/M9/RUNBOOK.md) · [重编译与检查脚本](../../scripts/m9-release.cjs) · [随包指南](../design/M9/QUICKSTART.md) · [发布说明](../design/M9/RELEASE_NOTES.md) · [MIT](../../LICENSE)

| 卡号 | 任务卡 | 前置交付 | 清单 | 验收组 | 状态 |
| --- | --- | --- | ---: | ---: | --- |
| M9A | [本机功能回归](complete_tasks/M9A_FUNCTIONAL_REGRESSION.md) | M8 归档快照、Windows 工具链 | 5 | 3 | DONE |
| M9B | [资源占用记录](complete_tasks/M9B_RESOURCE_RECORD.md) | A 的测试构建和合成输入 | 5 | 3 | DONE |
| M9C | [完整重编译及 GitHub 正式发布](complete_tasks/M9C_GITHUB_RELEASE.md) | A、B 通过，正式发布前核实仓库和权限 | 5 | 3 | DONE |

- M9A　两轮各 409 通过、0 失败、2 忽略、0 过滤。复测前调整 MSVC 构建路径裁剪。桌面用例排除，资源用例由 B 单独执行。
- M9B　首次调用被脚本执行策略阻止。补测 60.616 秒、13 点，合成采集宿主的整机归一化 CPU 为 0.00352%，平均私有工作集 2.013 MB。测试 EXE 单次重建报告 55,974 微秒。
- M9C　同一组 173 项输入，仓库外新目录完整编译。正式 EXE 6,814,720 字节，ZIP 3,099,946 字节。草稿、正式版及公开无登录下载的两份资产均与本地包一致。完整摘要及命令见 C 原卡。

### 给 Codex 的起始指令

> 读仓库指令、本文 M9 和页尾规则，根据维护者的新任务继续。M9 已验收归档，v1.0.0 已发布。核对首发结果时查阅 docs/tasks/complete_tasks/ 中的 M9A、M9B、M9C 原卡、docs/design/M9/RUNBOOK.md 及正式发布页面。保留 M6–M8 和 T30 的历史状态。不要重复发布或移动已发布标签。

### M9 的判定边界

- M6 的 9 项、M7 的 13 项、M8 的 1 项历史阻塞和另计的 T30 保持原记录。不做任何 VM 验收、封存包重跑、真实桌面演练、跨账户实验或独立网络监测，不将它们计入本轮分母。短测不能证明长期性能。
- 发现未授权访问、实际外联、历史损坏、错算、重复写入、隐私泄露、无法启动或正常退出等问题，先停止分发并修复复测。缺少本机必需工具记 BLOCKED。测得的性能偏差单列，不能据此改写数据或私自调整产品行为。
- 卡内用仓库根相对路径，归档规则见页尾。旧里程碑中的未来排期为当时记录。本次不再另开 M10。

## M8 已结束 · 本机编辑接口

**2026-12-25，4 张原卡全部归档。** 基线 `0993f59` 加 M8 工作树。实施清单完成 19/20 项。12 组中 PASS 11、FAIL 0、BLOCKED 1、NOT_RUN 0。M8A–C 为 DONE，M8D 保留 BLOCKED。M8 收尾时没有在办卡。

维护者授权将 M8 通过项与阻塞项一并归档。M8D-01 仍缺正式 Release 的断网桌面、托盘及系统默认浏览器启动失败等现场证据。独立监测 T30 另列 BLOCKED，不计入 12 组。M6 和 M7 结论不变。Quick 23.974 秒，Candidate R12 84.441 秒，后者退出 2。[验收手册 §7](../design/M8/VALIDATION.md#7实施后的实际入口与复跑边界)

[M8 离线客体交接](../design/M8/VM_HANDOFF.md) · [客体 Codex 提示](../../scripts/m8-vm/CODEX-PROMPT.txt) · [脱敏回执模板](../../scripts/m8-vm/RECEIPT.md)　交接候选 M8D-R14 已重映射构建路径，宿主复核 58.106 秒，调整测试路径后再测 91.576 秒，均退出 2。M8D-01 和独立 T30 仍待现场证据。

[设计方案全文](../design/M8/M8-Local-Editing-Plan.md) · [实施与验收约定](../design/M8/VALIDATION.md) · [数字核对脚本](../../scripts/m8-preview-check.cjs) · [M7K 交接](complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md) · [M7 界面决议](../design/M7/PlaytimeAtlas-HTML-Design-Decisions.md) · [本机通信边界](../initial_need/06_DASHBOARD_DESIGN.md)

| 卡号 | 任务卡 | 前置交付 | 清单 | 验收组 | 状态 |
| --- | --- | --- | ---: | ---: | --- |
| M8A | [编辑业务与影响预览](complete_tasks/M8A_EDIT_PREVIEW.md) | M7K 已归档交接、M3–M5 接口 | 5 | 3 | DONE |
| M8B | [事务、并发与故障恢复](complete_tasks/M8B_COMMIT_AND_RECOVERY.md) | M8A 的规范化操作与快照基线 | 5 | 3 | DONE |
| M8C | [临时授权与回环服务](complete_tasks/M8C_LOOPBACK_SECURITY.md) | M8A 的对象约束、M8B 的提交和查询接口 | 5 | 3 | DONE |
| M8D | [正式入口、编辑界面与集成验收](complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md) | M8A–C 的实际实现与测试交接 | 5 | 3 | BLOCKED |

### M8 交接说明（归档记录）

> M8 已归档。收到同一候选的客体脱敏回执后，对照 M8D-R14、验收手册和原卡核对证据。保留已通过与阻塞的历史批次。需重开时按下方流程移回原卡并同步索引。没有新证据时维持 M8D-01 和 T30 的阻塞结论。M9 接收长期负载和资源趋势，M10 接收桌面集成与系统级监测缺口。

### M8 工作约定（归档记录）

1. 本阶段以四张原卡为执行入口。保留设计稿编写时的历史表述，按当前索引执行。M0 约束隐私、数据语义与运行方式，M7 界面决议约束展示与操作，M8 方案约束本机编辑。以下 M1–M7 小节均为历史记录。M7 的全量命令和禁止任何回环通信的阶段说明不直接套用到 M8 的编辑服务。
2. 默认顺序 A → B → C → D。前置依赖指实际可调用的交付。仅缺现场证据时可以继续不受影响的工作，不能跳过缺失的语义、授权或事务保护。首次执行登记真实基线，无需为了领取卡片提交。根 README 只随实际产品行为更新。
3. 每张卡 3 个主编号。设计稿 A1–D3 对应 M8A-01 至 M8D-03。分支、重测、浏览器流程和原有回归不重复计数。子输入逐项留证。开发快速检查目标为热构建后 90 秒，完整候选验收目标为 10 分钟，含人工约 2 分钟。冷编译、安装与系统级独立监测另计。
4. M6 的 9 项、M7 的 13 项 BLOCKED 均已归档，不重开、不转 PASS。M8 只对本轮实现和证据负责。缺系统级观察则另列 T30 及 M10 交接，不把页面流量观察写成全机无外联。已观察到外联、越权、覆盖、错算或重复入库必须处理，不能移交为单纯缺证。
5. 先核对下文「执行前先保护隐私」「任务卡怎样流转」「归档和重新打开」。回填历史、复测批次和移动原卡的规则沿用。卡内使用仓库根相对路径。归档时只更新上表链接和当前执行提示，设计资料与脚本留在原位。

## M7 已结束 · 私人离线 Dashboard

**2026-12-25，11 张原卡全部归档。** 基线 `8e80a64` 加 M7 工作树。实施清单完成 65/72 项。100 行最终矩阵中 PASS 87、FAIL 0、BLOCKED 13、NOT_RUN 0。M7A–H 为 DONE，M7I–K 保留 BLOCKED。M7 收尾时没有在办卡。

项目负责人于本次收尾明确授权将 M7 的通过项和阻塞项一并归档。该决定只适用于 M7，未满足的现场条件仍按阻塞记录。M6 的九项旧阻塞原样保留。M7 归档时写入、撤销和短时本机编辑留给 M8。

[完整设计决议](../design/M7/PlaytimeAtlas-HTML-Design-Decisions.md) · [原图、数据与设计追踪表](../design/M7/README.md) · [操作与验收手册](../design/M7/VALIDATION.md) · [M6I 接口交接](complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md#m7-接口交接) · [M0 展示边界](../initial_need/06_DASHBOARD_DESIGN.md) · [M0 验收](../initial_need/07_ACCEPTANCE_CRITERIA.md)

[宿主实测](../design/M7/HOST_CHECKS.md) · [Windows 回执核对](../design/M7/VM_RESULTS.md) · [客体验收引导](../design/M7/VM_HANDOFF.md) · [空白回执模板](../../scripts/m7-vm/RECEIPT.md) · [M8 接口交接](complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md#本轮交付与-m8-接口表)

A–H 共 71 项全部通过。I 通过 7 项、J 通过 8 项、K 通过 1 项。客体普通模式最终 Debug、Release 各 44 个目标、397 次执行、326 个唯一全名。V-A 至 V-H 共 8 组通过，作为视觉证据单列。回执前后新增通过的是 M7I-02 与 M7K-08。

### M7 保留的 13 项阻塞

| 原卡编号 | 仍缺证据 |
| --- | --- |
| M7I-01 | 默认常驻偏好开关、两次双击的打开计数和偏好开启后的 --once 组合 |
| M7I-04 | 已有托盘下默认打开与并发命令的单写者联合观察 |
| M7I-06 | 托盘菜单、待确认变化、通知和页面定位的联合实测 |
| M7J-05 | U01 的页面观察通过，尚缺系统级请求尝试和进程归因 |
| M7K-01 | 客体有默认路由，缺断网冷复建和独立监测模式 |
| M7K-02 | Explorer 双击、偏好、自启与监听联合核对 |
| M7K-03 | 桌面暂停、恢复及菜单控制 |
| M7K-04 | 第二台无库无网络客体上的单页复制、时区与更新独立性 |
| M7K-05 | 锁定、中断与仅重建已有实测，缺断网快照下的故障复核 |
| M7K-06 | 纯文本及警示通过，资源外取仍缺独立观察 |
| M7K-07 | 隔离监测基线、正对照、DNS、连接和监听、事件丢失及归因 |
| M7K-09 | GPU 缺测，现场临时数据回收与快照还原未完成 |
| M7K-10 | 原卡、链接、设计归属及交接已核对，现场证据和回收闭环不足 |

### M7 实施约定与归档索引

1. **先核对现状。** M6 于 2026-12-24 经负责人决定提前归档。60/64 项实施，64/73 项通过，另有 9 项阻塞。允许从交接表开始 M7A，不重开 M6，不以旧缺口阻塞无关工作。若新功能直接依赖缺口，记录本次影响和替代证据的边界，缺少的必测证据照实标记。原卡、旧批次与下方九项清单保留原状。
2. **贯彻设计。** 先通读决议，再按资料页的章节和矩阵对应逐项落地。M7 覆盖四页、历史只读、生成发布、正式入口与验证。M8 实施编辑、保存、撤销和短时回环。图 04 的本机编辑下拉框、修改入口和演示文案不能进入离线成品。
3. **按卡实施。** 先 M7A，按下表顺序工作。每张卡必须有真实代码或交付、专项验证、原卡回填、交接和索引更新。先修本卡可修的问题。符合本文通用条件才移动原卡。一次要求完成整阶段时，完成一张继续下一张。对环境阻塞保留可恢复步骤，不伪造后续卡已领取或已验收。
4. **保护隐私。** 仓库中的四张原始界面图、色板和 V01 只有合成内容，专供开发对照。禁止产品加载 `docs/`、携带夹具、内嵌参考截图或用硬编码模拟统计。任何运行样本、私有数据与原始监测附件留在仓库外。程序和报告均不得发起互联网、局域网或回环通信。M6 本机受限命名管道沿用。
5. **覆盖进度。** 每个 UI 卡均要实际打开生成物并与原图对照，运行相应数据与导航用例。M7H 前在测试宿主生成，M7I 统一切换 Windows 正式入口，M7J 固化验收工具，M7K 在 Windows 客体收尾。根 README 的当前行为只在实际接入后更新。不得按卡片计划预宣称已实现。

| 卡号 | 原卡 | 前置 | 清单 | 矩阵 | 状态 |
| --- | --- | --- | ---: | ---: | --- |
| M7A | [同一提交版本的报告数据](complete_tasks/M7A_REPORT_SNAPSHOT.md) | M6I 专项归档 | 7 | 9 | DONE |
| M7B | [时间并集与游戏统计](complete_tasks/M7B_INTERVALS_AND_ANALYTICS.md) | M7A | 7 | 11 | DONE |
| M7C | [单文件生成器、导航和只读边界](complete_tasks/M7C_OFFLINE_SHELL.md) | M7B | 6 | 8 | DONE |
| M7D | [周概览与绿色活动热力图](complete_tasks/M7D_OVERVIEW.md) | M7C | 6 | 8 | DONE |
| M7E | [活动日历与单款游戏分析](complete_tasks/M7E_CALENDAR_AND_GAME_ANALYSIS.md) | M7D | 6 | 9 | DONE |
| M7F | [场次记录、游戏档案与只读修订史](complete_tasks/M7F_SESSION_ARCHIVE.md) | M7E | 6 | 9 | DONE |
| M7G | [外观设置、可读性与动态光影](complete_tasks/M7G_FLUENT_APPEARANCE.md) | M7F | 7 | 9 | DONE |
| M7H | [快照发布、失败保全与重建](complete_tasks/M7H_ATOMIC_REPORT_PUBLISH.md) | M7G | 6 | 8 | DONE |
| M7I | [正式入口、单写者与托盘联动](complete_tasks/M7I_PRODUCT_ENTRY_AND_TRAY.md) | M7H | 7 | 10 | BLOCKED |
| M7J | [自动化回归与视觉对照](complete_tasks/M7J_AUTOMATED_ACCEPTANCE.md) | M7I | 7 | 9 | BLOCKED |
| M7K | [Windows 离线验收与 M8 交接](complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md) | M7A–M7J | 7 | 10 | BLOCKED |

### M7 每卡共同检查

从仓库根复核现有指令、M0 对应章节和上游实际接口。首行登记真实 HEAD 及已有改动。工程默认可按实测调整并说明等价性。当前索引靠后的 M1–M6 实施说明属于历史，入口行为以真实代码和本阶段交付进度为准。

```powershell
git rev-parse --short HEAD
git status --short --untracked-files=all
git diff
git diff --cached
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
git diff --check
git diff --cached --check
```

在已备好离线依赖的隔离环境逐条执行，逐条核对退出码。修改发行入口前先同步隔离旧测试，单改 LOCALAPPDATA 无法隔离 Steam 自动发现。未准备好安全环境时先做可独立执行的静态和注入检查。卡内专项名称由实现登记，完整命令、测试目标、确切发现数和结果必须回填。设计资料固定在 `docs/design/M7/`，不跟随任务卡移动。M7J 新增的验证脚本不在基线中。清单检查新增及未追踪文件，禁止真实数据、绝对私人路径和外部加载。归档后卡内仓库根相对路径不变，只改索引活动链接。

## M6 已归档，下一阶段为 M7

**2026-12-24 结束 M6 虚拟机验收。** 九张原卡均已归档。实施清单完成 60/64 项，余下 4 项注明阻塞。73 行最终矩阵为 PASS 64、FAIL 0、BLOCKED 9、NOT_RUN 0。历史失败与复测分开保留。宿主离线回归 Debug 和 Release 各通过 371 项，另有 15 项临时专项通过。

本轮按项目负责人决定，M6 的通过项和阻塞项一并归档。全部通过的卡标为 `DONE`，仍有缺口的卡保留 `BLOCKED`。本次归档不代表全项验收通过或具备完整发布条件，其他里程碑仍沿用下方通用流程。

| 卡号 | 已归档原卡 | 依赖 | 本卡交付 | PASS | BLOCKED | 状态 |
| --- | --- | --- | --- | ---: | ---: | --- |
| M6A | [常驻宿主与生命周期](complete_tasks/M6A_RESIDENT_LIFECYCLE.md) | M5I | 定义启动、串行工作、取消、状态发布和模式边界 | 6 | 1 | BLOCKED |
| M6B | [单实例与本机命令转发](complete_tasks/M6B_SINGLE_INSTANCE_AND_IPC.md) | M6A | 按用户及数据目录选出唯一写入实例，限制本机 IPC | 6 | 2 | BLOCKED |
| M6C | [Steam 日志目录异步监听](complete_tasks/M6C_DIRECTORY_WATCHER.md) | M6B | 处理追加、轮换、丢通知、目录失效和取消竞态 | 8 | 0 | DONE |
| M6D | [实时进程观察与恢复接入](complete_tasks/M6D_LIVE_PROCESS_AND_RECOVERY.md) | M6C | 保持可信进程句柄，无新日志时由退出信号唤醒恢复 | 8 | 0 | DONE |
| M6E | [同步调度、暂停与唤醒](complete_tasks/M6E_SYNC_PAUSE_AND_RESUME.md) | M6D | 合并通知、分批补读、恢复重核，停止时保护未闭合场次 | 8 | 0 | DONE |
| M6F | [Win32 托盘与用户操作](complete_tasks/M6F_WIN32_TRAY_AND_COMMANDS.md) | M6E | 实现图标、菜单、状态提示、Shell 重建与安全退出 | 7 | 1 | BLOCKED |
| M6G | [本机偏好与登录自启](complete_tasks/M6G_PREFERENCES_AND_AUTOSTART.md) | M6F | 独立管理默认常驻和当前用户自启，可核对、可撤销 | 6 | 2 | BLOCKED |
| M6H | [正式入口与端到端验证](complete_tasks/M6H_PRODUCT_ENTRY_AND_INTEGRATION.md) | M6G | 启用正式 `--tray`，迁移旧断言，验证真实进程与数据结果 | 9 | 0 | DONE |
| M6I | [Windows 验收与 M7 交接](complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md) | M6A–M6H | 离线回归、桌面操作、资源测量和独立网络观察 | 6 | 3 | BLOCKED |

### 保留的 9 项阻塞

| 验收项 | 已有证据和缺少的条件 |
| --- | --- |
| M6A-07 | Windows 回归通过。非 Windows 目标缺标准库，交叉检查退出 101。 |
| M6B-03、M6B-04 | 缺同用户第二个交互会话与另一普通账户的定向拒绝测试。 |
| M6F-03 | 宿主未展示的菜单可响应，缺真实桌面同步繁忙期间的暂停与退出操作。 |
| M6G-02、M6G-05 | M5 旧库、错误封装、移位与登记冲突已测。另一用户解封拒绝和实际外部禁用策略缺独立环境。 |
| M6I-04、M6I-05 | 已测任务栏重建，缺跨用户与会话、部署内部监听数及 R3 真实登录启闭闭环。R2 登录记录保留。 |
| M6I-07 | R3 预热 5 分钟后测量 30 分钟，空闲 CPU 0.00065%，私有工作集均值 0.952 MB、峰值 1.937 MB。5 条跟踪事件未归因，GPU 和负载遥测不完整。 |

### M7 交接

M7 卡片已登记于页首。可从 [M6I 接口表](complete_tasks/M6I_WINDOWS_VM_ACCEPTANCE.md#m7-接口交接) 和 [根 README](../../README.md) 了解当前行为。M7 接入默认一次同步、`--once` 与 `--report`，沿用常驻单写者和显式参数优先级。以同一已提交版本生成离线 HTML，分别展示正式、估算和未知区间。同卷原子替换，失败保留旧报告，重试不重复写业务数据。编辑留给 M8，长期负载与发布验证留给 M9–M10。

### M6 的运行约定

以 `23e441d316ed` 的 M5 完成快照核对接口。M5 九张卡、74 项矩阵均已归档通过，M5I 记录 Debug 与 Release 各 312 项。先读 [M5I 交接](complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md) 和 [M5H 原生演练](complete_tasks/M5H_WINDOWS_VM_SCENARIOS.md)。主要依据为 [里程碑](../initial_need/00_PROJECT_PROPOSAL.md)、[运行约定](../initial_need/02_SYSTEM_ARCHITECTURE.md)、[采集规则](../initial_need/03_DATA_COLLECTION_RULES.md)、[存储](../initial_need/04_DATABASE_DESIGN.md)、[恢复](../initial_need/05_SESSION_RECOVERY.md) 和 [Windows 验收](../initial_need/07_ACCEPTANCE_CRITERIA.md)。

1. **入口分阶段开放。** M6A–G 在隔离宿主接通真实业务模块。M6H 一次性启用正式 `--tray` 并迁移旧的立即退出断言。M6I 在交互式 Windows 客体核验真实发行程序。首实例运行至用户退出，重复实例确认后退出，不新建图标、监听器和写入者。
2. **默认不自启。** 用户可以分别选择“无参数时默认常驻”和“登录时启动”。两者初始均为关。默认常驻开启后，双击等同 `--tray`。显式参数优先。未开启的默认双击、`--once`、`--report`、`--dashboard` 暂保留退出 3，报告和编辑随 M7、M8 接入。`--verify` 仍只读，`--version` 不查库。
3. **保留时间证据。** 日志目录变化、可信进程退出和唤醒分别触发串行核对。通知条数不代表场次数，业务结果和进度同一事务。重点复测长空闲后首次绑定、没有新日志的游戏退出、监听失效后的轮换和迟到证据。不能降低 M5 身份保护来提高成功率。
4. **可控的暂停和退出。** 本轮工程默认暂停只持续到继续或本次常驻退出。暂停确认后不再实时采集，继续时补读仍保留的两代日志，缺口照实标注。重复启动和系统唤醒不解除暂停。退出不写假终点，也不终止游戏。
5. **隐私与状态。** 只显示必要的本机状态和待核对计数，不展示用户游戏、路径或账号。设置用加密库的既有字段，登录登记只在用户明确开启后操作当前用户。普通采集不启动浏览器、编辑服务器、回环服务或网络监听。打开本机数据目录须由用户主动触发。

### 验证范围

| M0 用例 | M6 重点证据 | 后续仍需验收 |
| --- | --- | --- |
| T01–T02、T07–T13、T31 | 真实通知与进程信号、补读、睡眠、身份与异常处理。复用 M5 恢复结论，受影响场景重测 | 长期真实负载与发布环境 |
| T20 | Release 启用监听的 5 分钟预热与 30 分钟空闲测量，连续单场及频繁切换 | M9–M10 长周期与报告负载 |
| T21 | 多进程竞争、重复托盘和同步命令、实际写入串行化、跨用户拒绝 | 按需报告、编辑与常驻同时运行 |
| T26、T30 | 来源只读、输出脱敏、断网与隔离网络独立观察、本机 IPC | HTML 与显式本机编辑 |
| T32 | 菜单暂停补读、偏好、自启的两次登录、彻底退出 | 正式一次性报告刷新流程 |

### M6 实施与验证依据

本文和任务卡中，P 指上一份日志 `gameprocess_log.previous.txt`，C 指当前日志 `gameprocess_log.txt`。两份文件位于同一个目录。“已确认偏移”指已随业务结果提交的字节位置，文件末尾未写完的行不计入其中。

- 先阅读下方隐私及任务流转规则。常规测试使用合成 XXGame、独立来源和数据库根、受控进程、注册表替身或专用测试子键。禁止探测开发机的个人 Steam 或生产库。修改 `LOCALAPPDATA` 只能隔离应用数据，不能隔离 Steam 注册表发现。真实桌面和登录实测使用无个人数据的可还原 Windows 11 x64 普通账户。
- 业务实现放入 `src/`，夹具、故障关卡和测试驱动仅进入测试目标。复用当前 Win32、M3 受限写入与 M5 恢复接口。任何新增依赖记录必要性、版本、许可证、锁文件及离线准备。若增加图标资源，须为原创或有明确可再分发依据，记录来源和构建方法。
- 每卡从仓库根执行下列共同检查与卡内专项命令。M6H 正式入口切换时先同步修改旧测试，避免旧命令无边界等待。M6I 复核当前候选及旧脚本。任何自动组不得注销、重启、休眠、结束系统外壳或修改真实自启项。
- 每一行分别回填真实批次、命令、输入类别、观察值和状态。分别统计 Rust 测试函数、矩阵验收项和人工场景的数量。原生 Windows 证据、注入测试和手工观察不能混写。失败保留复测记录，缺平台能力时完成可独立执行部分，不得用模拟结果冒充原生通过。
- 更新索引与根 README 时写清当前可用能力和限制。旧阶段的命令约定仅作历史记录，当前行为以 M6 及实际接入进度为准。M6I 现场记录仍有缺口，本轮收尾按页首决定归档。

```powershell
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
```

## M5 实施顺序

**M5 已验收通过，M5A–M5I 九张卡均已归档。** 63 项实施检查已完成，74 项矩阵全部通过。五组客体现场演练、断网冷复建及隔离网络独立监测均有实测记录。M6 的恢复接口及验证边界见 [M5I 验收与交接](complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md)。

当前参考快照为 `a2f85e706a42`。M4 九张卡均已归档，75 项矩阵记录为通过。先读 [M4I 交接](complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md)，再按当前工作树实施，不回退用户后续改动。依据 [M0 实施顺序](../initial_need/00_PROJECT_PROPOSAL.md)、[采集和计时](../initial_need/03_DATA_COLLECTION_RULES.md)、[数据库约束](../initial_need/04_DATABASE_DESIGN.md)、[异常恢复规则](../initial_need/05_SESSION_RECOVERY.md) 与 [Windows 验收计划](../initial_need/07_ACCEPTANCE_CRITERIA.md)。

| 卡号 | 任务卡 | 依赖 | 本卡交付 | 状态 |
| --- | --- | --- | --- | --- |
| M5A | [恢复判定与标准样例](complete_tasks/M5A_RECOVERY_RULES_AND_CASES.md) | M4I | 用固定证据分别判断完整性、结束原因、可信度和计时资格 | DONE |
| M5B | [进程身份与退出时间](complete_tasks/M5B_PROCESS_IDENTITY_AND_EXIT.md) | M5A | 以受控子进程验证存活、实例复用、退出和句柄释放 | DONE |
| M5C | [Windows 事件只读查询](complete_tasks/M5C_WINDOWS_EVENT_READER.md) | M5B | 在限定窗口读取应用与系统线索，区分缺失、拒绝和不匹配 | DONE |
| M5D | [场次与多来源证据核对](complete_tasks/M5D_SESSION_RECONCILIATION.md) | M5C | 接入 M4 配对，处理多进程、启动边界、迟到证据与冲突 | DONE |
| M5E | [恢复提交与修正建议](complete_tasks/M5E_ATOMIC_RECOVERY_AND_SUGGESTIONS.md) | M5D | 无新日志也可安全收尾，归档后只追加建议并保护人工决定 | DONE |
| M5F | [恢复流程集成与统计](complete_tasks/M5F_RECOVERY_PIPELINE.md) | M5E | 真实日志格式、进程、加密库、重开与生效统计联验 | DONE |
| M5G | [中断、重放与故障注入](complete_tasks/M5G_INTERRUPTION_AND_REPLAY.md) | M5F | 在写入边界中断测试进程，核对恢复、隐私与并发一致性 | DONE |
| M5H | [Windows 虚拟机异常实测](complete_tasks/M5H_WINDOWS_VM_SCENARIOS.md) | M5G | 分阶段演练应用崩溃、写入器退出、正常重启、客体断电与睡眠恢复 | DONE |
| M5I | [离线验收与 M6 交接](complete_tasks/M5I_WINDOWS_VM_ACCEPTANCE.md) | M5A–M5H | 统一脚本、全量回归、独立监测、原生证据与接口交接 | DONE |

### 异常恢复怎么验

用同一套场景编号分别记录“驱动器掌握的真实过程”“程序实际可见的证据”“允许得出的结论”。只把第二部分交给业务逻辑。每组都应能用相反输入验证。例如 R02 去掉最后一个实例的退出证据后，程序必须停止给出确定终点。R14 的两个真实结束相隔两小时，程序所见完全相同，输出也应相同。

| 层次 | 谁制造输入 | 独立参照与主要风险 | 对应 M0 |
| --- | --- | --- | --- |
| 固定时间与证据组合 | M5A 的 14 组可复算样例 | 独立手算，验证时长和原因可以各自确定或未知 | T07–T10、T17、T31 |
| 原生进程与事件 | M5B、C 的受控子进程和 Windows 只读接口 | 父进程独立持有创建句柄，另查目标事件。验证 PID 复用、访问失败、同号不同来源 | T02、T07、T08、T31 |
| 业务与存储 | M5D–G 的双日志、真实加密库、独立重开及写入关卡 | 核对版本、候选、open、游标和正式并集，检查重放和混合状态 | T11–T13、T16–T18、T24–T26 |
| 客体现场 | M5H 的五组隔离演练 | 受控崩溃、模拟写入器退出、客体正常重启、意外断电和实际睡眠 | T07–T10 |
| 综合验收 | M5I 的离线脚本与独立观察 | 对照工具有效，证据可归属，失败和未执行项如实保留 | T20、T25、T26、T30 的本阶段范围 |

**建议提前准备虚拟机。** 先用 `powercfg /a` 查看客体支持的睡眠状态。用普通账户、无个人数据的可丢弃客体和专属合成库，提前准备能在断网环境复建的工具。M5H 的真实电源动作与日常回归分开。普通测试和正式程序均不得执行关机、重启、挂起或整机故障注入。操作者只在确认目标与布置回执后操作隔离客体。无条件完成某项时，保留缺口并继续能独立执行的验证，包括 M5I 脚本和自动部分。

### M5 交付边界

1. **历史和现场分别判断。** 只有事先持有且身份可信的进程句柄，或其他独立可靠证据，才能用于补结束。重新打开程序时，不得通过当前同号进程推断旧实例的结局。仅 EOF、查询被拒、写入器停止或下一次开机均不提供游戏结束时刻。
2. **首次归档与后到证据分开。** 先核对 Steam，再核对进程，按需查询 Windows 事件。V0 前可在可靠证据支持下恢复，V0 后只追加建议。若有用户修正，建议以最新成功版本为基准。待确认、拒绝、已接受、已过期均可辨。无证据不猜，归档历史不改写。
3. **关注两个事务边界。** 无新日志时允许验证既有 open 后安全补足，游标不得前移。新日志只产生建议时，观察、建议、进度和回执同一事务。多解或无法表达的输入保留可续读位置，不能为了跑通后续测试吞掉记录。
4. **入口与后续工作。** 延续 M4 的库接口与隔离宿主，正式 CLI 仍仅开放 `--version` 和只读 `--verify`。M6 接入实际目录通知、托盘、自启及实例协调。M7–M8 实现报告和编辑，M9–M10 承担长期资源和完整发布验收。不得用 M5 局部测试提前判定整条产品用例已通过。

### M5 每卡共同要求

- 按下方隐私和归档规则领取原卡。示例沿用 XXGame，PID、标识、时间和路径全部独立构造。输入日志仅由测试驱动器写入。测试使用明确隔离目录，不回退到真实 Steam 或个人库。数据库、封装、事务文件、捕获和工具缓存保留在仓库外。
- 保持生产逻辑在 `src/`。替身、私有答案、故障钩子、自动控制协议只进入测试目标。优先复用已有夹具、Windows 接口和离线依赖。新增依赖注明版本、用途、许可、锁文件变化及离线准备方式。产品不得常驻扫描整个进程或事件列表，不得提权和开启网络服务。
- 每卡执行下面的共同检查和卡内专项命令。沿用根 README 及 M4I 的工具链和离线复建方式。Windows 行为必须在对应平台验证。固定场景、真实进程、真实系统事件、数据库故障和客体电源动作分开记录，不能相互代替。
- 每个矩阵编号是一个验收项，和 Rust 函数数、场景数、重跑次数分开统计。补全批次、实测输入分类、时刻或秒数、状态、版本、游标、错误与重测记录。只回填脱敏事实，禁止复制事件正文、命令行、个人路径、原始跟踪、转储或测试控制令牌。
- 受限场景写清已通过部分、尚缺的实际证据和继续命令。不能因“没有生成事件”“没有睡眠支持”或“远程不可达”误判通过。M5I 的脚本通过仅说明自动部分成功。九张原卡全部验收并归档后再写 M5 通过。

```powershell
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
```

## M4 实施顺序

**M4 已通过 Windows 11 x64 虚拟机验收，九张任务卡均已归档。** 合成日志的首次导入、分批续读、退出重开和重复扫描得到了相同的有效场次与时长，手算和独立逐秒对照一致。M5 接口与限制见 [M4I 验收与交接](complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md)。

M4A–M4I 共 75 项矩阵验收通过。客体冷复建、断网续跑和隔离观察均已完成。完成恢复后，Debug 与 Release 每种构建均通过 231 项测试，独立观察到的 460 个目标关联进程均有完整启停证据，目标网络事件为 0。

起点为 `0a22d0ad608a` 的 M3 完成快照。M4 共九张卡、57 项实施检查和 75 项矩阵验收。九张 M3 卡已归档，71 项矩阵记录为通过。先读 [M3I 交接](complete_tasks/M3I_WINDOWS_VM_ACCEPTANCE.md)，执行时保留当前工作树的后续改动。业务依据见 [产品需求](../initial_need/01_PRODUCT_REQUIREMENTS.md)、[采集与计时](../initial_need/03_DATA_COLLECTION_RULES.md)、[存储规则](../initial_need/04_DATABASE_DESIGN.md)、[场次边界](../initial_need/05_SESSION_RECOVERY.md) 和 [验收计划](../initial_need/07_ACCEPTANCE_CRITERIA.md)。

| 卡号 | 任务卡 | 依赖 | 本卡交付 | 状态 |
| --- | --- | --- | --- | --- |
| M4A | [时间端点与夏令时消歧](complete_tasks/M4A_TIME_CONTEXT_AND_DST.md) | M3I | 从当地时间得到可核实的 UTC 或明确的待确认状态 | DONE |
| M4B | [多进程场次识别](complete_tasks/M4B_SESSION_BOUNDARIES.md) | M4A | 按来源顺序配对，区分明确结束、候选终点和冲突 | DONE |
| M4C | [断点续接与场次提交](complete_tasks/M4C_SESSION_CONTINUITY_AND_COMMIT.md) | M4B | 稳定身份、延迟收尾、轮换待审和原子写入 | DONE |
| M4D | [生效版本与计入资格](complete_tasks/M4D_EFFECTIVE_SESSION_SNAPSHOT.md) | M4C | 一致读取修正、排除和运行状态，说明每场计时依据 | DONE |
| M4E | [区间并集与筛选](complete_tasks/M4E_INTERVAL_UNION_AND_FILTERS.md) | M4D | 分别计算单游戏与全局时长，保留短场次和真实间隙 | DONE |
| M4F | [当地分日与跨时区归属](complete_tasks/M4F_LOCAL_DAY_ALLOCATION.md) | M4E | 按历史日期裁切，单列归属不确定的时长并核对总量 | DONE |
| M4G | [采集到统计的完整流程](complete_tasks/M4G_COLLECTION_TO_STATISTICS.md) | M4F | 用真实双日志、加密库和重开查询验证一轮同步 | DONE |
| M4H | [手算样例与独立对照测试](complete_tasks/M4H_GOLDEN_AND_DIFFERENTIAL_TESTS.md) | M4G | 逐秒核对并行、分日、分批、回放及版本变化 | DONE |
| M4I | [Windows 虚拟机验收与 M5 交接](complete_tasks/M4I_WINDOWS_VM_ACCEPTANCE.md) | M4A–M4H | 离线回归、独立监测、证据复核与恢复接口交接 | DONE |

### M4 交付边界

1. **从观察到真实结果。** 复用 M2 的上一代 P 和当前代 C 读取顺序、M3 的加密事务与请求回执。生产库逻辑自动生成场次。验证用专属合成根，禁止向真实用户库推进进度。手填场次只能验证局部契约，M4G 必须贯穿实际读取、配对、提交和查询。
2. **先判断能否计时。** 一条完整场次可能仍无可靠 UTC。保留现场当地值和未知原因。只有符合 REC-02 的生效版本可进入正式合计。未知、估算、暂计与真实零秒各自可辨。单凭 EOF 无法证明仍在运行或异常退出。
3. **时长可复算。** 对每个应用和全局分别计算 UTC 半开区间并集。短场隐藏只影响显示，排除和修正重算并集。按历史当地日切分。各日已分配之和加未分配量必须等于同一范围的正式总量。
4. **本轮的工程默认值。** 缺少独立结束证据的末次 Stop 留作候选。不同游戏对同一 UTC 片段给出矛盾日期时，全局只计一次并单列归属。沿用 [运行约定](../initial_need/02_SYSTEM_ARCHITECTURE.md)，M4 由库接口与隔离测试宿主调用，不提前开放还需要刷新报告的 `--once`。正式入口仍只接通 `--version` 和只读 `--verify`。
5. **后续工作。** M5 接入进程与系统证据、推断恢复和建议，M6 做监听、托盘与实例协调，M7–M8 做报告和编辑，M9–M10 做长期及发布验收。保留 M1–M3 的已验收行为。M4 验收完成，交接以 M4I 和归档记录为准。

### M4 用例对应

| M0 用例 | 本阶段证据 | 留待后续的部分 |
| --- | --- | --- |
| T01–T02、T11–T13、T23 | M4B、C、G、H 的配对、覆盖、重放、身份与去重 | 监听丢通知、真实安装变化与完整交互 |
| T03–T06、T14–T15 | M4A、D、E、F、H 的手算、边界和独立对照 | 报告筛选、人工显示与查看环境验证 |
| T07–T10、T31 | M4B、D 的结束原因与时间资格分离、证据不足处理 | 真实进程、Windows 事件、关机与睡眠恢复 |
| T16–T18、T24–T26、T30 | M4C、D、G、I 的版本、建议接受前后的计时、原子性、隐私与离线检查 | 新恢复策略、完整编辑和页面网络验收 |
| T20、T22 | M4H、I 的有界对照与资源记录 | 十年数据、常驻性能和完整报告规模 |

### M4 每卡共同要求

- 开工先看下方隐私与任务流转规则。仅使用独立合成的 XXGame 数据，复用 `tests/support/fixtures.rs` 及隔离哨兵。来源、应用数据根和捕获目录相互隔离，均在仓库外。给定夹具路径失败时不得回退到开发机数据。测试前后核查文件集合与内容。
- 保持正式逻辑在 `src/`，测试驱动器、时钟替身与故障注入仅用于测试。沿用 M3 的密钥、加密、授权、只追加保护和最小留存约束。不得引入逐行事件表、明文旁路或真实来源副本。新增依赖须说明用途、版本、许可、锁文件变动和离线准备。
- 从仓库根执行下列共同检查，再执行本卡的专项命令与矩阵。M4A–H 各新增一个专项目标，M4I 负责整体验收。使用根 README 与 M3A 的 Windows 工具链和离线依赖。非 Windows 检查只证明实际覆盖的项目，不能替代原生行为。
- 每个矩阵编号是一个验收项，和 Rust 测试函数数目分别统计。回填输入、实测数、命令、测试名、退出状态与批次。多组输入逐组写明。失败、阻塞、复测不得抹去。证据仅保留脱敏结果，不得把预期值复制成测试结果。
- 允许在客体直接运行核验过的离线包。宿主无法直连时先完成能独立验证的工作，列明需要客体执行的命令和实际缺口。没有实测证据时保持活动卡，不提前归档。

```powershell
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
```

## M3 实施顺序

**M3 已通过 Windows 11 x64 虚拟机验收，九张任务卡均已归档。** 离线复建、跨账户原生验证、独立观察和下一阶段的接口条件见 [M3I 验收与交接](complete_tasks/M3I_WINDOWS_VM_ACCEPTANCE.md)。实施基线见 [数据库设计](../initial_need/04_DATABASE_DESIGN.md)、[运行约定](../initial_need/02_SYSTEM_ARCHITECTURE.md) 和 [Windows 验收计划](../initial_need/07_ACCEPTANCE_CRITERIA.md)。

| 卡号 | 任务卡 | 依赖 | 本卡交付 | 状态 |
| --- | --- | --- | --- | --- |
| M3A | [SQLCipher 构建与连接核验](complete_tasks/M3A_SQLCIPHER_BUILD_AND_CONNECTIONS.md) | M2G | 锁定 Windows 构建，验证真实加密与连接配置 | DONE |
| M3B | [当前用户密钥与数据库初始化](complete_tasks/M3B_DPAPI_AND_DATABASE_BOOTSTRAP.md) | M3A | DPAPI、权限、首建竞态与半成品保护 | DONE |
| M3C | [库结构、兼容性与最小留存](complete_tasks/M3C_SCHEMA_AND_DATA_CONTRACTS.md) | M3B | 表、索引、类型往返、版本与拒绝策略 | DONE |
| M3D | [只追加历史、修正与请求去重](complete_tasks/M3D_APPEND_ONLY_HISTORY.md) | M3C | V0 与修正链、建议、撤销、并发冲突 | DONE |
| M3E | [游标编码与未闭合状态](complete_tasks/M3E_CURSOR_AND_RUNTIME_STATE.md) | M3D | 完整恢复 M2 游标、名称与最小运行状态 | DONE |
| M3F | [单写者与采集批次原子提交](complete_tasks/M3F_ATOMIC_COLLECTION_WRITER.md) | M3E | 结果和进度同一事务，跨进程续读 | DONE |
| M3G | [进程中断、故障恢复与重放](complete_tasks/M3G_CRASH_RECOVERY_AND_REPLAY.md) | M3F | 真实进程中断、重开、失败重试和文件保护 | DONE |
| M3H | [只读核验与正式命令行](complete_tasks/M3H_READ_ONLY_VERIFY.md) | M3G | 正式启用 `--verify`，无修复、无建库 | DONE |
| M3I | [Windows 虚拟机验收与 M4 交接](complete_tasks/M3I_WINDOWS_VM_ACCEPTANCE.md) | M3A–M3H | 离线复建、跨用户、网络与全量回归 | DONE |

### M3 交付边界

**最重要的验收条件**　重新打开数据库时，每个已确认的读取位置都必须有对应的、已经提交的业务结果或可继续处理的最小状态。中断后只允许整批旧状态或整批新状态。密钥、版本或完整性异常时保护原文件。归档历史和用户修正始终只追加。

- 以 M0 的 DB-01 至 DB-04 为准。工程默认采用 SQLCipher 和当前 Windows 用户的 DPAPI。M3A 以实际 Windows 构建和运行结果锁定绑定及依赖。禁止自制加密、静默切到普通 SQLite 或自动清库。
- M2 的 `PreparedCollection::accept` 只返回内存中的候选结果。M3F 才负责提交。M3 用显式提供的合成业务结果验证存储，不把原始观察逐条入库。没有 M4 的场次处理结果时，不允许对真实用户的采集进度作永久确认。
- 对时间信息，M3 负责保存原始字段与版本。M4 再实现正式场次及统计，M5 处理恢复判断，M6 处理托盘及完整实例协调，M7–M8 处理报告和交互。M3 的单写者保护数据库提交，不代替 M6 的实例命令转发。
- M3H 按既有参数表接通 `--verify`。仅核验已存在的当前用户库。无参数和 `--once`、`--tray`、`--report`、`--dashboard` 维持退出 3。没有创建生产库的临时命令，不提供导出密钥、执行 SQL 或注入故障的正式接口。
- 九张卡全部通过并归档，M3I 在同一候选实现上复核 Windows 证据后才能写“M3 通过”。存储子项的成功不能替代计时、真实恢复、浏览器编辑或完整发布验收。

### M3 每卡共同要求

1. 遵循下方任务流转及隐私规则。只在专用本地临时目录和可还原的 Windows 11 x64 虚拟机内使用合成数据。复用现有夹具、哨兵与快照，存储测试另建专属数据根。比较前后内容与相对文件集合，只回填分类和计数。
2. 数据库、封装、事务日志、崩溃夹具、原始跟踪和依赖缓存均放在仓库外。私密值不得进入参数、环境变量、SQL 跟踪、错误、调试格式、截图或回填。公开报告只保留版本、设置读回、计数、退出码及去标识证据。不在普通用户测试中提升应用权限。
3. 使用真实加密文件验证存储。内存替身只用于限定的故障注入或模拟后续业务输入。覆盖同进程重开、独立进程重开和适用的跨用户场景。不得让清理代码代替数据库引擎处理事务日志。关闭连接后可由测试驱动器回收其自有、已核对的整个夹具。
4. 开发准备和运行验收分开。M3A 先准备、锁定依赖与 Windows 原生构建工具。每卡在仓库根执行以下回归和卡内专项测试，记录命令、批次、实际数、失败和跳过。新测试名以卡内为默认，调整时同步后续卡片和验证脚本。
5. 沿用 M2 的离线虚拟机验证方式。宿主直连不可用时可在客体运行核对过的离线包并回填脱敏摘要，无需把远程连接作为产品依赖。测试者需要切换会话或监测环境时，先完成其余可独立执行的项目。

```powershell
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
```

## M2 实施顺序

下列 M2 要求保留作归档依据。M3 的依赖和正式命令行为以本页 M3 条目及 M3H 为准。

**M2 已通过，七张任务卡均已归档。** 本轮基于 `91eb0823a907` 的 M1 完成快照。断网回归、反向验证和独立 ETW 监测见 [M2G 验收与交接](complete_tasks/M2G_WINDOWS_VM_ACCEPTANCE.md)。实现基线见 [采集规则](../initial_need/03_DATA_COLLECTION_RULES.md)、[产品需求](../initial_need/01_PRODUCT_REQUIREMENTS.md)和 [M1E 交接](complete_tasks/M1E_WINDOWS_VM_ACCEPTANCE.md)。

| 卡号 | 任务卡 | 依赖 | 本卡交付 | 状态 |
| --- | --- | --- | --- | --- |
| M2A | [日志格式核对与事件解析](complete_tasks/M2A_LOG_FORMAT_AND_EVENTS.md) | M1E | 格式支持表、带尾部字段与不带尾部字段的事件解析 | DONE |
| M2B | [本机 Steam 目录发现](complete_tasks/M2B_LOCAL_STEAM_DISCOVERY.md) | M2A | 本机路径校验、显式目录与注册表候选 | DONE |
| M2C | [双日志只读与完整行边界](complete_tasks/M2C_DUAL_LOG_READER.md) | M2B | 按上一代、当前代顺序读取，处理缺失、并发写入与半行 | DONE |
| M2D | [增量读取、轮换与重放](complete_tasks/M2D_INCREMENTAL_RECONCILIATION.md) | M2C | 内存游标、重新核对、重叠歧义及失败重试 | DONE |
| M2E | [多库发现与应用名称解析](complete_tasks/M2E_LIBRARY_AND_APP_NAMES.md) | M2D | VDF、ACF、同名异 ID、卸载与名称回退 | DONE |
| M2F | [采集流程集成与提交边界](complete_tasks/M2F_COLLECTION_PIPELINE.md) | M2E | 共享采集器、内存接收方、失败回滚与可复现实例 | DONE |
| M2G | [Windows 虚拟机验收与 M3 交接](complete_tasks/M2G_WINDOWS_VM_ACCEPTANCE.md) | M2A–M2F | 离线回归、只读与网络证据、存储接口交接 | DONE |

**交付目标**　同一套 Rust 采集代码从本机来源读出按顺序排列的结构化观察，输出各文件覆盖情况、候选读取位置和名称解析结果。能用隔离数据反复验证，遇到不确定的重叠或数据缺口能说明原因。七张卡全部通过并归档、M2G 留下可复现结论后才转 M3。

**阶段边界**　以下是本阶段的工程默认值。M2 通过库接口和测试宿主运行实际采集逻辑。暂用内存接收方验证提交与拒绝，进程结束后不保存进度。M3 再把已接受的结构化结果、未闭合状态及游标放进同一加密事务。M4–M5 再判断场次、时长、时区和异常。正式程序沿用 M1 的参数与退出约定，`--once` 暂不宣称同步和刷新报告成功。不加调试命令、后台服务、明文状态文件或真实目录自动扫描测试。

**每卡共同要求**

- 复用 `tests/support/fixtures.rs` 的 `Fixture::new`、`Scenario`、`advance` 和 `tests/support/sandbox.rs` 的快照、哨兵及清理。F00–F07 保留原断言。新场景独立生成，测试从不默认读取开发机 Steam 目录。M1 的 `Probe` 是生命周期测试替身，仅允许共享读且要求当前日志存在，不能直接充当采集器。
- 业务代码放入 `src/`，测试数据与故障注入放在测试目标。优先复用标准库。需要新依赖时记录必要性、版本、许可证、锁文件变化及离线准备方式。不要把安装和下载行为放进运行路径。
- 每卡完成后运行下列共同检查和卡内专项命令，记录环境、命令、退出状态及各目标实际执行数。Windows 行为在普通用户的隔离 Windows 11 x64 环境实测。先准备依赖缓存，断网验收不临时联网补包。前置卡有回归时先修复再交接。
- 不把一次读取的观察条数当作场次数、秒数或产品级 T01–T32 通过证据。区分文件缺失、空、不可读、等待半行、格式未知、历史覆盖不明和本轮没有新增。记录实测数字，不输出个人数据或原生错误正文。

```powershell
cargo fmt --all -- --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --all-targets
```

## M1 实施顺序

依据 [M0 实施顺序](../initial_need/00_PROJECT_PROPOSAL.md) 和 [Windows 虚拟机验收计划](../initial_need/07_ACCEPTANCE_CRITERIA.md) 拆分。初始参照为仓库快照 `84e3cef90e4f`。执行时使用当前工作树，保留用户已有修改，不回退到该快照。

| 卡号 | 任务卡 | 依赖 | 本卡交付 | 状态 |
| --- | --- | --- | --- | --- |
| M1A | [Rust 工程与仓库边界](complete_tasks/M1A_RUST_PROJECT_FOUNDATION.md) | M0 | 可构建的程序、忽略规则、版本查询 | DONE |
| M1B | [Windows 入口与运行模式](complete_tasks/M1B_WINDOWS_ENTRY_AND_MODES.md) | M1A | 无主窗口入口、参数分派、可断言的退出结果 | DONE |
| M1C | [合成数据与隔离目录](complete_tasks/M1C_SYNTHETIC_FIXTURES.md) | M1B | 双日志、多库、半行和隐私夹具，可重复生成与清理 | DONE |
| M1D | [隔离启动与退出](complete_tasks/M1D_ISOLATED_LIFECYCLE.md) | M1C | 一次执行、可停止的常驻骨架、失败路径清理 | DONE |
| M1E | [Windows 虚拟机综合验收](complete_tasks/M1E_WINDOWS_VM_ACCEPTANCE.md) | M1A–M1D | 可重跑的验证脚本、Release 实测、M2 交接结论 | DONE |

**M1 通过，可进入 M2。** 五张卡共 40 项验收通过。重跑自动部分使用 [验证脚本](../../scripts/verify-m1.ps1)，桌面和网络观察步骤及结果见 M1E。

**M1 完成条件**为五张卡均已通过并归档，且普通用户能在 Windows 11 x64 隔离环境复现 M1E 记录的结果。只完成 Rust 编译、只在其他系统跑单测、仅成功查询版本，均不足以验收 M1。

[产品需求](../initial_need/01_PRODUCT_REQUIREMENTS.md) 和 [系统架构](../initial_need/02_SYSTEM_ARCHITECTURE.md) 描述首版目标。M1 交付运行入口、生命周期和测试能力。M2 开始接入真实采集，M3 接入加密存储，M4–M5 处理计时与恢复，M6 接入正式托盘、监听与实例协调，M7–M8 实现报告与编辑。M9–M10 负责可靠性与全流程验收。M1 的合成场景只覆盖 T01–T32 中的部分前置条件，不能据此将整条产品用例记为通过。

## 可直接交给 Codex 的指令

本阶段使用页首「给 Codex 的起始指令」。若只要求执行指定原卡，按指定范围实施和回填。

继续某个里程碑时优先恢复未完卡，然后选择第一张依赖已满足的待办卡。已归档卡用于核对结果。需要重开时按本文的归档和重新打开规则处理。

## 执行前先保护隐私

- 仓库按公开发布处理。游戏示例统一使用 **XXGame**。需要多款游戏时用 `XXGame A`、`XXGame B` 等或代号 A、B、C。ID、路径、账号、时间和事件都要独立构造，不沿用个人记录的对应关系。
- 适用范围包含源代码、注释、测试、文件名、示例、任务回填、报错样例、截图、提交说明和对外交流。不得在仓库中列出真实游戏名、缩写、对应 AppID、可执行文件名或映射表，连禁用词表和反例也用合成占位符。不要把实际原型、个人日志、真实报告或清理前的附件带进工作树。
- 该约定限制开发与公开材料。将来处理用户本机数据时仍按 ID-01 至 ID-05 识别任意游戏，禁止为示例名称写分支或把用户的私人游戏库统一改名。
- 测试只用隔离目录和合成输入。运行产物、密钥、数据库、个人路径、原始跟踪记录及未清理的输出留在仓库外。程序不访问互联网或局域网。M1 至 M7 均不使用回环服务。准备构建依赖与观测应用运行分开进行。
- 开工和收尾分别查看 `git status --short --untracked-files=all`、`git diff`、`git diff --cached`，另查新增文件名和内容。回填只保留相对路径与去标识摘要。不要将未经检查的终端输出直接复制到卡片。发现意外个人数据时停止传播，不抄录具体值，不擅自删除用户文件或改写 Git 历史。

## 任务卡怎样流转

1. **领取。** 阅读仓库现行指令、卡内所列 M0 章节和前置卡的交接结论。检查同一卡号在活动目录和归档目录合计只有一份。记录起始提交及已有改动，将本页与原卡同步改为 `IN_PROGRESS`。
2. **实施。** 依次完成清单，有实际产出再勾选。尊重 M0 已确认约束。卡中的文件布局、命令名称和工程默认值可按实测调整，须在原卡写明理由、等价验证方式并同步后续引用。涉及产品语义或隐私边界的冲突，保留原约束，记录具体待决点。
3. **验证。** 为每轮测试分配卡内唯一批次号，如 `M6A-R01`。填写环境表、命令或操作、输入、实际输出摘要及状态。矩阵中的每行均为本卡必测项，多组输入逐组核对。可共用批次，不能用一句“全部通过”覆盖各行。
4. **处理中断。** 可修复的失败在本卡修复并重测。阻塞时写清已完成部分、缺少的条件、受影响用例及可直接继续的步骤，完成其余独立项后同步 `BLOCKED`。恢复时切回 `IN_PROGRESS`，保留旧结果，在复测记录增加新批次。
5. **收尾。** 核对清单、矩阵、关联回归、隐私检查、变更摘要和交接信息。只有全部必测行在对应最终实现上为 `PASS`，所有必交项已勾选且无阻塞，才可标记 `DONE` 并归档。环境不足不能豁免 Windows 实测。
6. **交接。** 对用户说明本卡编号、实际修改、通过和未测数、已知限制、归档位置及下一卡。未获明确指示时不执行提交、推送、发布或修改远端设置。

| 类别 | 值 | 判定 |
| --- | --- | --- |
| 卡片 | `TODO` / `IN_PROGRESS` / `BLOCKED` / `DONE` | 未开始 / 实施或复测中 / 需要外部条件 / 验收通过并归档 |
| 用例 | `NOT_RUN` | 尚未执行。结束本轮时仍未测须说明原因 |
| 用例 | `PASS` | 有对应实际结果，全部断言满足 |
| 用例 | `FAIL` | 已执行，有断言不满足。保留偏差和修复前记录 |
| 用例 | `BLOCKED` | 已确认受缺失工具、权限、环境或依赖阻塞。写明解除条件 |

批次表中的版本填写测试时的 `git rev-parse --short HEAD`、工作树是否包含未提交修改及相关文件范围。无需为了取提交号先提交。时间带偏移量。环境可引用本卡已有批次并注明差异。适用时记录 Windows 构建、虚拟机配置、时区、Rust/Cargo、构建类型与测试工具。当前里程碑未引入的组件可在环境栏写“未接入”，不可把必测用例写成“不适用”。

## 归档和重新打开

本节为常规流程。M6、M7 和 M8 分别获得了负责人专项归档授权，阻塞卡归档后维持 BLOCKED。维护者另行授权 M10G 以 DEFERRED（暂缓执行）归档，保留 5 项 NOT_RUN，恢复执行时移回原卡。以上例外仅对相应卡片有效。

- `docs/tasks/` 存放本页与活动卡。`docs/tasks/complete_tasks/` 存放已完成的原卡，保留已有归档及目录占位文件。保持文件名、卡号、矩阵编号及历次回填不变。用仓库根相对路径在卡内指向其他文件，避免移动后相对链接失效。
- 下例在仓库根用 PowerShell 归档活动卡。把示例名称替换为本卡原文件名，确认原卡已写完并符合收尾条件。目标已存在时先核对，禁止强制覆盖或再建一份副本。

```powershell
$name = '原卡文件名.md'
$src = Join-Path 'docs/tasks' $name
$dst = Join-Path 'docs/tasks/complete_tasks' $name
if (-not (Test-Path -LiteralPath $src -PathType Leaf)) { throw 'Missing task' }
if (Test-Path -LiteralPath $dst) { throw 'Duplicate task' }
Move-Item -LiteralPath $src -Destination $dst -ErrorAction Stop
```

- 同一轮更新本页对应行、当前卡号及示例指令，链接改为 `complete_tasks/原文件名.md`，状态同步为 `DONE`。检查源文件已移走、目标唯一、索引及其他受影响链接可打开，执行 `git diff --check` 和 `git status --short --untracked-files=all`。不把本页、M0 文档或测试原始附件移入归档。
- 如果复测推翻原通过结论，将受影响的原卡移回活动目录，恢复活动链接，改为 `IN_PROGRESS`，保留旧批次并写明重开原因。标出受影响的下游结论，重跑相关用例后再归档。独立新增需求另建卡。
- 后续里程碑沿用同一目录。新卡使用 `M<数字><字母>_英文短名.md`，登记在对应里程碑表内。至少包含依赖、必读基线、范围与排除项、实施清单、验证方法、带预期和实际值的矩阵、测试批次、复测历史、完成情况及交接。初始状态为 `TODO`，所有用例从 `NOT_RUN` 开始。
