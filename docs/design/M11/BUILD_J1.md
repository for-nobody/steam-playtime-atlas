# M11J1 · 1.1.1 本地人工审核包

**发行结果**　人工审核通过后，M11K 已将本页的 ZIP 与摘要原样发布为 [v1.1.1](PUBLISHED.md)。

2026-12-26，UTC+10。以下记录截至本地审核包交付时，当时尚未指定含本增量的发行提交。[上一轮](BUILD.md) 的资产与回执保留为历史记录，请勿混用同名文件。

## 来源和冷构建

- 基准为 main `28da88d2800616033902121877905de6c60aaf07` 加未提交的 J1 工作树。基准本身不包含本次修改。以[本次候选](CANDIDATE_J1.md)和 [224 项清单](CANDIDATE_INPUTS_J1.sha256)共同标识，清单 SHA-256 `a3a66984d07a2bee9d3d69158c4efddf8239c6daf6780a12f5b68dd93f17b92d`。无暂存变更。旧清单 220 项中 19 项变化，另加 4 项。依赖锁定不变。
- 07:33:53，回归和资源回执通过后执行 `node scripts/m11-release.cjs freeze-j1`。依据原清单、增量范围、原始字节和实际基准逐项比对，仓库外封存独立源码树。复用目标的拒绝测试通过。保留候选目标供摘要核对和测试宿主使用，正式 CARGO_TARGET_DIR 为从未存在的另一外部目录。封存源码路径对应替换 Rust 根路径映射，调整 CL 裁剪路径。其余工具链及配置见本次候选。
- 07:33:54～07:45:32，执行 `node scripts/m11-release.cjs build-j1`，内部 `cargo build --locked --offline --release --bin PlaytimeAtlas` 耗时 696.112 秒。新编 openssl-src 400.1.0+4.1.0、openssl-sys 0.9.119、libsqlite3-sys 0.41.0 和主程序。未从测试目标或历史正式包复制库或 EXE。构建回执 `a101dbe4-5355-4e01-bd46-0cd3cbbc3be5`。
- `--version` 返回 PlaytimeAtlas 1.1.1。dumpbin 确认 8664 x64、Windows GUI、DialogBoxIndirectParamW、ShellExecuteW、CryptProtectData。导入 Windows 系统库、CRT 和 VCRUNTIME140.dll 等，无单独 OpenSSL、SQLite 或 SQLCipher 动态库。核对本次 vendored 标记、静态链接指令及目标中的库。

| 原生依赖 | 字节 | SHA-256 |
| --- | ---: | --- |
| sqlcipher.lib | 5332472 | `5ff556fff90d0ca4507b3ca7079004a561b9cf7dffde64df129f885b99fe7ae0` |
| libcrypto.lib | 58999700 | `c21807ad92b58efba1a0411f8e04e1521150d9a3456fb3306fd36e2e459615cf` |
| libssl.lib | 15176242 | `1ae34c51da140ad74fa1475a8ef9d58efd7e055792262b1de9bc9ff843ea6c07` |

测试候选和正式程序各 7752192 字节。逐段比对，.text、.data、.pdata、.reloc 全部相同。去除 PE、调试时间戳及 CodeView 标识后，.rdata 仅差 6 字节，均来自 OpenSSL 构建时间（18:51:17 与 21:39:05 UTC）。只保留 PDB 基名，无私有构建路径。绝对路径候选为 OpenSSL 默认安装位置。

## 打包与摘要

07:35 重新执行 notices。核对锁定的 31 个包、36 份本地许可文本和 Rust 许可 265 区段，同版 COPYRIGHT-library.html 摘要 `626556344c12679d7cab2c1aa2ce80de01937b62c2c88c62f0650a469be18799`。依赖未变，重新生成的声明字节与历史版一致。保留上游署名和许可证邮箱。

07:45:55～07:46:27，按 [RELEASE 第 3 节](RELEASE.md) 传入已经验证的 EXE 摘要、重新生成的声明及空白外部输出位置，执行 package-m11.ps1、audit、隐私复核、smoke。新 ZIP 根目录只有下表前四项。逐项只读校验、解包比较并复核打包前后工作树、封存源、候选与正式回执。外置 SHA256SUMS.txt 仅含小写 ZIP 摘要、两个空格和文件名一行。

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| PlaytimeAtlas.exe | 7752192 | `457e7126a845ef99c5359213d0d870491dd3eb12743803cf0d0da1d793e49ce1` |
| LICENSE | 1067 | `0431423ddf9486a96636cd03d2fc79e32be294947b63e81cf6c8098b9f336a3f` |
| QUICKSTART.md | 24141 | `93c05b8df9c9cd09b1ca22a71640fdfbfaf5b2082a48ae5b0316bf148e3c93e4` |
| THIRD-PARTY-NOTICES.txt | 1470983 | `f763e7b894eeddda2825a422e0f8e877ef77b32d112feb406a1d5945e42bb4eb` |
| SteamPlaytimeAtlas-v1.1.1-windows-x64.zip | 3421039 | `b768985e4e143e0368d8f025e72388acd5633bff97b179ed2cd14f5ddfd84fa9` |
| SHA256SUMS.txt | 109 | `421965dadf8e66b49ddc0386d588439e58731862ed8244aac32284003b176943` |

## 成品验证

解包 EXE 由测试宿主锁定并无参数启动。仅用隔离根、明确的合成本地来源和专用匿名管道交付到无头 Edge，保留产品权限校验。精确命中 m11_smoke::isolated_product，1 通过、0 失败、0 忽略、34 过滤，21.37 秒。每次只派发一次，关页后监听归零。时间为毫秒。

| 场景 | 派发 | 导航 | 交互 | 退出 | 重建 HTML 字节 | 数据版本 |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| 欢迎、同标签浏览和修改 | 353 | 2162 | 打开 42，保存 207，累计 120 分 | 47 | 272609 | 3 |
| 重开和撤销修改 | 148 | 316 | 撤销 208，恢复 90 分 | 72 | 273023 | 4 |
| 新增两场、批量确认 | 278 | 380 | 预览 284，保存 431，累计 130 分 | 64 | 275118 | 6 |
| 从历史整批撤销 | 144 | 592 | 预览 335，保存 382，恢复 90 分 | 52 | 275864 | 7 |

- 两场分别 20 和 30 分钟，重叠 10 分钟。可选数 2→0→2，确认、撤销分别 1 次提交。每阶段重新运行 verify 与 report，核对加密库和默认报告，四份离线副本额外请求和脚本错误均为 0。偏好保存、恢复及 5 项隔离拒绝检查通过。
- 核查包内 4 份文件共 9248383 字节，UTF-8 及二进制双对齐 UTF-16LE 均未发现私人路径、用户标识、令牌和真实库记录。未带入个人 Steam、用户配置、数据库、截图或测试日志。未执行真实桌面、默认浏览器或 Steam 操作，其他未测范围见本次候选。
- 07:46:40，复制两份交付文件到仓库同级新目录 `SteamPlaytimeAtlas-v1.1.1-J1-review`。再次比较 ZIP 与摘要字节，解包到 Windows-x64，逐文件与前次解包比较，复验 `--version`。历史目录和旧包保留。

## 本地审核包交付时的停止点

接入时只读核对 GitHub 和本地，已发布版本与标签仅 v1.0.0，未见同名标签或草稿。未执行提交、推送、标签、草稿、上传和发布。维护者审核后另行决定是否启动 M11K。届时须根据含 J1 的实际来源重核工作树、输入、远端权限、版本、标签和资产，按常规发布流程重新验证，不能把旧预检、旧主线提交或早期程序当成本轮发布证明。
