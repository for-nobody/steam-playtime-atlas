# Steam Playtime Atlas 1.1.0 · Windows 11 x64

## 简体中文

1. **升级前**　在旧托盘菜单选择「安全退出」，结束所有编辑和同步。关闭程序后备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas` 文件夹，保留同一份备份中的 `playtime.db` 和 `playtime.key`。密钥受当前 Windows 用户保护，换账号或重装系统后可能无法恢复。首次写入会升级旧库。1.0 无法读取升级后的库，退回旧版需要恢复升级前的配对备份，升级后新增的记录会丢失。
2. **第一次运行**　解压到本机，双击 `PlaytimeAtlas.exe`。默认同步一次，在同一个浏览器标签核对已有估算。先看日期范围、可见游戏、例外和预计增加的时长。程序只读得到本机还保留的日志，可能只有部分历史。无可核对项时会打开普通报告。
3. **确认**　点「检查历史记录」，按游戏或日期筛选，勾选或全选。跨日场次按当地开始日筛选，整场计入。选定可靠的时区或整场偏移依据，无法确定时仅计入总量，暂不分日。先预览每款游戏、全局去重时长和日期变化，检查跳过原因，再按确认按钮。重叠时间只计一次，游戏累计之和可能更高。结果不明时先查保存状态。保存成功但报告未刷新时只需重建。
   **时间轴为空时**　先查看概览的累计时长和未分日提示。运行 `PlaytimeAtlas.exe --dashboard`，从概览点「补充分日并预览」。核对整场时区或偏移，取消不确定的场次，再确认。此操作不改起止时间和累计时长，可整批撤销。若当前周无活动，点「查看最近有记录的一周」。

4. **继续或撤销**　「稍后处理」会结束本次授权，下次可继续核对剩余的首批记录。「完成」后原页留作只读，日后双击通常打开离线报告。「不再自动引导」会关闭自动提示。用托盘「核对历史记录」或 `PlaytimeAtlas.exe --dashboard` 重新进入。在场次记录的批次历史中可预览并整批撤销。成员变更会阻止撤销，请刷新后逐项核对。
5. **设置**　页面顶部可切换语言。托盘或完整本机编辑中可保存全局偏好。向导和单独打开的离线页仅本页生效。设置中选静态 PNG/JPEG，等到保存成功。离线壁纸、模糊和透明度保存在该浏览器的同一报告位置，换路径、隐私窗口或清除浏览器数据后可能丢失。本机编辑单独保存在加密库中。可选「仅本页试用」，或用「回到内置背景」清除对应副本。
6. **隐私与命令**　直接打开数据目录中的 `Dashboard.html` 始终只读。文件含明文个人历史，复制时不带壁纸，旧副本不会自动更新。请勿分享报告或临时编辑网址。首次向导和编辑使用临时本机连接，网址限 60 秒内兑换一次，空闲 10 分钟、最长 60 分钟。可从托盘结束全部编辑。`--once` 静默同步，`--report` 仅重建，`--tray` 常驻，`--verify` 只读核验，`--help` 查看帮助。

## 繁體中文

1. **升級前**　從舊版系統匣選擇「安全結束」，結束所有編輯與同步。關閉程式後先備份整個 `%LOCALAPPDATA%\SteamPlaytimeAtlas` 資料夾，保留同一份備份中的 `playtime.db` 和 `playtime.key`。金鑰受目前 Windows 使用者保護，更換帳號或重灌後可能無法復原。首次寫入會升級資料庫，1.0 無法開啟升級後的資料庫。還原舊版需使用先前的成對備份，之後新增的紀錄會遺失。
2. **首次使用**　解壓縮到本機後按兩下 `PlaytimeAtlas.exe`。預設會同步一次，有可確認的估算時，在同一個瀏覽器分頁核對日期範圍、遊戲、例外和預計增加的時數。程式只能讀取本機仍保留的記錄檔，可能僅涵蓋部分歷史。若目前沒有可確認的紀錄，會開啟一般報告。
3. **確認**　選擇「檢查歷史紀錄」，依遊戲或日期篩選，勾選或全選。跨日紀錄依當地開始日篩選，整筆計入。選擇可信的時區或整段時間適用的 UTC 時差。無法判斷時可只計入總時數，暫不分配至各日。預覽各遊戲、整體時數及日期的變化，核對略過原因，再按確認。重疊時段僅計一次，各遊戲時數相加可能較高。結果不明時先查詢儲存狀態。已儲存但報告未更新時，僅需重新產生報告。

   **時間軸空白時**　請查看總覽中的累計時數與日期分配提示。執行 `PlaytimeAtlas.exe --dashboard`，在總覽選擇「補充日期分配並預覽」。核對整場時區或時差，取消勾選不確定的場次，再確認。起訖時間與總時數不變，可整批復原。本週沒有活動時可切換至最近有紀錄的一週。
4. **繼續或復原**　「稍後處理」結束此次授權，下次可繼續核對首批剩餘紀錄。「完成」後原分頁可繼續瀏覽，之後通常開啟離線報告。可選擇「不再自動引導」。從系統匣選擇「核對歷史紀錄」或執行 `PlaytimeAtlas.exe --dashboard` 再次進入。在批次歷程預覽並復原整個批次。若其中的紀錄已變動，請重新整理後逐筆檢查。
5. **設定**　在頁首切換語言，可由系統匣或完整本機編輯儲存偏好。引導頁與獨立離線頁的語言僅對該分頁生效。選擇靜態 PNG/JPEG 後，等候儲存完成。離線背景、模糊與不透明度儲存在此瀏覽器的相同報告位置，移動檔案、使用私密視窗或清除資料後可能遺失。本機編輯另存於加密資料庫。可選「僅此頁試用」，或切回內建背景清除對應的圖片。
6. **隱私與指令**　直接開啟資料夾內的 `Dashboard.html` 一律唯讀。報告含未加密的個人紀錄，複製時不含背景圖片，舊副本不會自動更新。請勿分享報告或編輯網址。引導與編輯使用暫時的本機連線，網址限 60 秒內兌換一次，閒置 10 分鐘到期，最多 60 分鐘。可從系統匣結束所有編輯。`--once` 靜默同步，`--report` 僅重建報告，`--tray` 常駐，`--verify` 唯讀驗證，`--help` 顯示說明。

## English

1. **Before upgrading**, exit the old tray app and close all editing and sync sessions. Back up the entire `%LOCALAPPDATA%\SteamPlaytimeAtlas` folder while the app is stopped. Keep `playtime.db` and `playtime.key` from the same backup together. Another Windows account or a reinstallation may be unable to decrypt them. The first write upgrades the library. Version 1.0 cannot read the upgraded database. Rolling back requires the original pair and loses subsequent changes.
2. **Start** by extracting the app locally and double-clicking `PlaytimeAtlas.exe`. By default it syncs once. If there are estimates to confirm, review them in that same browser tab. Check the visible date range, games, exceptions and projected increase. Only readable logs still on this PC are available. They may cover just part of your history. With no eligible records, you get the regular report.
3. **Review history** by filtering games or dates and selecting individual sessions or a group. The start day in recorded local time determines the filter. Confirmation includes the entire session. Choose a reliable time zone or an offset valid for the whole session. If unsure, count only the total and leave the days unallocated. Preview each game's totals, the combined total, daily changes and skipped records before confirming. Overlap counts once in the combined total, so adding game totals can give a larger number. If the outcome is unclear, check save status first. Rebuild only if the changes were saved but the report is stale.

   **If the timeline is empty**, check the lifetime total and any unassigned dates in Overview. Run `PlaytimeAtlas.exe --dashboard` and choose “Preview date assignments” in Overview. Check each time zone or whole-session offset and deselect uncertain sessions before saving. You can undo the batch. Start times, end times and lifetime totals stay the same. Use “View latest active week” to find older activity.
4. **Resume or undo**. Remind me later ends this grant and lets you resume the remaining initial sessions next time. Finish leaves a read-only overview in the same tab. Later launches normally open the offline report. You can also turn off the guide. Use Review play history in the tray or `PlaytimeAtlas.exe --dashboard` to return. In batch history, preview and undo the entire batch. If a member changed, refresh and check the affected records individually.
5. **Settings**. Switch language at the top. The tray and full local editor save the global preference. The guide and offline file change language for the current page only. Choose a still PNG or JPEG and wait for the saved message. Offline images, blur and opacity stay in this browser at this report location. Moving the file, private browsing or clearing site data may prevent recovery. Local editing uses a separate copy in the encrypted library. Try an image on this page only, or restore the built-in background to clear the corresponding saved copy.
6. **Privacy and commands**. Opening `Dashboard.html` directly is always read-only. It contains unencrypted personal history. Copies omit wallpaper and stay frozen. Keep the report and temporary editing links private. The guide and editor use a temporary local connection. A link works once within 60 seconds. Access expires after 10 idle minutes or 60 minutes total. End all editing from the tray. Use `--once` for silent sync, `--report` to rebuild only, `--tray` for background operation, `--verify` for a read-only check and `--help` for options.

## 日本語

1. **更新前**　旧版をタスクトレイから安全に終了し、編集と同期をすべて停止します。`%LOCALAPPDATA%\SteamPlaytimeAtlas` フォルダー全体をバックアップし、同じ時点の `playtime.db` と `playtime.key` を一緒に保管してください。鍵は現在の Windows ユーザーで保護され、別のアカウントや再インストール後の環境では復元できない場合があります。初回の書き込み時にデータベースが更新されます。1.0 では開けないため、旧版に戻すには更新前の両ファイルが必要です。その後の変更は失われます。
2. **起動**　ローカルに展開し、`PlaytimeAtlas.exe` をダブルクリックします。初期設定では一度同期し、確定できる推定記録があれば同じブラウザータブで確認できます。対象期間、ゲーム、例外、追加予定時間を確認してください。この PC に残る読み取り可能なログのみを使用するため、履歴は一部に限られる場合があります。対象がなければ通常のレポートが開きます。
3. **履歴を確認**　ゲームや日付で絞り込み、個別または一括で選択します。日をまたぐ記録は現地の開始日で絞り込み、全体を集計します。確かなタイムゾーンか全期間に適用できる UTC 時差を選びます。不明な場合は合計だけに加え、日別には割り当てません。ゲーム別、全体、日別の変化と対象外の理由をプレビューしてから確定します。全体では重複を一度だけ数えるため、ゲーム別の合算より短くなる場合があります。結果が不明なら保存状況を確認し、保存済みでレポートが古いときは再作成のみ行います。

   **タイムラインが空の場合**　概要で累計時間と日付の割り当てを確認します。`PlaytimeAtlas.exe --dashboard` を実行して概要で「日付の割り当てをプレビュー」を選びます。タイムゾーンか全期間の時差を確認し、不明な記録は選択を外してから保存します。開始・終了時刻や累計時間は変わりません。一括で取り消せます。今週の記録がない場合は直近のプレイ週を表示できます。
4. **再開と取り消し**　「後で確認」で今回の権限が終了し、次回に初回対象の残りを確認できます。「完了」後は同じタブに読み取り専用の概要が残り、次回から通常はオフラインレポートが開きます。自動案内も無効にできます。再度使用するにはタスクトレイの履歴確認か `PlaytimeAtlas.exe --dashboard` を使います。一括操作の履歴から変更を確認し、まとめて取り消せます。対象が変更されていたら更新し、個別に確認してください。
5. **設定**　ページ上部で言語を変更します。タスクトレイと通常のローカル編集では全体の設定を保存できます。案内とオフラインページの言語変更はそのページ限りです。静止画の PNG または JPEG を選び、保存完了を待ちます。オフラインの背景、ぼかし、不透明度は同じブラウザーの同じレポート位置に保存されます。移動、プライベートモード、データ消去後は復元できない場合があります。ローカル編集では暗号化されたライブラリに別途保存します。このページだけで試すことも、標準の背景に戻して保存画像を削除することもできます。
6. **プライバシーとコマンド**　データフォルダーの `Dashboard.html` は常に読み取り専用です。暗号化されていない履歴を含みます。コピーに背景画像は含まれず、自動更新もされません。レポートと一時的な編集 URL は共有しないでください。案内と編集は一時的なローカル接続を使います。URL は 60 秒以内に一度だけ使用でき、権限は無操作で 10 分、最長 60 分で失効します。トレイからすべての編集を終了できます。`--once` は画面を開かず同期、`--report` は再作成のみ、`--tray` は常駐、`--verify` は読み取り専用の検証、`--help` はヘルプ表示です。
