# M11 · 体验优化

**[v1.1.1 已发布](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.1.1)**　2026-12-26 · Windows 11 x64 · [发布核验](PUBLISHED.md) · [任务索引](../../tasks/README.md)

M11 的 11 张主卡共 77 组验收，全部通过。M11J1 的 10 组另计，全部通过。[批量确认](BATCH_CONFIRMATION.md) 是当前交互决议，替代第二版中冲突的批量管理要求。发行来源见 J1 的[输入清单](CANDIDATE_INPUTS_J1.sha256)和[正式构建](BUILD_J1.md)。

首次打开时，玩家看见找到的游戏、场次和预计时长，确认一次即可看见有内容的报告。以后打开能直接浏览，想改哪场就进入那场，复杂情况由程序解释清楚下一步。保留 Windows 11 Fluent 视觉、四语、离线报告、加密库、可撤销修订和既有统计口径。

**本轮已确认**　普通按需双击直接进临时本机概览，首次欢迎卡完成后同页进入。展开场次点「修改时间」即可编辑，独立 HTML 保持只读。关闭或超时后释放按需程序。启动选择框默认关闭。「设置 → 常规 → 双击程序时」主动选择「启动时让我选择」后，才显示同一 EXE 内的 Win32 小窗口。移除隐藏的组合键启动方案。执行前先读 [从双击到修改一场记录](INTERACTION.md)。

[四语使用指南](QUICKSTART.md) · [双语发布说明](RELEASE_NOTES.md) · [本机回归与资源记录](CANDIDATE_J1.md) · [发布手册](RELEASE.md)

<details>
<summary>原任务包接入与实施指令（已执行，供历史核对）</summary>

## 接入任务包

在仓库外解压。确认仓库含 M10F 时间轴修复版，M10G 在 complete_tasks 中为 DEFERRED。任务包只新增 docs 和 scripts 下的文件。合并前核对重名文件，已有工作逐项合并，切勿把任务包覆盖到已回填的卡上。不要在公开仓库上传任务包 ZIP。

在合并后的仓库根运行以下命令。第一条只给任务索引插入 M11 段，无须用旧快照覆盖 README。重复接入会检查现有段，不重置进度。

```powershell
node scripts/m11-plan.cjs init
if ($LASTEXITCODE -ne 0) { throw 'Review task index before continuing' }
node scripts/m11-plan.cjs check
if ($LASTEXITCODE -ne 0) { throw 'Review card locations and status' }
node scripts/m11-ux-check.cjs
if ($LASTEXITCODE -ne 0) { throw 'Check the synthetic baseline' }
```

若索引结构不同，执行 `node scripts/m11-plan.cjs print` 查看待插入段，手工合并到第一个 M10 标题之前，保持旧段原文。检查仅覆盖卡片结构、引用、状态与合成数字，不能用作 Windows 产品通过证明。

## 交给 Codex

> 先看 docs/tasks/README.md 的 M11、隐私与任务流转规则，再读 docs/design/M11/README.md。未接入索引时先按上文接入。优先恢复 M11 进行中的原卡，否则从 M11A 开始，按依赖推进。逐卡实现、实测、回填、归档，保持索引与唯一原卡同步。完成所有体验修改后重新执行 M11I 本机无 VM 回归及资源采样。核对证据后按 M11J 准备 v1.1.1 干净重编译和本地发布包。M11K 单列远端发布，按维护者已授权的范围执行。不要恢复 M10G，不发布 v1.1.0。

</details>

## 实施顺序与解释权

- [任务索引](../../tasks/README.md) 是进度唯一入口。各卡依赖以索引及原卡为准。卡片按 A 至 K 排序，遇外部阻塞可以继续独立工作。不得跳过必测项来结束卡片。
- [交互决议](UX.md) 固定界面、动作、数据范围和两份概念方案的关键细节。[验证方案](VALIDATION.md) 给出合成数据、反例和证据要求。[发布手册](RELEASE.md) 区分回归、正式重编译及发布。本轮新决议取代冲突的历史页面布局、点击次数、常显字段和旧发布版本要求。
- 启动方式、前台浏览及编辑权限以 [本轮交互约定](INTERACTION.md) 第 3～5 节为准。允许用户主动双击应用时启动临时本机浏览通道。其余遵守 docs/initial_need/06_DASHBOARD_DESIGN.md 与 07_ACCEPTANCE_CRITERIA.md 的数据及隐私边界。M7 的图表、M8 的确认与版本、M10 的升级、范围与回执语义保持。旧截图用于对照，旧按钮位置、固定 6 条分页、逐次手动预览和版本号展示不再约束新版。
- 发布历史为 v1.0.0 → v1.1.1。1.1.0 只是内部候选，保留对应源代码历史、实测结果和适配测试。M10G 继续归档，5 项 NOT_RUN 不迁入 M11 通过数。不得创建 v1.1.0 标签、草稿或正式版。目标名称为 `SteamPlaytimeAtlas-v1.1.1-windows-x64.zip`。
- 本轮只在 Windows 本机、隔离目录、合成输入、无头浏览器及托盘模型上验收。无 VM，真实用户库、真实交互桌面、系统级独立网络监测和长测均不在这轮范围。历史阻塞保持原记录。M11I 完成前不制作正式包。
- 同一问题尽量在负责它的卡内闭环。产品源码与测试随卡提交给维护者审阅，实际 Git 写入和外部发布遵循任务索引授权规则。历史脚本、历史指南和实测数字不得全库替换版本号。任务包本身不更改 Cargo、源码、现有标签或正式资产。

## 如何更新验收进度

每个主编号只计一次。保留索引中「当前卡」行的清单分数和 PASS、FAIL、BLOCKED、NOT_RUN 四项名称，更新当前卡、各项数字和表中对应行。卡片与索引同一次修改后检查。实际值和测试批次分别填入验收矩阵对应列。批次用本卡编号，例如 M11B-R01，在本卡测试批次表填写完整五项，复测追加新批次。表格单元格内用全角竖线避免破坏列数。归档时移动原卡、更新链接、保留历史。检查脚本能发现缺项，证据内容仍须审核。

## 实现位置

| 位置 | 现状与改动方向 |
| --- | --- |
| src/report/app.js、style.css、analytics.js | 拆分临时向导状态与普通导航，接入按需提示与使用帮助，统一范围摘要、按天相交和全程详情。保留可复算的统计引擎。 |
| src/report/review.js、server/editor.js、editor.css | 分离推荐方案、批量确认、单场修改、回执与操作历史。消除重复预览和常显技术项。 |
| src/report/server/、report/edit/、storage/schema/ | 明确区分浏览、引导和编辑权限，核验作用域、快照版本、分段证据、过期与幂等。只依据最新有效版本写入。 |
| src/lifecycle.rs、resident.rs、resident/ | 首次启动、临时浏览、原处编辑、可选 Win32 启动选择、命令派发与关闭回收。保持默认按需以及显式常驻的原有边界。 |
| src/messages.json、report/i18n.js、locale.rs | 全程同一套四语资源，禁止以译文控制分支。 |
| tests/report/、tests/support/、scripts/ | 改写真实用户路径断言，保留底层反例、迁移、耗时、包体、误打包检查。 |

正式功能放在产品入口，不能通过增加独立演示页、静态测试截图、隐藏整项功能或只改译文交付。若拆出前端模块，同时检查离线 render.rs 和本机 server/http.rs 的嵌入顺序。
