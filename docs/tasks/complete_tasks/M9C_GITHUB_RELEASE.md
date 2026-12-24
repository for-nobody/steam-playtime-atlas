# M9C · 完整重编译与 GitHub 正式发布

**状态**　DONE　·　**依赖**　A、B 对同版源码的记录。发布目标为 `for-nobody/steam-playtime-atlas` 的 `v1.0.0`。

**必读**　`docs/design/M9/RUNBOOK.md` 第 4–6 节、`docs/design/M9/RELEASE_NOTES.md`、`docs/design/M9/QUICKSTART.md`、根 `LICENSE`、`Cargo.toml` 和 `Cargo.lock`。

**范围**　只处理正式构建、分发及发布结果。无新增功能、无 VM 或桌面验收、无额外长期测试。Windows x64 单一分发包。没有安装程序或其他平台产物。

## 实施清单

- [x] 固定待发提交，核实 M9A、B 所用代码与发布输入一致。确认维护者的发布范围、远端归属和标签现状。
- [x] 使用全新且位于仓库外的 Cargo 目标目录，从锁定源码完整重编译正式 Release。登记版本、耗时、文件大小、依赖和哈希。
- [x] 审阅第三方声明、许可证、使用指南及发布说明。按固定文件清单打包，复核内容与校验文件。
- [x] 依次核对准确提交的标签、草稿附件和下载字节。排除标签冲突、个人信息和测试产物。
- [x] 正式发布并从 GitHub 回读版本状态，下载核对后回填 URL 和校验值，再按规则归档。

## 验收矩阵

| 编号 | 输入与操作 | 可核对的预期 | 实际值与证据 | 批次 | 状态 |
| --- | --- | --- | --- | --- | --- |
| M9C-01 | 按手册在新目录完整构建 | 锁定依赖，构建成功，目标为原生 Windows x64，--version 为 PlaytimeAtlas 1.0.0，编译和分发用 SHA-256 有记录 | 仓库外全新 `final` 目标，锁定离线完整编译通过。PE32+ AMD64、Windows GUI，输出 `PlaytimeAtlas 1.0.0`，6,814,720 字节。已检查原生库、运行时依赖、构建差异与路径，完整指纹见下表 | R01 | PASS |
| M9C-02 | 解开正式 ZIP，比对文件和指纹 | 仅 EXE、MIT、已复核的第三方声明和指南。EXE 与 C-01 完全一致。SHA256SUMS.txt 只含本 ZIP 的正确摘要，公开资产已脱敏 | ZIP 3,099,946 字节，仅 4 个预期文件。暂存、解压、逐项读包均与批准输入相同。校验文件 109 字节，单行小写 ZIP 摘要、两个空格、文件名及 CRLF。无测试产物和个人路径 | R02 | PASS |
| M9C-03 | 核对远端引用、草稿、发布及回下载 | 标签解析至待发提交。正式版非草稿、非预发布。公开页面、两份上传资产和回下载 SHA-256 均核对无误 | 注释标签解引用为 `7351f69`。草稿与正式版各下载 2 个附件，完整摘要和 ZIP 的 4 个成员均相符。公开页面与 Latest 已确认，`isDraft=false`、`isPrerelease=false`。两份无登录下载逐字节一致，见下方链接 | R03、R04 | PASS |

**交接**　给出仓库、标签、完整提交、Release 链接、EXE 与 ZIP 的 SHA-256、大小和限制。只建草稿、仅本地打包或发布后下载未核对时保留真实中间状态。报告提交不得重定向已发布标签。

## Codex 回填区

**领取**　2026-12-25 07:51 +10:00，HEAD `9364d46`，已有 M9 的 5 处修改、11 个新增文件，包含已归档的 A、B 原卡。维护者本轮明确要求在本机回归和短测后完整重编译并发布 GitHub v1.0.0。仅固定本轮已核对的文件，正式构建使用独立的新目标目录。

**实现**　已在 [for-nobody/steam-playtime-atlas](https://github.com/for-nobody/steam-playtime-atlas) 发布 [Steam Playtime Atlas 1.0.0](https://github.com/for-nobody/steam-playtime-atlas/releases/tag/v1.0.0)。[发布提交 `7351f69`](https://github.com/for-nobody/steam-playtime-atlas/commit/7351f69952139b02427c5d8c472f5946856cd43f) 的完整编号为 `7351f69952139b02427c5d8c472f5946856cd43f`。注释标签 `v1.0.0` 的对象为 `346bbf47875c184096a5dd917018e86bd8b9281f`。GitHub Release ID 为 `496654682`，发布于 2026-12-25 08:04:56 +10:00，已核对公开页面和 Latest。仅发布 Windows 11 x64 ZIP 和校验文件。

**输入与隔离**　起始提交为 `9364d46d72d96210f7d1a091b88901912dae6263`。审核并按文件名单独暂存 M9 的 16 个文件，包含 1.0.0 清单、锁文件、MIT、指南和文案、执行手册、原卡、脚本及采样测试。未修改生产代码、第三方版本、功能开关或之前的归档卡。构建前后工作树干净。依照 M9A 的算法复核 173 项输入，SHA-256 均为 `59feb43d2aab0e65580d288dd5667eb8337fe9ed54ac7a958d94be35f5151fe8`。锁文件 SHA-256 为 `f0a82b0e0aa3c9d3a5679c86d3a012b66f422d639055bdb495cbb0a1de5d93f0`。环境和参数同 M9A-R02、M9B-R02，普通账户，MSVC 路径裁剪跟随新目标目录。C 的结果在正式发布并回读完成后另作报告提交。

### 成品与核对

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| A、B 测试用 `PlaytimeAtlas.exe`，未分发 | 6,814,720 | `d323f2379ce112553fcccc9107e204ed18b6e1d5f41374ad82a7c99e2ae5a53e` |
| C 正式 `PlaytimeAtlas.exe` | 6,814,720 | `abf69556e2f6fd9b8382762dcf472a4861d813673a86a06a0d3a16690f51e8f5` |
| `LICENSE` | 1,067 | `0431423ddf9486a96636cd03d2fc79e32be294947b63e81cf6c8098b9f336a3f` |
| `QUICKSTART.md` | 2,938 | `251298e65d08810d64eace33482b7f84233a1e8c44a542f53464b2ec42d1a7ab` |
| `THIRD-PARTY-NOTICES.txt` | 1,496,009 | `c06674c4bcfb59763757c6dbd8557b986f222558b6f31e0b99d21cea2a64c36c` |
| [SteamPlaytimeAtlas-v1.0.0-windows-x64.zip](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.0.0/SteamPlaytimeAtlas-v1.0.0-windows-x64.zip) | 3,099,946 | `fc3452f5ad7387803c0d8b8b86a2c89e4db0ff0b0eb255b1e6c938d6f4ece6d6` |
| [SHA256SUMS.txt](https://github.com/for-nobody/steam-playtime-atlas/releases/download/v1.0.0/SHA256SUMS.txt) | 109 | `e9091f32df0b5bb4de9d4fc071af712f0fd15d9abdc68a744ed86477e5bba83f` |

- **二进制**　比较 A-R02 与 C 的文件，28 个字节不同。COFF 时间戳 2 字节、调试目录时间戳 6 字节、RSDS GUID 16 字节、OpenSSL 编译时间 4 字节。两个时间串分别与各自的 `libcrypto.lib` 吻合。仅在内存中排除这四类元数据之后剩余差异为 0，代码段一致。分发时保留原始 C 文件。UTF-8 及两种字节起点的 UTF-16LE 检查均无本机用户、仓库、工作根、账号或测试变量残留。PDB 仅文件名。可见的 OpenSSL 默认安装目录与本机工作目录无关。
- **原生依赖**　新目录实际生成 `sqlcipher.lib`（5,332,480 字节）、`libcrypto.lib`（59,054,508 字节）、`libssl.lib`（15,180,594 字节）。`dumpbin /dependents` 显示 Windows 系统库、API 集、UCRT 和 `VCRUNTIME140.dll`，未发现 SQLCipher 或 OpenSSL 动态依赖。按指南保留 x64 Visual C++ 运行库前提。
- **来源和许可**　Windows 普通依赖及构建依赖共 31 个包，含过程宏。根据目标依赖树和实际编译确认 `sqlcipher-src 421.0.0` 对应 SQLCipher 4.21.0 与 SQLite 3.54.1，`openssl-src 400.1.0` 对应 OpenSSL 4.1.0。用本机锁定源码的条款和 Rust 1.100.1 工具链声明生成 UTF-8 文本，含 Zetetic、SQLite、LibTomCrypt、OpenSSL、各包的 MIT 及附加 Unicode 条款、标准库及上游声明。比对 35 份包内许可文本和标准库清单 265 个原文块，回读与生成内容一致。扫描未发现本机路径或占位文本。含路径的元数据、原始输出及测试产物均在仓库外。
- **资源口径**　`docs/tasks/complete_tasks/M9B_RESOURCE_RECORD.md` 的 R02 对应测试构建。合成采集宿主 60.616 秒、13 点，CPU 0.00352%，平均私有工作集 2.013 MB。独立测试 EXE 重建报告 55,974 微秒。未对正式 EXE 重做资源采样，不能外推托盘长期表现。

### 执行批次

下表日期均为 2026-12-25，时间均为 UTC+10。构建及其后的文件核验均对应上表正式指纹。使用 `docs/design/M9/RUNBOOK.md` 第 4–6 节的命令及同名函数，外部目录以相对工作根的名称表示。

| 批次 | 时间及偏移 | HEAD、工作树与构建指纹 | 环境、工具及隔离 | 完整命令或操作、子例实测、执行数、耗时与退出码 |
| --- | --- | --- | --- | --- |
| M9C-R01 | 07:51:40–08:03:13 +10:00 | `9364d46` 加 M9 工作树 → `7351f69` 干净 | Windows 11 x64 26300.10251，Rust/Cargo 1.100.1，MSVC 14.52，3 个任务，关闭增量 | 远端与权限预检通过。07:52:15 提交，07:52:29 确认 `final` 不存在，运行 `node scripts/m9-release.cjs build`，08:02:51 完成，退出 0，用时 622.831 秒。其中 `cargo build --locked --offline --release --bin PlaytimeAtlas` 编译 31 个包和本项目，621.367 秒。版本调用 1.164 秒、依赖检查 0.026 秒，均退出 0。架构、指纹与路径复核通过。 |
| M9C-R02 | 07:52:50–08:03:26 +10:00 | 同 R01 的已提交输入，使用 C 正式 EXE | 同一构建环境。手册第 5 节，外部 `distribution` | 编译期间核实 `cargo tree --locked --offline --target x86_64-pc-windows-msvc -e normal,build`、`cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc`，生成并回读声明。构建通过后复核 MIT、指南、发布说明与脚本哈希，因脚本带下载标记，仅在单独的打包进程临时放行。`scripts/package-m9.ps1 -ExpectedExeSha $exeSha -NoticeFile $notice -OutDir $out` 用时 1.077 秒，退出 0。两次 audit 各 4 项匹配，再直接读取 ZIP 核对 4 项和校验文件。 |
| M9C-R03 | 08:03:40–08:04:42 +10:00 | `7351f69` 干净，主分支快进至同一提交 | Git、GitHub CLI，公开仓库有管理权限，主分支未受保护，工作流 0 | 核查身份与 origin，本地和远端无同名标签，发布列表空。先推送指定提交至 main，再建注释标签并单独推送。核对解引用后执行手册第 6 节 `gh release create`，使用 `--verify-tag --draft`、两份资产及发布说明。核对正文、版本、大小和摘要。`Test-AtlasRemote $true 'draft-check'` 回下载约 3.63 秒（含 ZIP 内容核对），2/2 资产、4/4 成员一致，退出 0。 |
| M9C-R04 | 08:04:52–08:05:27 +10:00 | 同 R03，标签解引用仍为发布提交 | GitHub 正式版，独立 `published-check` 和无登录 HTTPS 读取 | 重新核实草稿和标签，`gh release edit v1.0.0 -R for-nobody/steam-playtime-atlas --draft=false --prerelease=false --latest` 成功。回读 body、状态及 Latest，`Test-AtlasRemote $false 'published-check'`、ZIP、链接和远端引用核对约 3.48 秒，2/2 资产、4/4 成员一致。公开页面标题、Latest 与包名正确。无登录再次下载两份资产约 1.47 秒，逐字节比较一致，均退出 0。 |

| 用例 | 原批次、状态与偏差 | 修复或解除条件 | 复测批次 | 复测实测与状态 |
| --- | --- | --- | --- | --- |
| M9C-01 至 03 | 各步首次核验通过，测试与正式构建的元数据差异已解释 | 无需修复 | — | 未重发、未改写标签 |

- 完成情况　清单 5/5，验收 PASS 3、FAIL 0、BLOCKED 0、NOT_RUN 0。
- 阻塞与恢复　无当前阻塞。未执行虚拟机、真实桌面、独立监测及长期负载测试，M6–M8 与独立 T30 保留归档状态。
- 交接与归档　2026-12-25 发布和回下载完成后原卡移至 `docs/tasks/complete_tasks/`。M9 收尾仅提交文档和索引，`v1.0.0` 保持指向正式构建来源。
