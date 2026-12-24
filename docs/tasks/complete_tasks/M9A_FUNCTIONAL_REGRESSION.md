# M9A · 本机功能回归

**状态**　DONE　·　**依赖**　M8 已归档，版本 1.0.0，Windows x64 本机构建环境。

**必读**　`docs/tasks/README.md` 的 M9 与页尾规则、`docs/design/M9/RUNBOOK.md` 第 1–2 节、`docs/initial_need/07_ACCEPTANCE_CRITERIA.md` 的功能口径、`docs/tasks/complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md` 的最后交接。

**范围**　仅跑本机现有自动化功能测试。一次 Release 配置的测试构建覆盖 M1–M8，允许复用已核实的本机依赖缓存。排除 VM、真实用户桌面、系统级监测、长测、优化和发版。测试构建的产物不分发。

## 实施清单

- [x] 核对源差异，确认根包和锁文件均为 1.0.0、项目 MIT，三方依赖未变。
- [x] 从普通用户的本机环境运行手册第 2 节，使用仓库外的测试目录和合成输入。
- [x] 逐目标核实非空结果、已忽略测试清单与关键场景，核对数字对照输出。
- [x] 对回归失败定位并做最低限度修复，保留首次失败及最终通过证据。未运行不得代填。
- [x] 记录测试源、环境、程序版本与 SHA-256。将同一测试目录交给 B。

## 验收矩阵

共用 `node scripts/m9-release.cjs test` 一次运行。按用例和断言回填，不能只抄最终退出码。

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M9A-01 | 双日志、增量、加密存储、日界与重叠、修复后重开。核对 dual_logs、storage_engine、timing_days、timing_union、recovery_pipeline | 普通 SQLite 负对照有效。M4E-01 合计 32400 秒、全局 21600 秒、重叠 10800 秒。R02 重开仍为 7260 秒 | dual_logs 8、incremental 9、storage_engine 5、timing_days 10、timing_union 10、recovery_pipeline 14 通过。按实跑断言核对，独立 SQLite 能读自建库，不能读加密表。M4E-01 各 18000、7200、7200 秒，合计 32400，全局 21600，重复 10800。M4F-01 一场分为 9000 与 16200 秒。R02 零新行恢复后重开仍 7260 秒 | R01、R02 | PASS |
| M9A-02 | 核对 resident_product 的暂停补读、重复同步、报告重建及 timing_snapshot 的编辑链、重放、授权与浏览器流程 | L01 重开仍是 2 场共 5400 秒。重复保存不重复写入，未授权写入被拒。M8 预览通过 6 组并拒绝 3 个反例。M7 统计含 800 次对照 | resident_product 13、timing_snapshot 44 通过。L01 重开 2 场 5400 秒，重复同步无增长。仅重建与暂停转发、版本链、重复提交仅生效一次、非法授权拒绝、无头 Edge 的编辑与发布失败恢复均通过。预览 6 组匹配、3 反例拒绝，统计 84 组、空选 12 组、边界 10 组、逐刻度 800 次通过 | R01、R02 | PASS |
| M9A-03 | 汇总所有目标、核对测试 EXE | 实际命中各关键用例，失败 0、过滤 0。普通回归只忽略历史桌面用例和单列的 B 采样。版本输出 PlaytimeAtlas 1.0.0，记录实际通过数和指纹 | 44 个目标，43 个有测试。409 通过、0 失败、2 忽略、0 过滤，关键 12 项各命中一次。仅忽略 `desktop::m8d_01_desktop` 和 `m9_resources::record`。R02 输出 `PlaytimeAtlas 1.0.0`，指纹见批次表 | R01、R02 | PASS |

**交接**　给 B 传递工具版本、代码状态、测试目标目录的本地引用和 SHA-256。只回填脱敏摘要。保留全部历史归档。

## Codex 回填区

**领取**　2026-12-25 07:13 +10:00，HEAD `9364d46`。已有 5 处修改和 11 个新增文件，暂存区空。M9 候选含 1.0.0、MIT、用户指南、任务、构建与采样脚本、测试模块，生产源码与第三方锁定版本未变。本机普通用户，仓库外独立构建目录与合成 XXGame 夹具。原卡唯一。

**实现**　按 `docs/design/M9/RUNBOOK.md` 第 1–2 节使用 `scripts/m9-release.cjs`。包与锁文件中的本项目版本从 0.1.0 变为 1.0.0，根包声明 MIT 并关闭 crates.io 发布。与 M8 相比，测试入口仅为 `resident_product` 注册 B 的独立采样模块。未修改 Windows 入口或数据语义。

**本机环境**　Windows 11 x64 26300.10251，UTC+10，22 个逻辑处理器。Rust/Cargo 1.100.1，目标 `x86_64-pc-windows-msvc`，MSVC 14.52.37025，Windows SDK 10.0.26100.0，Perl 5.42.3，独立 SQLite 3.55.0，Node 26.13.1，Playwright 1.62.1，Edge 159.0.4402.78。仓库外新根，分别设置 Cargo 缓存、临时目录和 LOCALAPPDATA。仅复制本机依赖索引与压缩包，31 个包的 SHA-256 均在锁文件中。使用脚本原定参数，3 个构建任务、2 个测试线程，禁用增量编译，重映射源码、构建、用户和工具链路径。

**输入指纹**　`Cargo.lock` 的 SHA-256 为 `f0a82b0e0aa3c9d3a5679c86d3a012b66f422d639055bdb495cbb0a1de5d93f0`。对 `.cargo`、`Cargo.toml`、`Cargo.lock`、`src`、`tests`、`scripts` 和 `docs/design/M7/fixtures` 中 173 个输入取文件字节 SHA-256。按 Git 相对路径用 PowerShell `Sort-Object -Unique` 排序，每行小写摘要、两个空格、路径，行间 LF，末尾无换行。UTF-8 无 BOM 清单的 SHA-256 为 `59feb43d2aab0e65580d288dd5667eb8337fe9ed54ac7a958d94be35f5151fe8`。B 和 C 可按同一方法复核。

| 批次 | 时间及偏移 | HEAD、工作树与构建指纹 | 环境、工具及隔离 | 完整命令或操作、子例实测、执行数、耗时与退出码 |
| --- | --- | --- | --- | --- |
| M9A-R01 | 2026-12-25 07:15:32–07:30:20 +10:00 | `9364d46` 加 M9 工作树，首次测试目录 `tests` | 上述本机环境，原始 Rust 路径映射 | `node scripts/m9-release.cjs test` 退出 0，用时 887.844 秒，Cargo 构建 11 分 39 秒。44 个目标通过 409，失败 0，忽略 2，过滤 0。12 个关键用例各 1 次，预览 6 正 3 反、统计 84+12、10 组边界和 800 次刻度通过。测试 EXE 1.0.0，6,819,840 字节，SHA-256 `7e466351ae9c0218d8b51d7a001bb693f7442451b5d01a1392be1cd39bbb48cf`。无残留合成夹具。路径检查见下表，此文件不交给 B。 |
| M9A-R02 | 2026-12-25 07:30:32–07:45:06 +10:00 | `9364d46` 加同一 173 项输入及手册变更，新目标 `tests2` | 同 R01，新增 MSVC 目标根裁剪，复用已核对的源码缓存 | `node scripts/m9-release.cjs test` 退出 0，用时 874.058 秒，Cargo 构建 11 分 25 秒。逐目标和前端回执与 R01 一致。测试 EXE 1.0.0，6,814,720 字节，SHA-256 `d323f2379ce112553fcccc9107e204ed18b6e1d5f41374ad82a7c99e2ae5a53e`。测试后再次核对指纹一致，合成夹具残留 0。 |

| 用例 | 原批次、状态与偏差 | 修复或解除条件 | 复测批次 | 复测实测与状态 |
| --- | --- | --- | --- | --- |
| 分发前路径检查 | M9A-R01 功能通过，额外扫描发现 OpenSSL 头文件含 94 处本机构建根。PDB 只引用文件名 | 仅调整编译参数。合成 C 源和头文件经 `cl /EP` 预处理，确认 `/d1trimfile` 去除了绝对前缀并保留相对文件名。已将本机用法补入 `docs/design/M9/RUNBOOK.md`。换新目录完成同配置回归后再采样 | M9A-R02 | 本机工作根从 94 处降至 0。UTF-8 与 UTF-16LE 复核无用户路径，PDB 仅文件名，OpenSSL 默认安装位置与构建机无关。通过 |

### 逐目标通过数

R01、R02 分别实跑，逐目标一致。下表为每轮通过数，两轮不相加。`lib` 和 `main` 分别指 `src/lib.rs` 和 `src/main.rs`。主二进制的单元测试目标登记 0 项，实际程序另外执行了版本核对。2 项忽略均在 `resident_product`，已单独核对名称。

| 目标 | 通过 | 目标 | 通过 | 目标 | 通过 | 目标 | 通过 |
| --- | ---: | --- | ---: | --- | ---: | --- | ---: |
| `lib` | 12 | `main` | 0 | `app_names` | 8 | `cli` | 3 |
| `collection_pipeline` | 8 | `dual_logs` | 8 | `fixtures` | 10 | `incremental` | 9 |
| `lifecycle` | 5 | `log_events` | 7 | `recovery_events` | 10 | `recovery_faults` | 12 |
| `recovery_pipeline` | 14 | `recovery_plan` | 10 | `recovery_process` | 11 | `recovery_rules` | 10 |
| `recovery_scenarios` | 6 | `recovery_store` | 11 | `resident_host` | 7 | `resident_instance` | 9 |
| `resident_product` | 13 | `resident_recovery` | 5 | `resident_scheduler` | 5 | `resident_settings` | 7 |
| `resident_tray` | 6 | `resident_watcher` | 5 | `steam_discovery` | 7 | `storage_bootstrap` | 8 |
| `storage_engine` | 5 | `storage_history` | 10 | `storage_recovery` | 9 | `storage_schema` | 9 |
| `storage_state` | 10 | `storage_verify` | 9 | `storage_writer` | 11 | `timing_clock` | 10 |
| `timing_commit` | 11 | `timing_days` | 10 | `timing_pipeline` | 11 | `timing_reference` | 11 |
| `timing_sessions` | 10 | `timing_snapshot` | 44 | `timing_union` | 10 | `windows_host` | 3 |

- 完成情况　清单 5/5，验收 PASS 3、FAIL 0、BLOCKED 0、NOT_RUN 0。
- 阻塞与恢复　无阻塞。未运行 VM、手动桌面和独立监测。M6–M8 历史结论不变。
- 交接与归档　2026-12-25 原卡移至 `docs/tasks/complete_tasks/`。B 沿用同一外部工作根的 `tests2/release/PlaytimeAtlas.exe`、环境、参数与 R02 指纹。已核对原卡唯一、项目差异和隐私，原始输出仅留本地。
