# M11H · 四语交付文案与 1.1.1 构建工具

**状态**　DONE　·　**目标版本**　1.1.1　·　**依赖**　M11G

**必读**　`docs/tasks/README.md` 页首 M11 及页尾隐私、流转、归档规则，`docs/design/M11/README.md` 和前置原卡交接。下文 INTERACTION、UX、VALIDATION、RELEASE 指 `docs/design/M11/` 下同名 Markdown。另读 INTERACTION.md 和 RELEASE 第1节，VALIDATION 第3节，docs/design/M9/RUNBOOK.md，scripts/m10-release.cjs、package-m10.ps1。

**范围**　准备 M11 专用的本机驱动、说明、检查与打包脚本。此时尚未生成正式资产

**排除项**　不以修改 M10 旧证据或绕过版本检查完成更新。无远端写入

**定位**　scripts/m11-release.cjs、scripts/package-m11.ps1、docs/design/M11/{QUICKSTART.md,RELEASE_NOTES.md}、README.md、tests/report/。以实际工作树为准，记录同等实现与测试落点。

## 实施清单

- [x] 完善四语文案和快速上手。
- [x] 准备发布说明与 README 候选入口。
- [x] 新增 M11 版本检查、测试和资源驱动。
- [x] 新增正式打包和审核入口。
- [x] 核清旧选择器及新增测试链。

## 验收矩阵

按 VALIDATION 的同名样例和本卡输入复验，实际结果逐项填写。每个编号只计一次，子场景逐个给证据。未运行不得标为通过。

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M11H-01 | 简体、繁体、英文、日文，首次使用、可选启动选择框、原处修改、备份、帮助、关页退出、离线文件、撤销和失败。 | 主路径无需命令行，帮助附录保留参数。升级风险、隐私、范围和限制完整，四语操作与实际按钮相同。 | 四语逐节核对按钮、偏好、DPAPI、NTFS 权限、旧库、撤销、离线与关闭。附录 7 参数，主路径双击可达。 | M11H-R01、M11H-R02、M11H-R03 | PASS |
| M11H-02 | 核对公开起点、内部版和当前目标。 | 从 v1.0.0 汇总 M10 加 M11，v1.1.0 未发，未公开之前仍指向 v1.0.0，文案无虚构测量。 | README 正式链接均指向已核实的 v1.0.0，候选说明指向 M11。中英说明覆盖两个里程碑，保留内部版本和未测限制。 | M11H-R01、M11H-R02、M11H-R03 | PASS |
| M11H-03 | 执行 check 及伪造缺锚点、空目标、漏测、错误版本和过期回执。 | 根包锁定 1.1.1，旧值负例被拒，脚本不依赖历史通过数。测试与采样严格绑定输入。 | 1.1.1 清单和锁一致。旧值、漏测、空目标、缺锚点、过期输入／EXE、采样缺项和意外忽略均拒绝。 | M11H-R02、M11H-R03 | PASS |
| M11H-04 | PS 解析、合成 stage、正常四文件，分别替换旧 EXE、旧指南、改摘要、增删文件、占位声明。 | 所有错误样本拒绝，正确合成控制通过。不将控制样本当正式资产。 | PS 解析、四文件正例、替换旧程序或指南、摘要修改、增删条目、占位声明 6 反例及危险 ZIP 路径均按预期。 | M11H-R02、M11H-R03 | PASS |
| M11H-05 | 逐项对应 M10 S1～S17、新增 P1～P8、四语 16 路、M11 全部变化。 | 替换旧点击顺序和六条分页假设，保留业务断言、真实库与浏览器校验。遗漏或条件跳过可识别。 | RELEASE 第 1.1 节映射 S1～S17 和 P1～P8，4×4 路回执，test 枚举实际测试名和忽略项，另跑独立与真实投影。 | M11H-R01、M11H-R02、M11H-R03 | PASS |

## Codex 回填区

**领取**　2026-12-26 05:11 +10:00，main@c730123。A～G 已归档，保留全部本轮改动及准备中的脚本和指南，暂存区空。活动与归档目录核对只有本卡一份，已同步索引。

**实现**　README.md 移除 1.1.0 首页候选和旧入口，公开链接保持 v1.0.0。docs/design/M11 下的 QUICKSTART、RELEASE_NOTES、RELEASE，scripts/m11-{release,controls,artifacts,notices}.cjs 与 package-m11.ps1。src/lifecycle/isolated.rs 仅为受信调用提供临时本地根和明确来源，保留正式权限，禁用桌面、登录登记及外部库发现。tests/support/m11_smoke.rs、tests/report/m11-smoke.cjs 验证真实程序。

### 测试批次

| 批次 | 时间与偏移 | 提交与工作树 | 系统、工具、时区 | 命令或操作与输入 | 结果与证据 |
| --- | --- | --- | --- | --- | --- |
| M11H-R01 | 2026-12-26 05:08～05:11 +10:00 | c730123 加本轮未提交改动 | Windows 11 x64 26300，Brisbane，MSVC 14.52、Rust 1.100.1，Node 26.13.1、Playwright 1.62.1、Edge 159，独立合成目录 | cargo clippy --release --locked --offline --all-targets -- -D warnings，cargo test 同配置 --test resident_product -- --exact m11_smoke::isolated_product --nocapture --test-threads=1，另核 docs 和语言键 | 全目标静态复测通过。真实 EXE 1/1，15.29 秒，2 次无参派发 197/180 ms，保存与撤销后关页 68/44 ms，隔离错误 5/5 拒绝。四语每语 38 键、7 选项与 4 文件。 |
| M11H-R02 | 2026-12-26 05:09～05:12 +10:00 | c730123 加本轮未提交改动 | 同 R01，锁定离线缓存、独立普通 SQLite、同版 Rust 许可 | node scripts/m11-release.cjs notices、check 和 cargo fmt --all --check。移卡后再验 check，补测前失效 smoke 回执 | 31 个包、36 份本地文本，声明 f763e7b894eeddda2825a422e0f8e877ef77b32d112feb406a1d5945e42bb4eb。220 输入、30 JS，699 四语键、5 词典反例。版本、目标、锚点、忽略、样本、路径、过期回执和打包反例通过。 |
| M11H-R03 | 2026-12-26 05:49 +10:00 | e2316a8 加脚本修复 | 同 R01 | node scripts/m11-release.cjs check，增加回执种类转换断言 | stage 转 package 读回成功，伪装为正式回执的 stage 被拒。原四文件及六个负例、ZIP 与静态项仍通过。 |

### 复测历史

05:49 +10:00，e2316a8。J 首次封包后审核拒绝回执。重开 H、I 原卡修复与重测，J 等待新清单后另选全新目标重新构建，保留原批次。

| 原批次与编号 | 偏差或阻塞 | 修复或解除条件 | 新批次与实际结果 |
| --- | --- | --- | --- |
| 复测 M11H-R01 | 重复声明 WriteFile 与旧模块类型不一致，测试构建中未使用投递函数 | 用标准库借用并复制管道句柄，仅正式启动编入投递实现 | 全目标 Clippy 通过，I 重新编译完整链 |
| 复测 M11H-R02、M11J-R01 | 封包继承暂存字段覆盖正式回执种类 | m11-artifacts.cjs 写入时最后设置版本和种类，seal 立即读回。m11-controls.cjs 同测成功和错标 | M11H-R03 通过，旧产物禁止发布，I、J 重新验证 |

### 完成情况与交接

- 实施清单 5/5，验收 PASS 5、FAIL 0、BLOCKED 0、NOT_RUN 0。
- **交接**　I 依次运行 check、test、record，封存原始字节排序的 m11-inputs.sha256。正式成品须用全新目标 build、打包、audit 及 smoke。隔离启动约定及实测边界见 RELEASE 第 3.1 节。
- 仅使用隔离合成输入。已检查工作树、暂存差异、隐私边界与索引，M10G 保持暂缓。
