# M8A · 编辑业务与影响预览

**状态** DONE　·　**归档** 已归档　·　**前置** M7K 已归档交接、M3–M5 业务接口　·　**里程碑** M8 本机编辑

从仓库根按 `docs/tasks/README.md` 的 M8 约定领取、验证、回填和归档。本卡路径均相对仓库根。

## 必读基线与交付边界

- 通读 `docs/design/M8/M8-Local-Editing-Plan.md` 和 `docs/design/M8/VALIDATION.md`。重点核对设计 §1、§3、A1–A3。读 `docs/initial_need/` 的 01 PR-03–08、ID-02/04、03 TIME-01/02、04 DB-03、05 REC-02/05、06 UI-03、07 T03/T15–17/T23。
- 读 `docs/tasks/complete_tasks/M7K_WINDOWS_VM_ACCEPTANCE.md` 的接口表、`docs/design/M7/PlaytimeAtlas-HTML-Design-Decisions.md` §三至五、`docs/design/M7/REPORT_FORMAT.md`。
- 定位 `src/timing/{clock,snapshot,totals,days}.rs`、`src/storage/schema/{effective,history,actions,report}.rs`、`src/report/{mod.rs,analytics.js,app.js}`。现有 `Report` 的顺序键仅用于单份文档。

交付 Rust 的受限编辑意图、规范化校验、预览模型和合成测试。预览本身只读。本卡用现有存储入口验证投影与持久值的一致性。M8B 统一加固首次提交、重放与别名竞争。M8C 绑定真实会话，M8D 才接通产品页面。不要在本卡启动服务或修改离线快照的数据许可表。

## 实施清单

- [x] 从同一 `history_snapshot` 取得身份、父版本、生效值、游戏排除策略、建议基线及 `data_version`。建立本次编辑上下文的对象引用，供 C 绑定到会话。保持重排和跨筛选后的目标身份。区分已归档缺端点与仍在 `open_sessions` 的 Pending、Provisional，后两者均禁止修正。
- [x] 用明确的动作类型表达修改起点、终点或两端、撤销、接受或拒绝建议、排除或恢复场次及游戏、设置或清除别名。只接收必要字段。原值、程序判断、计入标记、旧原因和时间来源由 Rust 取得。拒绝空变更，允许保留未修改端点的原精度。明确区分未提供、未知、空原因和零秒。
- [x] 按日期、秒及偏移或时区证据调用 `timing::clock::resolve`。回拨展示候选供用户选定，跳时和无效组合拒绝。按解析后的 UTC 判断先后。改动点采用 `UserConfirmed`，保留 V0。校验原因 UTF-8 字节数和 NUL，别名遵守已有文本约束。相同时间不得只因重建来源元数据而生成空版本。
- [x] 在内存中替换目标投影，按 `Record::formal` 和 `totals::calculate` 分别计算前后并集。返回起止、本场、单款累计、全局去重、待确认场次及各自变化。短场隐藏、列表过滤不改变累计。待确认按 M7 列表口径，区别于来源复核与建议计数。无当地日期证据的部分单列未分配。别名或拒绝建议应展示实际影响，不虚构时间变化。
- [x] 形成可供 B 消费的不可变操作，携带目标、动作、规范化输入、原因、父版或策略版本、全库版本及影响计算所需上下文。别名记录旧值和数据版以便 B 在事务内比对。撤销从当前修订的真实改前值投影。释放读事务后才交互。建立可被 B、D 复用的加密库夹具与结果提取器。

## 验证方法

先从仓库根运行 `node scripts/m8-preview-check.cjs .`，按验收约定接入 `checkObserved`。复用 `tests/support/report_fixture.rs` 的输入解释和 `tests/support/report_cases.rs` 的读库断言。原 M7 V01 适配器在内存构造报告，本卡另从实际隔离加密库取值。测试宿主可调用已有 Store 写法推进各版，每次预览前后先验证零写入。A3 用现有策略、建议接口及新增的别名过期判断验证，B1 再证明判断与写入原子。

## 验证矩阵

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M8A-01 | 仅改开始 1 秒、仅改结束、显式跨日、同秒起止、补缺起点或终点。参数表覆盖回拨未选及已选、跳时、倒序、无效日期、原因空值与 4096/4097 字节、NUL、取消、无变化和开放项 | 合法跨日 21:30 至次日 04:30 在普通日为 25200 秒，连续证据下分为 9000 和 16200 秒。零秒可查，未改端点逐字段不变。选择回拨有效偏移后可解析。非法值被 Rust 拒绝，全部预览和取消的写入增量为零 | 输入改一秒，另一端保留 1 微秒。跨日 9000+16200，零秒，缺起点，回拨两选和冲突、跳时、倒序、无效日期、空值及字节边界、NUL、开放项、取消与无变化均符合，逻辑镜像无变化 | M8A-R05 | PASS |
| M8A-02 | 独立复现 S321 和 T16 两条链。V0 缺终点，V1 23:00，V2 23:30，撤销产生 V3。逐版核对预览和重读 | S321 从 15:15 开始，V1 单款 +465 分、全局 +255 分、待确认 −1，固定证据下 S329 暂计 2700 秒。T16 从 20:00 开始，依次未知、10800、12600、10800 秒。V0 保留，三次动作各一版 | S321 首次 +465/+255 分，待确认 −1，S329 2700 秒。T16 未知、10800、12600、10800 秒。两组各三次重开，全链 V0–V3 与预览相符 | M8A-R05 | PASS |
| M8A-03 | 手改后重扫，迟到建议分支分别拒绝和接受。对场次及游戏排除再恢复。两个上下文同时预览同一应用的不同别名 | 重扫不覆盖。拒绝只记决定，接受新增一条修订和一条决定。A 18–23、B 19–21、C 22–24 基线全局 6 小时，排除 C 后 5 小时，恢复后 6 小时。策略与修订分离。首个别名变更后另一旧基线判冲突 | 同一原场重扫未覆盖，拒绝及接受新增修订 0/1，决定各 1。策略与单场各 6→5→6 小时，旧别名冲突，清除预览为空 | M8A-R05 | PASS |

## 交接要求

向 B 提供实际类型与入口、可直接使用的预览输入、版本和空值语义。向 C 提供可对外开放的字段清单。向 D 提供 S321、T16 的建库及复现入口，标明固定证据与实际运行的区别。

## Codex 回填区

**领取**　2026-12-25，0993f59 加原有 M8 索引、两份设计文档、四张原卡和数字脚本。M8A 原卡唯一。Windows x64，仓库外独立构建目录与 XXGame 合成库，不运行 Steam 自动发现。

**实现**　src/report/{mod,edit}.rs 在同一个 history_snapshot 读取身份、历史和统计，src/storage/schema/{report,history}.rs 提供策略和仍有效的建议。tests/timing_snapshot.rs 与 tests/support/{report_fixture,edit_cases}.rs 复用输入并落入 SQLCipher。Cargo.lock 未改。

| 批次 | 本地时间 +10:00 | 候选 | 环境 | 操作与实测 |
| --- | --- | --- | --- | --- |
| M8A-R01 | 12-25 02:41 | 0993f59 加编卡包 | Windows x64、Node 26.13.1、Rust 1.100.1、MSVC 18、M7 离线缓存与静态 OpenSSL | node --check scripts/m8-preview-check.cjs、node scripts/m8-preview-check.cjs .、node tests/report/analytics.cjs 均 0，6/3 数字与反例，84+12、10 边界及 800 对照，0.247 秒。cargo check --locked --offline --lib 冷准备 14.84 秒退出 0 |
| M8A-R02 | 02:44:01 | 加 A 输入 | 同上 Debug 沙箱 | cargo fmt --all 通过。cargo test --locked --offline --test timing_snapshot m8a_ -- --nocapture 命中 1，初始化 Access，101，含首次编译 16.87 秒 |
| M8A-R03 | 02:44:16 | 同 R02 | 同目录沙箱外 | 同专项 1/1，0.18 秒，退出 0 |
| M8A-R04 | 02:45 | 加两组专项 | 同 R03 | 同专项 3/3，测试 0.90 秒。cargo clippy --locked --offline --lib --test timing_snapshot -- -D warnings 因 needless_range_loop 失败，命令组退出 1 |
| M8A-R05 | 02:45:43 | 改用枚举迭代 | 同 R03 | cargo fmt --all、R04 Clippy、R02 专项 3/3、cargo test --locked --offline --test timing_snapshot m7a_ 9/9，均 0，共 18.14 秒 |

R02 未降低权限保护，R03 实测恢复。R04 的夹具循环在 R05 修复。清单 5/5，矩阵 3 PASS，无阻塞。对照只用合成数据，测试根由夹具回收，原卡 12-25 唯一归档。

B 使用 edit::capture、View::preview 和 Plan。Impact 的时长为微秒，缺值与零分开，展示起止、时长、累计、待确认和未分配。C 仅分配会话内句柄，不能导出数据库标识。D 可复用 edit_cases::v01、evidence、numeric，连续偏移和存活为固定测试证据。真实事务竞争留 B，真实页面留 D。

### M8A-R06 · 同一候选追加复测

2026-12-25 03:30 +10:00，0993f59 加 M8 工作树，Release SHA-256 `212c7161960152e210844e50667d705a47cc42a8a671ff41f49fbf96e3b81bf9`。环境、完整命令、统一清理及阻塞见 M8D-R12。运行 `scripts/verify-m8.ps1 -Mode Candidate`，01 输入与精度零写，02 两条链和 6 次重开，03 建议、策略与别名冲突均重现上表结果。专项 3/3，1.088 秒。D02 另从实际页面核对 S321 和建议决定。 本卡三组均 PASS，整体因 D01 缺现场观察退出 2。此条按 D 卡要求追加，原批次保留。
