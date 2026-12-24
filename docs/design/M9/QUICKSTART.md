# Steam Playtime Atlas 1.0.0

Windows 11 x64 · MIT · [GitHub](https://github.com/for-nobody/steam-playtime-atlas)

## 中文

把 ZIP 的全部文件解压到同一个本地文件夹。以日常使用 Steam 的普通 Windows 账户运行。程序依赖 x64 Microsoft Visual C++ 运行库。若系统提示缺少运行库，请从微软获取。

**第一次使用**　双击 `PlaytimeAtlas.exe`。在初始设置下会读取本机可用的 Steam 游戏进程日志、生成报告、用默认浏览器打开，然后退出。历史从日志可见的记录开始。日志已轮换、缺失或来源不可用时，统计可能不完整。它与 Steam 账户页面显示的总时长可能不同。

在解压目录打开 PowerShell。以下各行按需单独运行。

| 命令 | 用途 |
| --- | --- |
| `.\PlaytimeAtlas.exe --tray` | 在托盘持续记录。可暂停、继续补读或从菜单安全退出 |
| `.\PlaytimeAtlas.exe --once` | 静默同步并刷新报告 |
| `.\PlaytimeAtlas.exe --report` | 从已有数据库重建报告，不重新读取 Steam 日志 |
| `.\PlaytimeAtlas.exe --dashboard` | 已有记录时，临时在默认浏览器中打开本机编辑 |

**查看与编辑**　直接打开 `%LOCALAPPDATA%\SteamPlaytimeAtlas\Dashboard.html` 可离线查看。编辑时在场次记录中核对时间、偏移与预览，再确认保存。可检查版本历史或撤销。使用页内关闭按钮或托盘的「结束全部编辑」结束授权。直接关闭浏览器可能要等到超时才会释放授权。刷新页面后如需编辑请重新进入。

**保护隐私**　数据库受当前 Windows 账户保护，复制数据库文件不能保证在其他账户或重装系统后恢复。报告是明文快照，复制件不会随原库更新。不要分享编辑网址、报告、密钥、数据库或个人日志。移除程序前先从托盘退出，解压目录与个人数据目录分开存放。

## English

Extract the ZIP into one local folder. Run it under your regular Windows account. If required, install the x64 Microsoft Visual C++ runtime from Microsoft.

Double-click `PlaytimeAtlas.exe` to sync available Steam process logs and open a report with the default settings. Retained logs may cover only part of your history. Overlapping sessions count once in the global total.

Use `--tray` to keep recording, `--once` for a silent sync, or `--report` to rebuild the report from the existing database. After the first sync, use `--dashboard` to preview and save corrections in a local browser session. Close editing in the page or end all editing sessions from the tray. Exit the tray before removing the application.

The offline report at `%LOCALAPPDATA%\SteamPlaytimeAtlas\Dashboard.html` contains unencrypted personal history. Keep it, your logs, editing links, database and keys private. The database is tied to your Windows user account. Copying the database alone does not guarantee recovery.
