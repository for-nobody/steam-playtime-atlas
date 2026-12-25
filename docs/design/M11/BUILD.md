# M11J · 1.1.1 本机审核包

> **历史批次**　以下构建早于 M11J1。请勿发布旧程序、旧 ZIP 或旧校验文件。实际发布的包见 [M11J1 构建与解包](BUILD_J1.md)和[发布核验](PUBLISHED.md)。

**当时状态**　已完成本地编译、封包、独立解包、回读和冒烟，等待人工审核。尚未创建发布标签、草稿或 GitHub Release。公开版仍为 v1.0.0。发布前以本页和 [候选清单](CANDIDATE_INPUTS.sha256) 复核字节。

## 构建来源

- 2026-12-26，UTC+10，main 的源码提交 `9feb6ed1de805f0fad2d1786f80c09c7cc86640a`，树 `496a0e18ec9f111e81703cfebc64b0107896cd4f`。当时工作树干净。220 项输入逐一比对 Git 索引和提交树，清单 SHA-256 `982abb00a2fa5f7008547e9858fcdc9247020ad1294adfa7ed093b24ddb9821f`。锁文件、参数与 EXE 采样证据见 [M11I](CANDIDATE.md) 末次交接。后续归档与审核状态单独提交。
- 与 M11I 同一 Windows 11 x64 26300、Brisbane、Rust/Cargo 1.100.1、MSVC 14.52、SDK 10.0.26100.0、Perl 5.42.3。沿用锁定依赖源码、默认特性和 SQLCipher 日志配置。关闭增量构建与 NASM，不使用编译缓存包装器。保留 Rust 路径映射，MSVC /d1trimfile 切换到新目标。
- 先用已存在目录执行 build，驱动在编译前拒绝。保留独立的 ATLAS_M11_TEST_DIR。将 CARGO_TARGET_DIR 指向仓库外从未存在的全新目录。按 [构建手册](RELEASE.md) 执行 `node scripts/m11-release.cjs build`，实际运行 `cargo build --locked --offline --release --bin PlaytimeAtlas`。05:58:03～06:10:15，内部构建命令 728.773 秒。重新编译了 openssl-src 400.1.0+4.1.0、openssl-sys 0.9.119、libsqlite3-sys 0.41.0 与主程序。构建前后输入和提交未变。
- 初次构建为 e2316a8，05:38～05:49，独立审核拒绝错误种类的回执。M11H-R03 和 M11I-R06 已重开原卡修复、验证并归档。原尝试的程序、ZIP 和回执均未用于本次交付。输出目录相互独立。

## 身份、依赖与隐私

`--version` 输出 PlaytimeAtlas 1.1.1。dumpbin /headers 和 /imports 确认 AMD64、Windows GUI、Win32 原生对话框、DPAPI 和系统 Shell 接口。依赖为 Windows 系统库、CRT 和 VCRUNTIME140.dll 等，无独立 SQLCipher、SQLite 或 OpenSSL DLL。核对新目录的 vendored=1、静态链接指令和文件。

| 本轮静态库 | 字节 | SHA-256 |
| --- | ---: | --- |
| sqlcipher.lib | 5332472 | `790c90562f506638c029b2b7d178db6b2ef8f6419940647497fa6de23f4b6007` |
| libcrypto.lib | 58999700 | `f9a77af63260cad2e2c78dea30b6efdda748c99ae7825d98ad3e5c49c5af05e2` |
| libssl.lib | 15176242 | `e21369569702e04cb0852c075efcf52b6d6334a8939d325ed19d06fd542e553f` |

候选与本次 EXE 都是 7742976 字节。逐段对照 .text、.data、.pdata、.reloc 字节一致。差异仅为 PE 和调试目录时间戳、CodeView 标识以及 .rdata 内 OpenSSL 的构建时刻，后者 6 字节不同。对交付 EXE 单独运行下列成品测试。

检查 UTF-8、两种字节起点的 UTF-16LE、路径和符号。仅见 OpenSSL 的通用安装路径与无目录的 PlaytimeAtlas.pdb 文件名。未打入调试文件、个人路径、密钥、数据库、日志、报告或测试程序。声明按锁定 Windows 依赖重建并复核 31 个包、36 份许可文本，另核对同版 Rust 发行版权文件的 265 个预格式块。声明内保留上游作者署名。项目许可证为 MIT。

## 交付内容

06:10:39～06:11:08，按手册运行 package-m11.ps1，使用本轮程序摘要、已审声明及新输出目录，接续 audit、smoke。ZIP 根层只有下表前四项。审核目录、压缩包、独立解包和交付副本逐字节一致。SHA256SUMS.txt 只有一行，小写 ZIP 摘要、两个空格、完整文件名和 CRLF。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| PlaytimeAtlas.exe | 7742976 | `b13e78a04eb9a3130497ee7bb19ecb2ec1dcbe7eb20aa9bcec3cd16e8e0c024c` |
| LICENSE | 1067 | `0431423ddf9486a96636cd03d2fc79e32be294947b63e81cf6c8098b9f336a3f` |
| QUICKSTART.md | 20425 | `fc710de5b75d3fdbfbab8c9d8d0319f3f42971c604246e8dba0c59368bb60525` |
| THIRD-PARTY-NOTICES.txt | 1470983 | `f763e7b894eeddda2825a422e0f8e877ef77b32d112feb406a1d5945e42bb4eb` |
| SteamPlaytimeAtlas-v1.1.1-windows-x64.zip | 3417633 | `3524990bf45302dfb6704f22eb4f80db9dd4811a8d652d423e205b3159909d37` |
| SHA256SUMS.txt | 109 | `5da3737c9e3ed4549f1ed72d448eab512a52e46b817b4208ad9c478bc9a44450` |

## 解包程序实测

精确命中 resident_product 的 m11_smoke::isolated_product 一次，11.87 秒，失败和忽略均为 0，过滤 29。驱动固定解包 EXE 文件句柄并核实摘要，无参运行两次，合成来源与临时数据根独立。使用无头 Edge 159.0.4402.78、Node 26.13.1、Playwright 1.62.1。没有把测试时钟、额外授权或样例数据加入产品。

1. 首次 299 ms 派发，单页导入 90 分钟，导航 2152 ms，打开表单 45 ms，保存至 120 分钟用时 218 ms。关页至进程退出 45 ms，监听归零。核验通过，移除合成快照后仅重建为 268847 字节，数据版本 3。
2. 重开 154 ms 派发，导航 499 ms，原页撤销 265 ms，恢复为 90 分钟。关页到退出 67 ms，监听归零。核验通过，仅重建为 269261 字节，数据版本 4。两次核验与重建均未修改数据库。独立副本分别保留 120 与 90 分钟，额外请求和脚本错误均为 0。
3. 验证启动偏好切换与恢复。缺指定来源、缺管道、来源与数据重合、根不一致以及启用询问时的隔离启动共 5 项拒绝。成品包含原生选择框入口。真实命令分派及四语键盘模型见 M11G 和 M11I，未在成品上手动操作可见选择框、桌面托盘或默认浏览器。未进行真人易用性测试、VM、长期负荷和系统级独立网络监测。

## 人工审核

可从空的应用数据根双击启动，检查首次导入、概览、原处补填、撤销和关闭，再核对启动选择与离线报告。只读文件仍包含明文历史。已有数据库的机器须按 [快速入门](QUICKSTART.md) 先备份。源码同步到 main 与正式发布分开处理，M11K 保留待办，须由维护者另行决定是否发布。
