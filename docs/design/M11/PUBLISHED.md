# Steam Playtime Atlas 1.1.1 · GitHub 发布核验

[正式版 v1.1.1](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.1.1) · [Windows x64 ZIP](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.1.1/SteamPlaytimeAtlas-v1.1.1-windows-x64.zip) · [SHA256SUMS.txt](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.1.1/SHA256SUMS.txt) · [四语指南](QUICKSTART.md) · [双语发布说明](RELEASE_NOTES.md)

2026-12-26 08:05:09 +10:00，GitHub 发布稳定版，发行记录编号 `497768032`。发布时 [Latest](https://github.com/for-nobody/steam-playtime-atlas/releases/latest) 指向 v1.1.1。已在未登录状态下核实页面、提交和两份资产。下文时间均为澳大利亚布里斯班当地时间（UTC+10）。

## 下载与校验

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| SteamPlaytimeAtlas-v1.1.1-windows-x64.zip | 3421039 | `b768985e4e143e0368d8f025e72388acd5633bff97b179ed2cd14f5ddfd84fa9` |
| SHA256SUMS.txt | 109 | `421965dadf8e66b49ddc0386d588439e58731862ed8244aac32284003b176943` |
| 解包后的 PlaytimeAtlas.exe | 7752192 | `457e7126a845ef99c5359213d0d870491dd3eb12743803cf0d0da1d793e49ce1` |

在下载目录执行下列 PowerShell 命令。第一条的结果应与第二条中的 ZIP 摘要一致，字母大小写不限。若不一致，请勿运行程序。

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\SteamPlaytimeAtlas-v1.1.1-windows-x64.zip
Get-Content -LiteralPath .\SHA256SUMS.txt
```

ZIP 根目录只有 `PlaytimeAtlas.exe`、`QUICKSTART.md`、`LICENSE` 和 `THIRD-PARTY-NOTICES.txt`。四项摘要见[正式构建记录](BUILD_J1.md)。GitHub 自动生成的源码归档另计。

## 来源与发布过程

- 维护者通过本地人工审核后授权发布。Windows 11 x64，Git 2.56.1.windows.1，GitHub CLI 2.104.0。07:58 起核对 `for-nobody/steam-playtime-atlas`、写入权限、main、分支规则和工作流。发布前只有 v1.0.0 的标签与正式版，无自动发布工作流或同名草稿。
- 本地审核包来自 `28da88d2800616033902121877905de6c60aaf07` 加 J1 工作树。提交前在该基准和空暂存区执行 `node scripts/m11-release.cjs audit`。逐项核对[224 项清单](CANDIDATE_INPUTS_J1.sha256)、封存副本、构建与成品回执、人工审核目录及 Git 原始文件。清单 SHA-256 为 `a3a66984d07a2bee9d3d69158c4efddf8239c6daf6780a12f5b68dd93f17b92d`。只上传核验通过的 J1 文件。
- 08:02，提交 [`9f0f56b88735eccf704934a3de00bd63c1d27210`](https://github.com/for-nobody/steam-playtime-atlas/commit/9f0f56b88735eccf704934a3de00bd63c1d27210)。GitHub main 文件树 `263287eb660b257a336332a25e80a21b59e5a8f7` 与本地一致。08:04，推送附注标签 `v1.1.1`，对象 `21d2c4fbb9ef6dcac4ac8990b1dd21355a7551fa`。本地与远端解引用均为该提交。发布后仅在 main 补齐文档，不移动标签。
- 08:04，核对草稿标题 `Steam Playtime Atlas 1.1.1`、完整目标提交、双语正文及两项已上传资产。正文与仓库文件完全一致。ZIP 与摘要的 GitHub 资产编号为 `942993270`、`942993271`。08:04:55 完成草稿回下载验证。
- 08:05，执行 `gh release edit v1.1.1 --draft=false --prerelease=false --latest`。复查 GitHub API 和未登录页面。Latest 跳转到本版，HTTP 200，标题、提交、下载链接与预期一致。两个公开直链均返回 HTTP 200。08:05:19 完成未登录下载核验，08:05:27 完成 GitHub CLI 独立回下载核验。
- 三轮下载均使用独立空目录。逐字节比较 ZIP 和摘要，校验单行小写 SHA-256、双空格与文件名，独立解包比对四个成员。确认字节一致后执行 `--version`，均返回 `PlaytimeAtlas 1.1.1`。源文件与交付物检查未发现个人路径、用户标识、密钥、会话地址或真实日志。原始记录与下载件保存在仓库外。
- 保留 [v1.0.0](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.0.0) 及其标签，仍指向 `7351f69952139b02427c5d8c472f5946856cd43f`。未创建 v1.1.0 标签或发行记录。[M10G](../../tasks/complete_tasks/M10G_BUILD_AND_RELEASE.md) 保持 DEFERRED。

## 发布依据

以下为同一份输入在发布前完成的实测。详见[候选与资源记录](CANDIDATE_J1.md)、[干净构建与成品验证](BUILD_J1.md)及[发布手册](RELEASE.md)。Windows 11 x64 10.0.26300，Rust 与 Cargo 1.100.1、MSVC 14.52.37025，Node 26.13.1、Playwright 1.62.1、无头 Edge 159。命令使用锁定的离线依赖、默认特性和隔离目录。

| 项目 | 结果 |
| --- | --- |
| 完整回归 | `node scripts/m11-release.cjs` 依次执行 `check`、`test`、`record`。首轮 R02 因关闭页面时探测与退出回执竞争中止，448 通过、1 失败、2 忽略。修正后定向 1/1、过滤 62。R03 重新全跑 44 个目标，必需用例 59/59，462 通过、0 失败、0 过滤。计划忽略 2 项，资源另测，交互桌面未跑。 |
| 专项 | timing_snapshot 4/4、过滤 59，resident_product 10/10、过滤 25，均无失败或忽略。J1 专项 10/10 单列。四语各覆盖首次、本机浏览、显式编辑和离线，共 16 路。 |
| P1～P4 | 一次同步与派发，同标签进入概览，检查稍后处理、帮助、焦点与窄屏。W18 简中、繁中、英文的浏览器启动／可点击／确认至概览分别为 281／2035／848、279／660／843、377／855／825 ms。18 条修订。V01 共 329 场，S321 补填本场增加 465 分，去重净增 255 分。D2 共 100 款、2 款活跃、4 条记录，两日各 60 分。 |
| 批量确认 | Q2 原预览 3 场净增 3600 秒。并发变化后旧预览无写入，重读净增 2700 秒，双击仅一次提交，可撤销。越权拒绝。10,001 场分两批确认。隐藏短场后全选只覆盖 4 场、390 秒。 |
| P5～P8 | 离线副本、过期、双标签与释放路径另测。正常和模拟超时退出 70／42 ms，监听归零。托盘和可选启动选择框覆盖模型及派发，默认直接打开应用。 |
| 托盘空闲 | 资源单测 1/1，0 失败、0 忽略、34 过滤。60.125 秒 17 点，22 个逻辑处理器归一化 CPU 0.00236%。私有工作集均值 2.426 MB、峰值 2.486 MB，峰值私有提交 3.080 MB。浏览与编辑的程序及浏览器开销另列于候选记录。 |
| 正式程序 | `freeze-j1`、`build-j1` 在新目录执行 `cargo build --locked --offline --release --bin PlaytimeAtlas`，696.112 秒。独立解包后 `m11_smoke::isolated_product` 1/1，0 失败、0 忽略、34 过滤。欢迎与修改、撤销、批量确认、整批撤销后累计依次为 120、90、130、90 分，各次关页后监听归零。 |

仅使用本机合成来源与隔离数据。自动化未覆盖虚拟机、真实 Steam 或日常库、默认浏览器、原生桌面交互、真实登录登记、独立系统网络监测及长期负载。短时采样不能代表长期资源占用。

## 升级与使用

可从 v1.0.0 直接升级。请先完成保存和同步，退出全部实例，保留权限并备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas`，同一备份的 `playtime.db` 与 `playtime.key` 必须配套。密钥受 Windows DPAPI 保护。回退需在原机原账户恢复升级前的完整备份，后续改动会丢失。旧程序不能直接打开已升级的库。

解压后双击 `PlaytimeAtlas.exe`，可在应用内确认和修改场次。直接打开的 `Dashboard.html` 是只读快照，包含明文历史，请谨慎分享。

[M11K 归档](../../tasks/complete_tasks/M11K_GITHUB_RELEASE.md) · [任务索引](../../tasks/README.md) · M11 已完成，无后续待领取卡。
