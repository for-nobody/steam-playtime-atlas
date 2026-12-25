# Steam Playtime Atlas 1.1.1 · Windows 11 x64

## 简体中文

从公开版 **v1.0.0** 可直接升级到 **v1.1.1**。v1.1.0 是未公开发布的内部候选版，无需安装。解压 Windows x64 压缩包后，请先阅读随包的 `QUICKSTART.md`。

**升级前**　等待保存与同步完成，关闭所有应用页面，在托盘选「安全退出」。确认所有实例已退出，备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas`，保留原 NTFS 所有者和访问权限。请将同一次备份的 `playtime.db` 和 `playtime.key` 成对保管。密钥受当前 Windows 用户的 DPAPI 保护，更换账户、电脑或重装系统可能导致无法恢复。

首次写入会升级 v1.0.0 的库。内部候选版的 v2 库可继续使用。回退时先退出所有实例，另存当前目录，用原电脑、原 Windows 账户还原升级前的完整备份与权限，再运行旧版。回退会丢失备份之后的修改。请勿用旧程序直接打开已升级的库。

### 自 v1.0.0 以来的变化

- **双击即可查看和修改。** 默认双击 `PlaytimeAtlas.exe` 同步一次并打开概览。首次有可确认的历史估算时，先核对预计时长，全部或分批导入，也可稍后继续。导入后在同一标签点开场次即可修改或补填时间，自动预览后再确认保存。
- **按筛选结果批量确认。** 「场次记录」里有可确认的估算时，点「批量确认」逐场勾选或全选。全选包含尚未加载的匹配场次，跳过隐藏的短场次。点「确认所选」即可看到去重后的净增时长，核对后点「确认计入」。超过 10,000 场时分批确认，每批可单独撤销。
- **浏览和编辑更顺手。** 欢迎卡与左上角使用相同的三条渐变斜杠。宽屏导航固定在左侧，窄屏在顶部横排。鼠标靠近游戏列表时，列表保持原位。单场分日使用统一的编辑卡片，修改时间时底部操作栏与圆角边框贴合。
- **从总时长查到每一场。** 概览显示扣除重叠后的时长。可以从活动图、日历或游戏排行进入对应记录，按游戏、日期或待处理状态筛选。若时长可靠但日期依据不足，可以先计入总量，之后再分配到具体日期。单场和整批修改均可核对后撤销。
- **按自己的习惯启动。** 在「设置 → 常规 → 双击程序时」可选择直接打开应用、让 Windows 在启动时询问或在后台运行。启动选择框默认关闭，启用后可只查看已有的离线报告。登录启动单独设置。界面和使用帮助支持简体中文、繁體中文、English、日本語。

### 隐私、限制与验证

按需浏览时，应用仅在本机临时运行，浏览期间不持续采集。关闭最后一个应用标签或结束浏览后退出，异常关闭可能需等到超时。已启用的托盘仍会运行。请勿分享临时网址。**`Dashboard.html` 含未加密的私人历史。** 直接打开文件或副本只读，不连接应用。旧副本不会随原库更新。离线外观设置依赖当前浏览器和文件位置，移动文件、隐私浏览或清除数据可能使设置失效。

历史受本机仍可读取的 Steam 日志限制。缺失、冲突或不可靠的时间仍需逐场核对。若保存结果未知，请先查询原操作。已保存但离线报告过期时，仅重建报告即可。

本轮在 Windows 11 x64 上使用隔离的合成记录、加密数据库和无头 Edge，验证了旧库升级、首次导入、本机浏览、四语界面、修改与撤销、日历统计和独立文件只读。未进行真人桌面操作或读屏体验评测，也未覆盖虚拟机、长期压力测试和独立的系统级网络监测。

## English

Upgrade directly from the public **v1.0.0** release to **v1.1.1**. You can skip v1.1.0, an unpublished internal candidate. Extract the Windows x64 ZIP and read the included `QUICKSTART.md` before launching.

**Before upgrading**, wait for saves and syncs to finish, close all app tabs and choose **Exit safely** in the tray. Once all instances have stopped, back up the entire `%LOCALAPPDATA%\SteamPlaytimeAtlas` folder, preserving NTFS ownership and permissions. Keep `playtime.db` and `playtime.key` from the same backup together. Windows DPAPI protects the key for the current user. Switching accounts or PCs or reinstalling Windows can prevent recovery.

The first write upgrades a v1.0.0 library. Libraries using the internal candidate’s v2 format remain compatible. To roll back, stop all instances, set the current folder aside and restore the complete pre-upgrade backup with its permissions on the original PC under the original Windows account. Only then run the old app. Changes since the backup will be lost. Never open a migrated library with the old app.

### Changes since v1.0.0

- **Open and edit in one tab.** By default, double-clicking `PlaytimeAtlas.exe` syncs once and opens Overview. If there are eligible historical estimates on first use, check the projected time and import all, choose a batch or resume later. Expand a session in the same tab to edit or fill in times. Review the automatic preview before saving.
- **Confirm estimates in bulk.** In **Sessions**, choose **Confirm in bulk** to pick estimates individually or select every eligible match. This includes sessions that have yet to load and skips hidden short sessions. Choose **Confirm selected** to see the change in total playtime after overlaps are removed. Choose **Confirm and count** to save. For more than 10,000 sessions, confirm and undo each batch separately.
- **Keep your place while browsing.** The welcome card now shares the three-stripe logo in the top left. Navigation stays on the left on wide screens and across the top on narrow screens. The game list stays put as you move the pointer over it. Date assignments use the same layout as other edits, and the time editor’s action bar follows the rounded corners of the form.
- **Trace a total back to a session.** Overview counts overlapping time once. Follow an activity chart, calendar date or game ranking to the records behind it. Filter by game, date or sessions needing attention. A reliable duration with an uncertain date can count toward the total until you can assign it to days. Review and undo a single change or a whole batch.
- **Choose how to start.** Under **Settings → General → When I double-click the app**, open the app directly, ask at startup or run in the background. The optional Windows startup dialog is off by default. Enable it to choose the last saved offline report on launch. Starting at Windows sign-in is a separate setting. The interface and help are available in Simplified Chinese, Traditional Chinese, English and Japanese.

### Privacy, limitations and testing

On-demand browsing runs the app temporarily on this PC without continuous collection. It exits when you end browsing or close the last app tab. After a crash, cleanup may wait for the timeout. An enabled tray app keeps running. Keep temporary URLs private. **`Dashboard.html` contains unencrypted personal history.** Opening the file or a copy directly is read-only and does not connect to the app. Old copies stay unchanged. Offline appearance settings depend on the browser and file location. Moving the file, private browsing or clearing data can make those settings unavailable.

History depends on the Steam logs still readable on this PC. Missing, conflicting or unreliable times need individual review. If a save is uncertain, check its status first. If the change was saved but the offline report is stale, rebuild just the report.

Local tests on Windows 11 x64 used isolated synthetic records, encrypted databases and headless Edge. They covered library upgrades, first imports, local browsing, all four interface languages, edits and undo, calendar totals and read-only offline files. This round did not include hands-on desktop or screen reader evaluations, virtual machines, extended stress tests or independent system-wide network monitoring.
