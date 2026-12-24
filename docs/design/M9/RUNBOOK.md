# M9 · Steam Playtime Atlas 1.0.0 首发手册

**顺序固定**　A 本机功能回归 → B 资源记录 → C 在全新目录重编译、打包、发布。仅 C 最后一步需要对 GitHub 写入。使用 [任务入口](../../tasks/README.md) 回填。

只用 Windows 11 x64 普通用户本机。**没有虚拟机步骤。** 不调用 M8 的 Candidate、Desktop、封存包或历史 VM 驱动，不执行全局 `--ignored`。不重开 M6–M8 的历史阻塞，也不据此判断 M9 失败。本轮不做优化、第二轮 Debug 全测、30 分钟稳态、12 小时长跑、十年数据压力或系统级监测。

## 1　接入与准备

1. 增量包以 M8 归档快照 `9364d46d72d96210f7d1a091b88901912dae6263` 为参考。实际待发布提交以第 4 节的 Git 记录为准。解压到仓库外，先比对既有文件再合并到同名相对路径。若仓库已前进，保留用户改动，按差异合并。根清单与锁文件只改本项目版本并声明 MIT，测试入口只增加一个资源模块。M0 的排期和许可待定为历史记录。
2. 由 x64 Developer PowerShell 在仓库根执行，使用本机 MSVC、Windows SDK、Rust stable MSVC、Cargo、Perl、独立普通 SQLite CLI、Node.js、Playwright 与本机 Edge。已有 Playwright 可通过 `NODE_PATH` 指向仓库外模块。明确配置 `OPENSSL_SRC_PERL` 与 `ATLAS_TEST_SQLITE3` 的绝对路径。只在准备依赖时按需运行 `cargo fetch --locked --target x86_64-pc-windows-msvc`，之后 Cargo 用离线锁定模式。
3. 使用可信的本地短路径。Cargo 缓存、TEMP 和目标目录均在仓库外。检查 Cargo 配置没有改写 build-dir、target、编译器包装器或原生库来源。沿用仓库 `.cargo/config.toml`。在新终端中处理残留的测试变量和 OpenSSL 预编译目录覆盖，不更改系统永久设置。禁止输入真实日志、启动真实采集或修改系统浏览器关联。测试只走合成夹具与临时浏览器资料。
4. 核对 `git status --short --untracked-files=all`、`git diff` 与 `git diff --cached`。在本轮上下文已有授权的范围内操作版本库。单独核对待提交的新文件与历史跟踪内容，避免个人数据进入公开标签。原始构建与测试输出留在本地。以下片段共用同一 PowerShell 会话，按节运行。任何失败先定位该步，不得直接运行后续发布命令。

```powershell
$ErrorActionPreference = 'Stop'
$root = (Get-Location).Path
$work = Join-Path $env:TEMP ('atlas-m9-' + [guid]::NewGuid().ToString('N').Substring(0,8))
$null = New-Item -ItemType Directory -Path $work
$env:OPENSSL_RUST_USE_NASM = '0'
$env:CARGO_TARGET_DIR = Join-Path $work 'tests'
$testDir = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$env:USERPROFILE=/local"
    "--remap-path-prefix=$work=/build"
    "--remap-path-prefix=$root=/source"
) -join [char]31
function Invoke-AtlasStep([string]$Mode) {
    # Trim native __FILE__ paths as well as Rust source paths.
    $previousCL = $env:CL
    try {
        $trim = '/d1trimfile:"' + $env:CARGO_TARGET_DIR.TrimEnd('\') + '\\"'
        $env:CL = ("$previousCL $trim").Trim()
        & node.exe .\scripts\m9-release.cjs $Mode
        if ($LASTEXITCODE -ne 0) { throw "M9 step failed: $Mode" }
    } finally {
        $env:CL = $previousCL
    }
}
```

工作目录只作示例，过长时改用本机有写入权的短目录。自定义 `CARGO_HOME`、`RUSTUP_HOME` 等还应按实际位置映射。保持测试和正式构建参数一致。已有经核实的仓库外 Release 测试缓存可以供 A、B 复用。正式构建单独使用从未存在的目录。不要对整个工作区执行 `cargo clean`。

本机 MSVC 14.52 的 OpenSSL 头文件会把构建路径写进 EXE。上面的 `/d1trimfile` 仅针对本次目标目录。首次使用或变更该参数时换新目录编译，分别扫描测试与正式 EXE 的 UTF-8、UTF-16LE 路径和 PDB 引用。以成品检查为准。

## 2　A · 本机功能回归

```powershell
Invoke-AtlasStep test
$testExe = Join-Path $testDir 'release\PlaytimeAtlas.exe'
$testSha = (Get-FileHash -LiteralPath $testExe -Algorithm SHA256).Hash
```

- `test` 包含 `check`，会核对 1.0.0、MIT、JS 语法、M8 编辑数值与 M7 统计。其他系统可单独执行 `node scripts/m9-release.cjs check`，只算这一小部分。
- 实际 Rust 命令为 `cargo test --locked --offline --release --all-targets -- --test-threads=2 --format pretty`。测试编译是跑功能回归的必要准备。只跑一次普通测试集。它覆盖自动化功能，使用合成目录、独立 SQLite 对照和无头浏览器。R14 当时的 41 项只是旧候选子集。
- 脚本核对各目标汇总、12 个关键测试名和两项有意忽略的测试。默认略过 `desktop::m8d_01_desktop` 与 `m9_resources::record`。前者排除，后者紧接着单跑。测试清单若有变化先对照源码和测试输出，不靠降低要求或补写回执通过。核对真实通过数，不沿用旧计数。
- 保留代码状态、锁文件摘要、环境、测试构建耗时和 EXE 指纹。发现实质缺陷先保留原证据，最小修复后重跑受影响路径和最终回归。缺工具只阻塞实际受影响项。

## 3　B · 资源记录

```powershell
if ($testSha -ne (Get-FileHash -LiteralPath $testExe -Algorithm SHA256).Hash) { throw 'Test EXE changed' }
Invoke-AtlasStep record
```

脚本只选择 `cargo test --locked --offline --release --test resident_product -- --ignored --exact m9_resources::record --nocapture --test-threads=1`。使用项目原有隔离夹具、一个已结束的合成场次及明确的合成 Steam 目录。脚本不启动实际托盘或默认浏览器。

| 输出 | 对象与读法 |
| --- | --- |
| `M9 WORKER` 三行 | Release 测试宿主里的真实常驻采集逻辑，含测试框架，不含托盘 UI 和浏览器。稳定 15 秒，观察 60 秒，每 5 秒取样。CPU 为进程时间差除以实际秒数和逻辑核数再乘 100。内存用十进制 MB，记录均值、峰值、变化量与私有提交峰值。进程写入按字节，句柄和线程记起止数 |
| `M9 PRODUCT` 一行 | 采集进程正常退出后，由本轮测试构建的产品 EXE 对合成库执行一次 `--report`。记录从进程启动到观察到退出的耗时（微秒，约 10 毫秒轮询粒度）、EXE 和 HTML 字节数，核对业务数据版本不变。重建路径不发现 Steam |
| 退出码与清理 | 回归与资源脚本均应为 0。计数器不可用、测试进程提前退出、夹具清理异常均不得登记为有效样本。处理本机问题后只补失败部分 |

采样子进程上限 120 秒，重建子进程上限 30 秒，超时按测量失败处理。抄录样本，不设新性能阈值，不因偏高直接进入优化。一次短测不能判断长期泄漏。若确有同源、已在运行的测试版托盘，可选择复用 `scripts/measure-m6.ps1` 对它做只读采样并单列。无需为此启动真实采集。A、B 到此结束。

## 4　C · 固定源码后完整重编译

核实版本、许可证、发布说明、手册与产品变更已进入待发提交。检查 `git diff --check` 和 `git diff --cached --check`。只提交经授权和审核的范围，避免 `git add .`。优先从干净的正式仓库工作树构建。另存 C 的回填记录，发布后更新原卡，不因此移动已发布标签。若实际发布代码、依赖、功能开关或构建参数有变化，重新匹配 A、B 的证据。

```powershell
$commit = git rev-parse --verify HEAD
if ($LASTEXITCODE -ne 0) { throw 'Cannot identify release commit' }
$changes = git status --porcelain --untracked-files=all
if ($LASTEXITCODE -ne 0 -or $changes) { throw 'Review uncommitted release inputs first' }
$env:CARGO_TARGET_DIR = Join-Path $work 'final'
Invoke-AtlasStep build
$exe = Join-Path $env:CARGO_TARGET_DIR 'release\PlaytimeAtlas.exe'
$exeSha = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$zipName = 'SteamPlaytimeAtlas-v1.0.0-windows-x64.zip'
$notes = Join-Path $root 'docs\design\M9\RELEASE_NOTES.md'
```

`build` 自行创建新目标目录，若已存在即停止。失败后另取新名字。执行 `cargo build --locked --offline --release --bin PlaytimeAtlas`，读取正式 EXE 的 `--version`、大小、SHA-256 和 `dumpbin /dependents`。不套用旧脚本的 120 秒超时。允许 Cargo 读取锁定的依赖源码缓存，禁用增量和旧编译产物复用。验证实际编译了 SQLCipher 与 vendored OpenSSL。冷编译时间单列。

记录 A 的 `$testSha` 和本节 `$exeSha`，两次编译的字节可能有差异。核对差异来源，勿将 B 的数字写成最终分发文件的精确测试值。从这一节起，分发包、草稿与回下载的 EXE 必须逐字节对应 C。检查正式 EXE 内的个人绝对路径、调试符号引用、账号等，包括 UTF-8 和 UTF-16LE。确有泄露先修复重建。若依赖额外 DLL，先确认来源、分发许可与运行前提并更新清单，不能随意打包系统文件。

## 5　C · 分发包

- 在本次正式构建环境查看 `cargo tree --locked --offline --target x86_64-pc-windows-msvc -e normal,build` 及 `cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc`。后者含本机路径，留在本地。
- 由执行发布的 Codex 根据实际分发依赖的授权文件，在仓库外的 `$work` 生成和审核 `THIRD-PARTY-NOTICES.txt`，用 UTF-8 收录相应的版权、许可、免责声明和需要的 NOTICE。注意 SQLCipher、静态 OpenSSL、Rust 运行库和实际链接的其他组件。锁文件存在两条 sqlcipher-src，按目标依赖树与原生编译结果选取，不按最高版本猜。根 MIT 仅覆盖本项目。参阅 [SQLCipher 授权说明](https://www.zetetic.net/sqlcipher/license/)。
- 核对 [使用指南](QUICKSTART.md) 和 [发布文案](RELEASE_NOTES.md)。只有确认声明来源与内容后才运行打包脚本。脚本中的关键词核对只防误传空稿。

```powershell
$notice = Join-Path $work 'THIRD-PARTY-NOTICES.txt'
$out = Join-Path $work 'distribution'
& .\scripts\package-m9.ps1 -ExpectedExeSha $exeSha -NoticeFile $notice -OutDir $out
$zip = Join-Path $out $zipName
$sum = Join-Path $out 'SHA256SUMS.txt'
$zipSha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath $sum -Raw).Trim() -cne "$zipSha  $zipName") { throw 'Checksum mismatch' }
```

本地目录 `stage` 与 `unpacked` 分别核验清单及四份文件的内容。ZIP 内只放 `PlaytimeAtlas.exe`、`LICENSE`、`THIRD-PARTY-NOTICES.txt` 和 `QUICKSTART.md`。上传仅限 `$zip` 与 `$sum`。任务包、源码快照、测试产物、PDB、个人路径、报告、日志、数据库和密钥均不得混入。

## 6　C · GitHub 正式发布

仅在 A、B、C-01、C-02 通过并具备对应授权后写入远端。先用 `gh auth status`、`git remote -v`、`gh repo view for-nobody/steam-playtime-atlas` 确认身份、可写仓库、可见性及实际推送目标。勿变更仓库可见性或安全设置。检查标签触发的工作流，避免重复上传。按仓库流程送达固定提交，确保该提交已在获准的远端分支。分支受保护时沿用审查流程。若合并改写了提交，重新核对实际源码及构建来源。

下列命令按步骤使用，不能全部粘贴后无人核对。先查本地和远端同名标签、已有草稿和正式版。有同名发布时先比对，目标不同立即停下，不覆盖或强推。已完成的步骤只复核。网络或权限异常不能解释为标签不存在。

```powershell
$repo = 'for-nobody/steam-playtime-atlas'
$tag = 'v1.0.0'
function Invoke-AtlasNative {
    param([string]$Tool, [string[]]$Arguments)
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool failed" }
}
Invoke-AtlasNative git @('tag','--list',$tag)
Invoke-AtlasNative git @('ls-remote','--tags','origin',"refs/tags/$tag","refs/tags/$tag^{}")
Invoke-AtlasNative gh @('release','list','-R',$repo,'--limit','100')
```

仅当目标正确、提交已在远端且确认新建时，创建注释标签并只推送该标签。核对新标签指向的提交，再创建草稿。

```powershell
Invoke-AtlasNative git @('tag','-a',$tag,$commit,'-m','Steam Playtime Atlas 1.0.0')
Invoke-AtlasNative git @('push','origin',"refs/tags/$tag")
function Test-AtlasTag {
    $rows = @(Invoke-AtlasNative git @('ls-remote','--tags','origin',"refs/tags/$tag","refs/tags/$tag^{}"))
    $peeled = @($rows | Where-Object { $_.EndsWith('^{}') })
    $resolved = if ($peeled.Count -eq 1) { $peeled[0] } elseif ($rows.Count -eq 1) { $rows[0] } else { throw 'Ambiguous tag' }
    if (($resolved -split '\s+')[0] -cne $commit) { throw 'Remote tag mismatch' }
}
Test-AtlasTag
Invoke-AtlasNative gh @('release','create',$tag,$zip,$sum,'-R',$repo,'--verify-tag','--draft','--title','Steam Playtime Atlas 1.0.0','--notes-file',$notes)
```

查看实际草稿文字和附件。以下函数先核对版本状态与两个资产名，再比对回下载的 ZIP 和校验文件。若本机 CLI 无法按标签下载草稿，按该草稿的资产 ID 单独下载并执行同样比对，保留草稿直至核实。

```powershell
function Test-AtlasRemote([bool]$Draft, [string]$Folder) {
    Test-AtlasTag
    $view = Invoke-AtlasNative gh @('release','view',$tag,'-R',$repo,'--json','tagName,isDraft,isPrerelease,assets,url') | ConvertFrom-Json
    $names = @($view.assets | ForEach-Object { $_.name })
    if ($view.tagName -cne $tag -or $view.isDraft -ne $Draft -or $view.isPrerelease -or
        $names.Count -ne 2 -or $names -cnotcontains $zipName -or $names -cnotcontains 'SHA256SUMS.txt') {
        throw 'Release metadata mismatch'
    }
    $dir = Join-Path $work $Folder
    $null = New-Item -ItemType Directory -Path $dir
    Invoke-AtlasNative gh @('release','download',$tag,'-R',$repo,'--dir',$dir,'--pattern',$zipName,'--pattern','SHA256SUMS.txt')
    foreach ($name in $names) {
        $a = (Get-FileHash -LiteralPath (Join-Path $dir $name) -Algorithm SHA256).Hash
        $b = (Get-FileHash -LiteralPath (Join-Path $out $name) -Algorithm SHA256).Hash
        if ($a -ne $b) { throw 'Asset mismatch' }
    }
    Write-Output $view.url
}
Test-AtlasRemote $true 'draft-check'
```

确认目标和草稿一致后执行正式发布，立即回读。若发布已完成但验证失败，先记录已公开状态并排查，不能重发或自动删除标签。

```powershell
Invoke-AtlasNative gh @('release','edit',$tag,'-R',$repo,'--draft=false','--prerelease=false','--latest')
Test-AtlasRemote $false 'published-check'
```

核对正式发布页面与 Latest 标记、下载文件名和校验值。将真实 URL、提交、EXE 与 ZIP 指纹、资源记录和限制回填给维护者。网络故障时先读回远端状态，再决定续传或续验。无授权时只交付本地产物。不得覆盖同名发布，未经批准不删除既有内容。收尾按索引移动原卡。

GitHub CLI 参考文档见 [create](https://cli.github.com/manual/gh_release_create)、[view](https://cli.github.com/manual/gh_release_view)、[download](https://cli.github.com/manual/gh_release_download)、[edit](https://cli.github.com/manual/gh_release_edit)。
