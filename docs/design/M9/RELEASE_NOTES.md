# Steam Playtime Atlas 1.0.0

首个正式版，适用于 Windows 11 x64。下载 **SteamPlaytimeAtlas-v1.0.0-windows-x64.zip**，解压后双击 `PlaytimeAtlas.exe`。初始设置下，程序会读取本机可用的 Steam 日志并打开报告。如缺少依赖，请安装微软 x64 Visual C++ 运行库。

- 用 `--tray` 在托盘持续记录。可随时暂停、继续和退出。
- 离线报告展示活动日历、逐游戏统计和场次记录。多款游戏同时运行时，全局总时长只计算一次重叠时间。
- 首次同步后，用 `--dashboard` 打开本机编辑。保存前可预览影响，之后可查看修改历史或撤销。

**数据与限制**　历史覆盖取决于本机留存的日志。数据库受当前 Windows 账户保护，生成的 HTML 包含明文个人历史。请勿分享报告或编辑链接。首版的验证范围限于本机功能回归和短时资源记录，不涵盖虚拟机兼容性、独立网络监测或长时间负载。

## First stable release

Extract the Windows x64 ZIP and open `PlaytimeAtlas.exe`. The default first run syncs available Steam logs and opens a private report. Use `--tray` for continuous recording or `--dashboard` to preview and save corrections. The global total counts overlapping playtime once.

History depends on locally retained logs. The database is tied to your Windows user account. The HTML report contains unencrypted personal data. Keep reports and editing links private. This release focuses on local regression checks and short resource samples. VM compatibility, independent network monitoring and long-duration workloads are outside this release’s test scope.

## 校验下载 / Verify your download

将 ZIP 与 `SHA256SUMS.txt` 放在同一目录。在 PowerShell 中运行下方命令，核对输出与校验文件。Compare the result with `SHA256SUMS.txt`.

```powershell
Get-FileHash .\SteamPlaytimeAtlas-v1.0.0-windows-x64.zip -Algorithm SHA256
```

MIT · Third-party notices and a bilingual quick start are included in the Windows ZIP.
