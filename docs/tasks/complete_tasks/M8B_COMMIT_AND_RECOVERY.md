# M8B · 事务、并发与故障恢复

**状态** DONE　·　**归档** 已归档　·　**前置** M8A 的规范化操作、预览基线和加密库夹具　·　**里程碑** M8 本机编辑

从仓库根按 `docs/tasks/README.md` 领取、验证、回填和归档。先核实 M8A 交接的实际类型与语义。

## 必读基线与交付边界

- 读 `docs/design/M8/M8-Local-Editing-Plan.md` §1、§3、B1–B3 和 `docs/design/M8/VALIDATION.md`。复核 `docs/initial_need/` 的 02 实例与故障、04 DB-03/04、06 UI-03、07 T16–19/T21/T24/T28。
- 核对 `src/storage/schema.rs`、`src/storage/schema/{history,request,actions,verification}.rs`、`src/storage/schema_v1.sql`、`src/resident.rs`、`src/resident/scheduler.rs`。复用 `tests/storage_history.rs`、`tests/recovery_faults.rs` 和 `tests/storage_recovery.rs` 的已有判据。

交付受控的确认提交、重试与结果核实接口。M8A 提供业务内容，M8C 提供真实授权及预览归属，M8D 接入实例和发布。只通过测试宿主注入授权状态、时钟与故障。不得另建数据库、第二套请求日志或后台写入者。

## 实施清单

- [x] 在现有串行写入路径提供有界的编辑命令接口，区分排队、执行中、已提交、明确未提交和待核实。不要把可复制的命令编号当作身份凭据。与 C 约定执行前的撤销检查和事务开始边界，等待用户、网络和文件发布时均不持有写事务。
- [x] 在 `Store::write_transaction` 内沿用 `Request::replay` 与内容摘要。对已授权且归属正确的请求先识别已提交重放，命中则返回原回执，同号异内容固定拒绝。仅首次执行再查预览有效期、目标及父版本、策略版本或别名旧值、全库 `data_version`、建议基线及必要的库外证据。不能在事务外查完后直接调用另开事务的旧方法。
- [x] 将检查扩展到 `append_revision`、`decide_suggestion`、`append_app_policy`、`set_alias` 对应的编辑路径。旧版场次冲突优先于全库过期。使用库内权威改前值，同事务记录所需变更、请求回执及一次版本推进。保留既有唯一约束、触发器和旧请求摘要语义。对无关采集或旧内部调用保持兼容。
- [x] 提供按授权上下文和原请求限定的结果复核。丢响应时优先核实回执，区分原回执版号和当前版本。队列中或状态不明时不能凭「暂未查到」断言失败。提交结果不确定时安全结束有疑问的连接并重开核验。禁止生成新请求自动重提。原会话失效后只能重新授权查看历史。
- [x] 确立提交成功和报告发布的分界。返回请求结局、对象版本与数据版本，供 D 刷新。建立实际编辑入口的竞争、重试及两处进程中断测试。错误输出只含受控类别，严禁输出正文、句柄、请求原值或数据库路径。

## 验证方法

B1 用同步屏障安排先预览后提交，无需等待真实用户或调度运气。B2 区分传输层重复提交和存储层同号异内容。B3 沿用 `RevisionStage::Receipt` 与 `RevisionStage::Committed`，分别在提交前和提交后停住测试子进程。只结束本轮创建的子进程，重开隔离 SQLCipher 库并运行只读一致性检查。对照原始值、当前版本、回执、决定、策略和游标。D 复用同一业务路径完成真实标签页证据。

## 验证矩阵

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M8B-01 | 两个上下文同父版先后提交。另在 S321 首次预览后归档 A 21:00–22:00，再提交旧预览。复核 A3 的两个别名更新 | 同父竞争只成功一次，另一方 REVISION_CONFLICT。S321 仍 V0 时旧预览为 PREVIEW_STALE，自身零写。重新预览确认后单款 +465 分、全局 +195 分。旧别名请求不能覆盖新值 | 两独立预览顺序提交只有一笔，场次、别名、策略和决定旧值均冲突。另加一小时后 S321 旧预览零写，新预览单款 +465、全局 +195 分，changed/renewed 通过数字核对 | M8B-R01 | PASS |
| M8B-02 | 同号双击、提交后丢响应、预览到期或另有新版本后重查、同号异内容、排队中撤销、写入失败 | 同一操作仅一条回执和一次版本推进，重复返回原结果。异内容拒绝，过期未提交或已撤销的排队项零写。忙或写入失败可识别，结局未明不报成功，不因重新查询再写一次 | 排队 8，第 9 项满。撤销、过期、真实写锁均零写。双击仅修订和回执各 1，版号加 1。同号异内容拒绝，另有新版后原回执不变 | M8B-R01 | PASS |
| M8B-03 | 两个独立库各执行一次实际编辑，在 Receipt 或 Committed 停点结束进程，重开并核对，再用相同请求做受控重放 | 提交前中断新增修订与回执均为 0，提交后均为 1。重放后两组各只有 1 条新增修订、1 条回执、数据版 +1，V0 和两条来源游标不变，核验通过 | Receipt 和 Committed 各杀本轮一个受控子进程。重开修订及回执各 0/1，重放后各 1，V0 和两游标未变，两库核验通过 | M8B-R01 | PASS |

## 交接要求

交付给 C、D 的结果表须能区分父版冲突、预览过期、请求冲突、无变化、忙、已提交、明确未提交与待核实。列明撤销生效点、重查权限、同请求重试和只重建的条件。附两处停点复现方式与实际数据库差分。

## Codex 回填区

**领取**　2026-12-25，0993f59 加既有 M8 编卡包和前卡工作树。原卡唯一。沿用 M8A 仓库外隔离构建与加密 XXGame 夹具，禁用个人来源。

**实现**　src/report/edit/commit.rs 暴露有界 channel 和 Ticket，src/storage/schema/{actions,history}.rs 的 Guard 在同一事务内核对授权、库身份、重放、期限、对象和数据版本。无 schema 或依赖变化。测试见 tests/support/edit_cases.rs。

| 批次 | 时间 +10:00 | 候选 | 环境 | 执行 |
| --- | --- | --- | --- | --- |
| M8B-R01 | 12-25 02:48:52 | 0993f59 加 A、B | M8A-R03 同一隔离配置 | cargo fmt --all、cargo clippy --locked --offline --lib --test timing_snapshot -- -D warnings、cargo test --locked --offline --test timing_snapshot m8b_ -- --nocapture 均 0，3/3，合计 17.99 秒 |
| M8B-R02 | 02:49:17 | 同 R01 | 同上 | cargo test --locked --offline --test storage_history 10/10，cargo test --locked --offline --test timing_snapshot m8a_ 3/3，cargo fmt --all -- --check、git diff --check 均 0，共 9.94 秒 |

无失败。清单 5/5，矩阵 3 PASS，无阻塞。原卡 12-25 唯一归档。子进程通过 commit_worker 定位和限时回收，未读外部来源。

C、D 将有归属的 Ticket 交给实例工作线程，取得事务后再查撤销，冻结规范化输入，核对外部上下文。Outcome 区分 Queued、Executing、Saved（原版号及对象版本）、Rejected（StaleParent、StaleBusiness、RequestConflict、NoChange、Busy 等）、Uncertain。verify 仅按原摘要查回执，结果不明不能新建请求。已保存后单独发布，失败仅重建。

### M8B-R03 · 同一候选追加复测

2026-12-25 03:30 +10:00，0993f59 加 M8 工作树，Release SHA-256 `212c7161960152e210844e50667d705a47cc42a8a671ff41f49fbf96e3b81bf9`。环境、完整命令、统一清理及阻塞见 M8D-R12。运行 `scripts/verify-m8.ps1 -Mode Candidate`，01 统计过期仍为零写，重算 +195 分，02 重放只一条回执，03 两侧中断后两库核验通过。集成时把未提交的期限和上下文复查放在父版复核之后，已提交回执仍优先。专项 3/3，2.559 秒。D02 丢响应重查无重复提交。R13 另跑 storage_history 10/10。 本卡三组均 PASS，整体因 D01 缺现场观察退出 2。此条按 D 卡要求追加，原批次保留。
