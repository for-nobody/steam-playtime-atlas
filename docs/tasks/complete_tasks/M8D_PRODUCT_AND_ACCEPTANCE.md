# M8D · 正式入口、编辑界面与集成验收

**状态** BLOCKED　·　**归档** 已归档　·　**前置** M8A、M8B、M8C 的实际业务、事务和授权交付　·　**里程碑** M8 本机编辑

**归档决定**　2026-12-25，维护者授权将 M8 通过项与阻塞项一并归档。原卡移入 `docs/tasks/complete_tasks/`，索引已同步。清单仍为 4/5，M8D-01 保留 BLOCKED，M8D-02 和 M8D-03 保留 PASS。T30 单列 BLOCKED。下文保留归档前的批次和恢复计划。后续收到脱敏回执时先核对候选及证据，需重开时按索引流程移回原卡。

从仓库根按 `docs/tasks/README.md` 的 M8 约定领取、验证、回填和归档。同一最终候选复核 12 组。本卡拥有 D1–D3 三行，其余结论回填对应原卡，交叉引用同批次。

## 必读基线与交付边界

- 复核 `docs/design/M8/M8-Local-Editing-Plan.md` 全文与 `docs/design/M8/VALIDATION.md`。读 `docs/initial_need/` 的 02、06、07 T16–19/T21/T23–24/T26–30/T32 相关部分。
- 读 `docs/design/M7/PlaytimeAtlas-HTML-Design-Decisions.md` §二至五、`docs/design/M7/VALIDATION.md` §6、M7K 接口表。打开 `docs/design/M7/figures/03-records.webp` 和 `04-local-edit.webp` 对照。界面从真实数据生成，禁止嵌入参考图。
- 定位 `src/{lib,lifecycle,resident}.rs`、`src/resident/{instance,scheduler,tray}.rs`、`src/report/{app.js,style.css,render.rs,publish.rs}`、`tests/resident_product.rs`、`tests/support/report_publication.rs` 和 `scripts/verify-m1.ps1`。

交付正式 Windows 入口、默认浏览器内的完整编辑流程、提交后刷新、可复用验证入口和 M9/M10 交接。保留 M7 四页、只读旧副本与离线限制。禁止以本卡名义发布、执行长跑或重新验收全部旧阻塞。

## 实施清单

- [x] 先按验收约定排查旧退出码与真实启动风险，再接通 `launch_product` 的 `--dashboard` 和托盘「打开本机编辑」「结束全部编辑」。沿用 Scope、Owner 和受限命名管道，只转固定打开命令，由所有者打开默认浏览器并返回明确结果。独立编辑仅读写已存在的有效库，不触发 Steam 发现。缺库、权限、忙和拉起失败给固定反馈。普通模式不得启动服务，编辑结束后独立进程退出，原托盘继续运行。
- [x] 共用 M7 四页、统计和 Fluent 样式，分别构建无私人数据的编辑外壳与自包含的离线 HTML。展开行提供修改、历史与撤销，按场次和游戏提供建议、排除或恢复及别名操作。支持日期与秒、偏移核对、可空原因。标识编辑模式、有效期与退出。旧文件只有入口说明，无编辑令牌、接口脚本或探测。对照键盘、焦点、输入法、窄窗及减少动画。
- [x] 完成预览、明确确认、提交中、冲突留稿、待核实、已保存、失效与重新进入。编辑后作废旧预览，忽略迟到响应。误点两次只能使用同一请求。冲突须重新读取并确认。失效后停止展示敏感内容，不在本地保存草稿。时间与原因按文本渲染。展示 V0 至最新版本、父版前后值和修改时间，未修订时不显示空历史。
- [x] 在单写者路径提交后重读，更新当前场次、统计、建议、托盘计数、日历及热力图。恢复原选择、日期、分页和焦点，移出筛选时提供定位。通过现有 `Publisher::run` 更新默认报告，禁止旧任务覆盖新版本。发布错误与数据库结果分开，重建只走 `Action::Rebuild` 或等价路径。暂停不恢复采集，不伪造存活证据。
- [ ] 实现 `scripts/verify-m8.ps1` 的 Quick 和 Candidate 两种模式及共用回执校验，按约定执行三条浏览器流程、正式 Release 入口及相关回归。验证空跑与失败传播。同步根 README 中英文当前行为、命令结果、授权及隐私说明。核对 A–D 最终批次、收尾清理与交接。不得将未跑结果标为已验收。

## 验证方法

一台普通用户 Windows 11 x64 隔离客体、一个 Edge 实例即可。测试宿主使用与产品相同的业务和服务，固定时钟只存在于测试宿主。D1 另用实际 Release 程序验证默认浏览器、托盘、IPC 及端口归属。D2、D3 从可见控件操作并独立重读加密库。复用 `m7h_03_locked` 所用的实际拒绝替换条件，不能把普通已打开文件直接当作锁定成功。检查退出后应用自有资源，禁止终止用户其他浏览器或清理其他数据。

## 验证矩阵

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M8D-01 | 同一 Release 候选检查普通启动、独立编辑、已有托盘转发、再次主动打开、暂停中编辑、并发同步、结束全部及退出。缺库和拉起失败另测 | 非编辑模式应用零 TCP 监听，编辑期间仅一个归属正确的 IPv4 回环监听、一个写入者。每次主动打开创建独立授权，IPC 重试不重复拉起。暂停不推进游标。缺库不建库，拉起失败不残留授权，关停符合两种生命周期 | Release 缺库退出 1 且零建库。注入启动器验证拉起失败撤销、固定 IPC 幂等、双标签、暂停写入版号 +1 且双游标不动，独立退出 62 ms，原托盘结束全部 16 ms 后仍暂停。现场 Release 默认浏览器、托盘及完整监听观察缺失 | M8D-R12 | BLOCKED |
| M8D-02 | Edge 实际执行 S321、双标签冲突和跨日移出筛选。用合成特殊字符原因及别名，核对撤销、历史、重查、导航、超时和旧副本。检查允许的请求及禁止的持久化位置 | 数值与 A2、B1 一致，秒级差异可见。取消零写，冲突留稿需重新确认，超时不伪报成功。可定位新日期，原判断与 V0–V3 保留。内容按文本显示，无意外脚本、嵌入或额外资源。离线页零连接，报告、诊断及网页持久存储无授权材料 | Edge 输入 S321 后取消零写，V0–V3、+27900/+15300 秒及待确认 −1，丢回复重查 1 次。双标签 1 秒差异与冲突留稿，重新读取后跨日定位。迟到响应、键盘、中文组合事件、360px、减少动效、别名文本、排除恢复、两项建议、授权重载和过期均符合。旧副本离线，无意外资源和页面持久凭据 | M8D-R12 | PASS |
| M8D-03 | 锁住默认报告后提交，独立核对已提交版本与旧文件。解除占用后仅重建一次。另复用旧任务晚到与暂存恢复测试 | 明示「记录已保存，离线报告尚未更新」。默认旧报告完整，当前界面读到新值。重建后默认报告为最新已提交版，修订、回执、数据版与游标在重建前后不变。旧副本不变，旧任务未反向覆盖 | 拒绝替换的共享锁下已保存且提示离线报告尚未更新。独立重读 5400 秒，旧默认页完好。解锁只重建 1 次，版本、回执、策略、决定和游标均无新增，最新报告与重新渲染一致，复制件未变。m7h_02/03/05 等 8 项通过 | M8D-R12 | PASS |

## 交接要求

按 12 个唯一编号汇总当前候选，分别列产品与测试宿主证据、实际时长、缺口和复跑方法。每个已知问题写出触发条件和责任卡。M9 接收性能、长跑与资源趋势，M10 接收完整集成、T30 系统级证据和发布准备。保留 M6/M7 的历史结论，不推定本阶段获得提前归档授权。

## Codex 回填区

**领取**　2026-12-25，0993f59 加既有 M8 编卡包和前卡工作树。原卡唯一。沿用 M8A 仓库外隔离构建与加密 XXGame 夹具，禁用个人来源。

**实现**　正式入口在 src/lifecycle.rs、src/resident.rs 与 src/resident/{instance,scheduler,tray}.rs。固定打开命令和回执走 Scope/Owner，所有者生成一次性资格并调用系统浏览器。独立所有者不初始化采集。托盘结束全部及退出直接撤销，编辑工作只由同一写入者处理。保存后重读计数并用现有 Publisher 单独发布。复用 src/report/{app.js,render.rs} 的四页与历史，src/report/server/{http.rs,api.rs,editor.js,editor.css} 仅为编辑模式提供网络和控件。新增检查授权的轻量读取和慢连接关停回收，调整未提交请求的冲突校验次序。未增加测试用产品选项、数据库迁移或 C 以外的依赖。

**入口与证据**　scripts/verify-m8.ps1 调用 scripts/m8-verify.cjs。测试宿主见 tests/support/{edit_host,edit_cases,edit_desktop}.rs、tests/report/editor.cjs 和 tests/resident_product.rs。更新 tests/{cli,timing_pipeline,storage_verify,recovery_pipeline}.rs 与 scripts/verify-m1.ps1，保持无宿主和非 Windows 约定。旧有效库同步等待替换为无库负例，独立成功路径仅在限时桌面分支启动。README 的中英文产品说明与 docs/design/M8/VALIDATION.md §7 已同步。

**共享基线**　2026-12-25，澳大利亚布里斯班 +10:00。0993f59 加既有编卡包及 A–D 未提交实现，表内为同一工作树依次修正。Windows 11 x64 build 26300、Rust/Cargo 1.100.1、MSVC 18、SQLCipher 4.21.0、静态 OpenSSL 4.1.0、Node 26.13.1、Playwright 1.62.1 与独立无头 Edge。仓库外 CARGO_HOME、目标、TEMP、LOCALAPPDATA，实际 ACL、DPAPI 和加密 XXGame 合成库。仅在隔离宿主注入明确来源、时钟、启动器和故障，真实程序只用安全的负例和无发现路径。宿主有活动网络，无可核实的断网专用客体。Cargo 离线，Edge 测试配置拒绝外部解析和非预期请求。未运行正式采集或在本机启动默认浏览器、托盘。

为便于复跑，下表 UI 命令为 `cargo test --locked --offline --test timing_snapshot m8d_ -- --nocapture`，Owner 为 `cargo test --locked --offline --test resident_product m8d_ -- --nocapture`（后续新增的 desktop 默认忽略）。Quick 和 Candidate 分别调用 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-m8.ps1 -Mode Quick` 与 `-Mode Candidate`。每个批次结束核对返回值，脚本逐目标输出选择名、实际数量和墙钟时间。

| 批次 | 时间 +10:00 | 候选变化与执行 | 结果、耗时及退出码 |
| --- | --- | --- | --- |
| M8D-R01 | 03:02–04 | 先审 CLI 和测试路径，后接产品。cargo fmt --all，cargo check --locked --offline --all-targets | 11.95 秒，0 |
| M8D-R02 | 03:07–08 | node --check src/report/server/editor.js 和 src/report/app.js，cargo fmt --all，cargo clippy --locked --offline --all-targets -- -D warnings。再加浏览器宿主，cargo fmt --all 与 cargo check --locked --offline --test timing_snapshot | 两批 11.71、6.25 秒，0 |
| M8D-R03 | 03:09 | UI 逐次修复夹具与选择器 | 各命中 1，10.999、5.87 秒，均 101。首轮副本路径未登记就读取，次轮日期重名 |
| M8D-R04 | 03:10–11 | UI 逐次定位日期、秒格式、页面异常与刷新竞态 | 各命中 1，2.43、6.42、10.93、7.23、23.65 秒，均 101。单独记录的失效重载发生在最后授权撤销后 |
| M8D-R05 | 03:12 | UI 保持另一个授权测试重载，另测到期和续期 | 1/1，13.06 秒，0。3 条流程，V0–V3、双标签、建议两决定、报告锁定与一次重建 |
| M8D-R06 | 03:12–14 | cargo build --locked --offline --release --bin PlaytimeAtlas 冷构建 | 15.23 秒，101。隔离源码缓存缺 SQLCipher 绑定，确认 .crate 的 SHA-256 与 Cargo.lock 一致后只还原 libsqlite3-sys 0.41.0 的 sqlcipher/bindgen_bundled_version.rs，原命令 27.89 秒，0 |
| M8D-R07 | 03:15–16 | R02 Rust 命令，修正游标读取后两轮 Owner | 首轮编译 9.65 秒，101。Owner 1 项，22.86 秒，101，连接重试混入计时。改为 Windows 监听表按 PID 和地址端口核对，1/1，11.27 秒，0。独立退出 60 ms、暂停托盘关停 15 ms |
| M8D-R08 | 03:17–22 | cargo test --locked --offline --no-run 逐一加 --test timing_snapshot、cli、storage_verify、timing_pipeline、recovery_pipeline、resident_product、lifecycle、resident_host，8.80 秒，0。新增桌面分支后格式和全目标 Clippy 6.94 秒，0。Quick -Fault 分别传 Missing、Empty、Duplicate、Child | 4/4 均返回 1。Quick 首轮 9/9，19.07 秒，因残留空缓存目录返回 1 |
| M8D-R09 | 03:23 | Candidate，首次完整自动轮，Release 摘要前缀 1e0066a1a5e2 | 清理通过，11 PASS、1 BLOCKED，70.091 秒，2。独立 62 ms、托盘 31 ms |
| M8D-R10 | 03:26–28 | 增补延迟预览、中文组合输入、请求头边界、慢读中关停。设置 ATLAS_TEST_M8_COMBINED=yes 后 cargo test --locked --offline --test timing_snapshot -- m8c_ m8d_ --nocapture --test-threads=3 | 首次两个过滤器误放分隔符前，0 项，1。修正后 4/4，23.42 秒，0。PowerShell 两脚本语法通过，cargo test --locked --offline --test 各目标后加 -- --list 对照 --skip edit_cases:: --skip m8d_，旧 timing_snapshot 33/44、resident_product 12/14。7.63 秒，0 |
| M8D-R11 | 03:28–29 | 调整期限与父冲突次序，换库后旧标签失效，新草稿清旧预览，清理和提示修正。格式和全目标 Clippy 9.90 秒，0。Quick | A–C 9/9，清理通过，23.974 秒，0 |
| M8D-R12 | 03:29–30 | Candidate，最终代码和脚本，完整指纹及分项见下 | 41 个 Rust 测试，3 条浏览器流程，12 组，11 PASS、1 BLOCKED，84.441 秒，2。清理通过 |
| M8D-R13 | 03:31 | 同一代码，cargo test --locked --offline --test storage_history，Quick -Fault 分别传 Missing、Duplicate、Empty、Child | 10/10，0。四个负例各返回 1。合计 5.83 秒，外层 0 |

**R12 分项**　Release 的 SHA-256 为 `212c7161960152e210844e50667d705a47cc42a8a671ff41f49fbf96e3b81bf9`。数字与旧统计各 0.147 秒，6 份快照、3 个反例、84+12 数据、10 边界、800 次对照。脚本语法 0.210 秒。cargo fmt --all -- --check 5.485 秒，cargo check --locked --offline --all-targets 3.866 秒，cargo clippy --locked --offline --all-targets -- -D warnings 0.361 秒，cargo build --locked --offline --release --bin PlaytimeAtlas 增量 11.833 秒，均 0。正式 Release 分别以 --verify、--report、--dashboard 访问空合成数据根，均退出 1，首项 VERIFY_NOT_INITIALIZED，后两项 REPORT_DATA_FAILED，未建库，共 1.277 秒。

| 唯一编号 | 最终子例与实测 | 判定 |
| --- | --- | --- |
| M8A-01 | 秒改动保留另一端 1 微秒。9000+16200、零秒、回拨、跳时、4096/4097 和零写 | PASS |
| M8A-02 | S321 +465/+255/−1，S329 2700 秒。T16 未知、10800、12600、10800 秒，6 次重开 | PASS |
| M8A-03 | 建议修订 0/1，场次和策略 6→5→6 小时，旧别名冲突。A 共 1.088 秒 | PASS |
| M8B-01 | 场次、别名、策略、决定冲突。旧预览零写，新全局 +195 分 | PASS |
| M8B-02 | 队列 8 后忙，双击 1 笔，旧号原回执，撤销及过期零写 | PASS |
| M8B-03 | 中断后重开 0/1，重放后均 1，两库核验。B 共 2.559 秒 | PASS |
| M8C-01 | 竞兑恰好 1 次，错配拒绝，合法重读，释放 32 ms | PASS |
| M8C-02 | 单变量拒绝、合法边界、跨来源与嵌入对照。释放 31 ms | PASS |
| M8C-03 | 8 慢连接、排队撤销、时限和全部退出，释放 31/32/31/32 ms。C 共 7.315 秒 | PASS |
| M8D-01 | 真实缺库 3 个分支及宿主通过。注入启动器和真实管道 5.672 秒。缺正式成功和桌面现场观察 | BLOCKED |
| M8D-02 | 与 D03 共用 1 个 Edge、3 条流程。测试 13.621 秒，页面驱动 13.240 秒，释放 22 ms | PASS |
| M8D-03 | 同一 UI 流程，锁定期间库新增 1 版，默认报告字节未变，解锁仅重建 1 次。另 8 个发布回归 0.836 秒 | PASS |

其余回归包含报告 13 项 2.039 秒、常驻 3 项 3.350 秒，cli、timing_pipeline、storage_verify、recovery_pipeline、resident_host、lifecycle 受影响分支各 1 项，依次 1.445、5.518、4.624、6.837、2.982、3.075 秒。测试完整名称由 scripts/m8-verify.cjs 预定义并打印，以 --exact 选择，核对逐名唯一与实际总数。git diff --check、git diff --cached --check 通过，未追踪文件逐项核对。A、B、C 原卡追加候选批次 R06、R03、R08，不改 M6/M7 结论。

| 用例 | 原批次、状态与偏差 | 修复或解除条件 | 复测批次 | 复测实测与状态 |
| --- | --- | --- | --- | --- |
| 02、03 | R03–04 FAIL，副本、控件重名、零秒格式、别名刷新、清页和重载 | 先建立副本，限定对话框控件，接受等价零秒格式，重读完再关闭，移除页面后停止效果，独立测单标签刷新 | R05、10、12 | 三流程通过，PASS |
| 01 | R06–07 FAIL，冷缓存不完整、测试读取了错误的游标字段、连接等待混入关停计时 | 恢复经校验的绑定，重读两游标及版本，监听表以 PID 和地址为准 | R07、12 | 宿主和正式缺库通过，现场 BLOCKED |
| 收尾 | R08 FAIL，空缓存目录 | 仅按明确清单移除自有空目录，遇未知文件保留并报错 | R09、11、12 | 清理 PASS |

- 完成情况　清单 4/5。D 卡 PASS 2、FAIL 0、BLOCKED 1、NOT_RUN 0。正式 Release 桌面部分未完成，最后一项保留未勾选。总清单 19/20，总计 11 PASS、0 FAIL、1 BLOCKED、0 NOT_RUN。
- 清理与隐私　R03 和 R07 的两套失败夹具曾因报告残留而清理失败，已核对专属路径、哨兵、重解析点与逐项清单后仅清除本轮自有文件与空目录。R08 残余空目录已清除。测试驱动不记录网址、凭据和私人正文，未终止其他浏览器。输入法仅覆盖组合事件、中文输入和键盘操作，真实桌面输入法仍待现场观察。
- 恢复　先将本卡和索引改回 IN_PROGRESS。在可还原、无真实 Steam 和个人数据的断网普通用户 Windows 11 x64 客体按 docs/design/M8/VALIDATION.md §7 运行 `scripts/verify-m8.ps1 -Mode Candidate -Desktop`。对照 Release 指纹，记录独立和原托盘两种生命周期、再次打开、同步、暂停编辑、菜单、进程监听与退出，另核对拉起失败。仅在所有必测证据齐备后勾选第 5 条并移动原卡。宿主失败启动器不能代替系统默认浏览器的现场反馈。
- 交接　M9 关注连续编辑时延、常驻资源趋势、长历史和大库快照。M10 接正式桌面集成、发布准备和独立 T30。T30 缺断网环境、观察器正对照及全机归因，单列 BLOCKED，不计入 12 组。未提交、推送或发布。

## M8D-R14 · 离线交接候选（2026-12-25）

- 按维护者安排由干净 Windows 客体中的 Codex 补证。入口见 [交接指南](../../design/M8/VM_HANDOFF.md) 和 [回执模板](../../../scripts/m8-vm/RECEIPT.md)。当前仍为 BLOCKED。历史 R12 保留，客体现用 R14 指纹，不能混用。
- 交接准备仅增加测试及交接支持。重映射构建路径，另编译两份只依赖相邻源快照的测试程序。正式 Release SHA-256 为 `CF0A1BCA4237D6D2F45E1060CBD793FDD910AE87A3B2C3F6B17DAEDFFBB274F7`。未给正式程序引入验收模式。构建及工具准备单列。
- 同一候选宿主运行 `scripts/verify-m8.ps1 -Mode Candidate`。首次缓存未热，check 阶段 140.385 秒超时，整体 245.715 秒退出 1，未认定通过。单独预热 `cargo check --locked --offline --all-targets -j 3` 28.90 秒后于 05:22 复测，41 项 Rust、3 条界面流程、清理通过，58.106 秒，退出 2。12 组 11 PASS、0 FAIL、1 BLOCKED、0 NOT_RUN。D01 注入启动器独立退出 57 ms、暂停结束 15 ms。宿主未做正式桌面或 T30 全机监测。
- 扫描时发现旧回归将临时构建根写入测试程序。交接测试程序改用相邻候选，正式 Release 指纹不变。再次执行同一 Candidate，41 项 Rust、3 条界面流程、清理通过，91.576 秒（外层 92.298 秒），退出 2。D01 注入独立退出 60 ms、暂停结束 31 ms，D02–03 页面驱动 33.825 秒、释放 38 ms。分组结论未变。另一路离线源码编译含 OpenSSL 用时 42 分 30 秒，属独立冷构建，产物未交付。
- 现场对同一候选补独立打开、托盘、暂停、实际写入、关停和系统拉起失败。客体预编译运行只做标明的子集。回传经复核的脱敏摘要，原工作树收到有效证据后再恢复本卡及索引、核对并按原归档条件处理。M6/M7 不重开，T30 独立列出。

### R14 离线包核对

2026-12-25 05:53 +10:00，宿主从独立目录解压并执行 `Run-M8.ps1 -Mode Auto`。32 项 Rust 测试通过，分组 11 PASS、1 BLOCKED，退出 2。脚本内部 49.332 秒，含清单复核和清理 56.692 秒。主包 447 项、可选构建包 415 项清单核对通过，259 个项目文件与归档前快照一致。可选包离线依赖解析成功。未在宿主运行真实桌面、原生失败分支或 T30。归档前封存的主包 SHA-256 为 `F20075FCC36E4ED8C6D3471F249B8787ED00BF89B6AFC9CE93AF2BB8C6E26DB2`，包内沿用当时的活动卡路径。交接包、回执原件及测试数据均留在仓库外。
