# M7 离线验收 · 宿主证据索引

基线 `8e80a64`，未提交工作树。仅用合成 XXGame 数据。文件名对应各原卡的仓库外测试目录和本轮驱动的独立证据目录。现场结论以客体回执为准。不要把原图、宿主自动截图、客体实测和产品内容混用。

## 复现

1. 在隔离 Windows x64 开发环境预置 VS x64 工具、便携 Rust 1.100.1、Perl 5.42.3、SQLite 3.55.0、Node 26.13.1 和 Playwright 1.62.1。宿主用 Chrome 159.0.8154.110。环境与切换 Edge 的方法见 [客体引导](VM_HANDOFF.md)。Cargo 保持 locked + offline，工作目录、临时根和构建目录均在检出目录之外。
2. 在其它工作目录运行 `& <仓库根>\scripts\verify-m7.ps1`。核对退出码、各目标明细及 `REPORT synthetic evidence` 批号。从同目录复跑 `& <仓库根>\scripts\test-m7-driver.ps1`，需六种错误各拒绝一次。只运行负例不会获得全量通过结论。旧驱动会检查默认数据目录为空、部署副本与调用前后自启基线。正式采集的成功路径在宿主仅允许显式指定合成来源的测试宿主。产品 --report 只对测试专用加密库执行。
3. 独立复现报告时指定 TEMP 下新的空目录为 ATLAS_TEST_HTML，在仓库根运行 `cargo test --locked --offline --test timing_snapshot m7 -- --nocapture`，预期 23 项、10 过滤。依次运行 `node tests/report/analytics.cjs`、`node tests/report/browser.cjs $env:ATLAS_TEST_HTML audit`。每次用新目录。直接打开 HTML 采用 file 方式，无开发服务器。
4. VM 的 -PauseForMonitor 必须留到独立观察器准备好。测试可观察到页面外联请求、脚本错误、弹窗、WebSocket 和 worker。主进程的网络、DNS、监听和浏览器自身背景行为另列。

## 全量目标口径

宿主 M7J 热缓存通过轮中，Debug 和 Release 各 44 个二进制，397 次执行，失败、忽略、过滤均为 0。按完整测试名去重后各 326 个。以下数字每个配置相同。PlaytimeAtlas 主程序目标是 Cargo 的空单元宿主，实际命令另有 cli、storage_verify 和 resident_product 等目标。精确复测独立统计。

- steam_playtime_atlas × 12，PlaytimeAtlas × 0，cli × 3，fixtures × 10，lifecycle × 5
- windows_host × 3，log_events × 7，steam_discovery × 7，dual_logs × 8，incremental × 9
- app_names × 8，collection_pipeline × 8，storage_engine × 5，storage_bootstrap × 8，storage_schema × 9
- storage_history × 10，storage_state × 10，storage_writer × 11，storage_recovery × 9，storage_verify × 9
- timing_clock × 10，timing_sessions × 10，timing_commit × 11，timing_snapshot × 33，timing_union × 10
- timing_days × 10，timing_pipeline × 11，timing_reference × 11，recovery_rules × 10，recovery_process × 11
- recovery_events × 10，recovery_plan × 10，recovery_store × 11，recovery_pipeline × 14，recovery_faults × 12
- recovery_scenarios × 6，resident_host × 7，resident_instance × 9，resident_watcher × 5，resident_recovery × 5
- resident_scheduler × 5，resident_tray × 6，resident_settings × 7，resident_product × 12

同一测试名重复出现的来源为两条 local_path 检查各 30 次、两条 resident 菜单和设置检查各 5 次，以及 recovery_process_worker 六个目标内的子进程入口。既有里程碑的执行数保留当时口径。G01 在 collection_pipeline、storage_writer、timing_pipeline 各命中 1，过滤数分别 7、10、10。R02 在 recovery_pipeline 命中 1 过滤 13，L01 在 resident_product 命中 1 过滤 11。P01 为 8 项，过滤 25。Q01、T22、V01、T16/17 和 U01 精确组各命中 1，过滤 32。

## 页面与交互

| 项目 | 实际观察和差异 | 宿主证据 |
| --- | --- | --- |
| V-A | 深色晴空蓝，754 CSS px。周总量 29 小时、7 天、15 场。逐行时长 4:00 / 2:30 / 5:30 / 4:30 / 3:30 / 6:00 / 3:00，累计 33 小时 30 分，重叠 4 小时 30 分。热图 365 格含 223 个正值。修正数字字重和选择器宽度。覆盖说明比图 01 更长 | actual.png、M7D |
| V-B | 744 px，3 月全选 65 小时、18 天、27 场、日均 3 小时 37 分。各款独立值 33 小时、19 小时 15 分、17 小时 15 分。默认选截止日 28 日，点 27 日进入示例 | calendar.png、M7E |
| V-C | 27 日 ABC、AB、BC 分别 6、5、4 小时。BC 无并行轨道。年历含 12 个月、闰日，长短月切换和返回保留筛选。Q01 独立加密库日视图复核了同样的集合关系 | day.png、q01.png |
| V-D | 761 / 748 px。B 的 100 场分为 17 页。展开 15:15 待确认和 V2 修改史，表头及六行对齐。展开区比图 03/04 多显示判断和时间依据。省去图 04 写入口 | records.png、history.png、M7F |
| V-E | 1024 / 1440 px 的四页切换、折叠、键盘聚焦、第二页返回。长别名自动换行，前后筛选不丢失 | theme-1024-*、t22.png |
| V-F | CSS 内容宽 754、503、377、360，包含 DPR 1、1.5、2。窄窗重排。浏览器度量模拟与桌面 Windows DPI 分列 | narrow.png、calendar-narrow.png、theme-360-* |
| V-G | 四套色板，浅深及跟随系统。36 个背景组合。对照图 05，运动开关、指针边缘、模糊、失焦、键盘 slider、强制颜色、触控降级与停止请求帧均检查 | appearance.png、red.png、pointer.png、contrast.png、wall-*、M7G |
| V-H | 空、零值、部分覆盖、仅暂计、仅待确认、24 款长名与恶意文字。错误格式显示不可用。独立副本位于中文、空格、百分号及井号路径 | empty、zero、open、text、broken、audit/long 与 missing |

## 独立数据与性能

- Q01 从专用加密库 v9 每页两场读取。8 场中 4 场计入，含已知零，另有缺终点、无 UTC、估算及应用排除。缺独立日历时分配片段为空。T16 单独用 before/after 的 V0–V3 核对。页面测试在同一独立报告直接改变勾选。
- V01 对照 84 组与 12 组空选，另 800 次刻度比较。S321 的后继值只在测试模型中增加一版。B 累计变为 281 小时 15 分，周变为 33 小时 15 分，单款、全局和待确认差值分别为 +465 分、+255 分、−1。S329 不变，原文件仍为 29 小时。
- T22 固定从当地 2022-01-02 连续 3652 个起始日，A 每天 23–次日 01，B 每天 23:30–次日 00:30，每 17 日留一次缺终点。共 7304 场，215 场缺终点，其余 7089 正式。重复导入新增 0，两次修订，最终 v4。独立参考为 7304 小时、3653 个活跃日，两端各 1 小时、内部日 2 小时。样本用测试事务调用既有 V0 插入与去重逻辑。没有改变产品库结构。
- M7J 清理修复后热缓存轮，Release 加密导入 1260 ms、回放 1332 ms、首次生成 332 ms、强制重建 315 ms、4,040,956 字节，重建全文一致。该测试进程峰值工作集 42,717,184 字节，采样最高 168 句柄。浏览器首屏 400 ms、日历 127 ms、筛选 61 ms、单次 JS 堆已用 70,443,052 字节、静止 1000 ms 新增帧请求 0。Node 驱动峰值 207,224,832 字节、259 句柄，不能当作浏览器总资源。不同构建和同期负载可能影响结果。T20 客体实测与 M9 长期趋势分开。

## 交付候选与复验口径

- 本次基线为 `8e80a640742b61fc4a3a118b587d87fd3de91595` 加 CHANGES.txt 中列出的未提交工作。Cargo.lock 的 SHA-256 是 `4E410951B58E74C4F89DDD01065F4B4DC04163EB2FA25267676BFB5EAF2A6698`。CODE.sha256 覆盖 src、tests、scripts、Cargo 配置和设计夹具共 149 个输入。其文件指纹为 `2497798F314832EBEF5D8877BE913992888F76AD6C0D9975CC440614EFF43688`。全部文档和工具另计入包内 MANIFEST.sha256。
- 宿主随包候选为中性目录生成的 x64 Windows GUI 0.1.0，6,127,104 字节，SHA-256 为 `B5AB84406FA675B258B6B0523CC1BBEDF2FDEBD7DB64FC04E9D513EFBD76DE18`。单 EXE 低于 10 MB，依赖系统库与 x64 VC 运行库。重新构建会因编译路径等变化产生不同字节，前期用户临时目录的热缓存产物没有打包。客体以本轮构建、验证、部署、运行各点的实测指纹串联证据。
- Jcold 在包外启动。Debug 从空目标开始。Release 单独从空目录用 `cargo build --release --locked --offline --bin PlaytimeAtlas` 构建，`cargo test --release --locked --offline --all-targets --no-run` 预编译测试。统一驱动通过 ATLAS_RELEASE_TARGET_DIR 复用该次新构建，测试前核对实际产品指纹。此处记录分目录路径，不将构建耗时合并成单条命令的冷启动时间。客体不设置该覆盖项，直接从全空目录执行入口。
- Jdrive6、Jwarm 的合成证据目录后缀分别为 `432a825b57154a4c8597d10ac3c91623`、`98542630dcb145a3b7382ddd4176412c`。Jwarm 复测 T22 导入 / 回放 / 首次 / 强制重建分别为 2666 / 2013 / 565 / 507 ms，峰值 42,401,792 字节、168 句柄。页面首屏 / 日历 / 筛选为 516 / 195 / 82 ms。同期存在冷编译负载。JS 堆使用 49,145,480 字节。Node 驱动峰值 205,127,680 字节、259 句柄。
- 包内样本为 dashboard、corrected、before、after、q01、t22、empty、open、zero、text、private、broken 共 12 个 HTML。broken 专测不兼容载荷。review 内 11 张实际截图为上述宿主证据节选。完整截图由驱动重新生成，手册中 5 张原图保留在 source/docs/design/M7/figures 下。
- JRoot 从检出根运行，Jdrive6、Jwarm、Jcold 从其它目录运行。4 轮各有两种配置，逐目标计数均与上表相同，部署、默认根、自启、锁文件和清理全部通过。JRoot 证据后缀为 `fcb24165d36d438c9b15c5459cd91693`。Jcold 执行窗口为 2026-12-24 20:24:34 至 20:45:35（UTC+10），证据后缀为 `19ae1b94c12744cebedf47c6dba31ee1`。
- Jcold 的 Release T22 导入 / 回放 / 首次 / 强制重建为 899 / 672 / 214 / 190 ms，进程峰值 42,622,976 字节，167 句柄。浏览器首屏 / 日历 / 筛选为 287 / 94 / 50 ms，JS 堆 42,058,112 字节，静止 1000 ms 新增帧请求 0。Node 驱动峰值 209,547,264 字节、260 句柄。页面请求观察记录外联 0、脚本错误 0。独立观察留待 M7J-05、M7K-07。
