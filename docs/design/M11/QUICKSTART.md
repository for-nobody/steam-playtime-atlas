# Steam Playtime Atlas 1.1.1 · Windows 11 x64

## 简体中文

**升级前先备份。** 等待保存和同步完成，关闭所有本机页面，在托盘选「安全退出」。确认所有实例已退出，再用能保留 NTFS 所有者和访问权限的工具，备份整个 `%LOCALAPPDATA%\SteamPlaytimeAtlas` 文件夹。`playtime.db` 和 `playtime.key` 必须来自同一次备份。Windows DPAPI 按当前用户保护密钥，换电脑、换账户或重装系统都可能无法解密。

### 打开并导入

1. 将压缩包解压到本机，双击 `PlaytimeAtlas.exe`。默认同步一次，在浏览器打开本机页面。只能读取这台电脑还保留的 Steam 日志，历史可能不完整。如果没有可导入的估算记录，会直接进入「概览」。
2. 首次出现欢迎页时，核对日期、场次和预计时长，点「全部导入并查看概览」。也可以在「查看游戏 → 自定义选择和日期」调整范围，再按显示的场次数导入。选「稍后再说」可在概览点「继续核对历史」。以后正常双击直接进入概览。
3. 总时长里重叠的时间只算一次。日期依据不足时，已知时长可只计入总量。仅在能确认整场时差时才选固定 UTC 偏移。需要帮助时，请打开「使用帮助」。宽屏导航固定在左侧，窄屏导航横排在顶部。

### 批量确认估算

1. 打开本机应用的「场次记录」，按游戏或日期筛选。有可直接确认的估算时，点「批量确认」。逐场勾选，或点「全选」选中筛选范围内所有可确认的场次，包括尚未加载的场次。隐藏的短场次不在其中。全选后再点一次可清空。
2. 点「确认所选」，核对场数、游戏数和扣除重叠后的净增时长。跨出所选日期的场次按整场计入。点「确认计入」才会保存。超过 10,000 场时，按提示分批确认，每批可单独撤销。
3. 在确认卡点「取消」保留勾选。再点「取消」退出选择并清空勾选。也可以按 Esc 逐层返回。

### 修改或撤销

- 从「活动日历」选一天，再点「查看场次」，或直接进入「场次记录」。展开一场，选「修改时间」，必要时展开「更多操作」。缺少终点时可点「补填结束时间」。仍在进行的场次请等到结束并同步后再修改。
- 调整时间后检查自动预览，选「确认保存」或「取消」。发生冲突时重新核对记录。结果不明时先点「查询保存结果」，若连接已断则重新打开应用核对历史，避免重复提交。记录已保存但报告过期时，在「设置 → 数据管理 → 维护与日期归属」选「仅重建离线报告」。
- 撤销单场修改，在该场选「更多操作 → 撤销上次修改」。整批导入请在「设置 → 数据管理 → 操作历史」展开对应批次，选「预览整批撤销」，核对后点「整批撤销」。其中任一场次已变化时，整批撤销会被阻止。

### 浏览、离线文件与后台记录

按需浏览期间，程序暂时在本机运行，没有持续采集。请勿分享临时网址。点「结束本次浏览」或关闭最后一个应用标签页即可退出。异常关页可能要等到超时。空闲 10 分钟或累计 60 分钟后浏览结束，重新打开程序即可再次同步和浏览。

在「设置 → 常规」可切换「显示语言」。「双击程序时」的选择从下次双击起生效。

- 「直接打开应用」为默认值，也可用它关闭启动选择框。
- 「启动时让我选择」会显示 Windows 选择框。「打开应用」进入正常流程。「查看离线报告」只打开数据目录中已有的 `Dashboard.html`。报告不可用时先打开应用。「取消」只结束本次启动。
- 「在后台运行」启用托盘记录。右键托盘图标，选「打开 Playtime Atlas」返回应用，也可暂停、继续或「立即同步」。打开应用会保留暂停状态。关页后托盘仍运行，选「安全退出」结束。「高级」里的「登录 Windows 时启动」需单独开启。

**离线文件含未加密的私人游玩历史，请妥善保管。** 直接打开 `Dashboard.html` 或副本只能查看记录，不会连接程序、同步或修改本机记录。副本不会随原库更新。看到只读提示时，重新打开应用才能修改。

**恢复备份**　退出所有实例，先将现有目录另存，再在原电脑、原 Windows 账户下把整份备份连同原权限还原到原位置。首次写入会升级 v1.0.0 的库。若要回退，请先还原升级前的备份，再运行旧版。备份后的更改将丢失。切勿用旧程序打开已升级的库。

### 命令行附录

每次可给 `PlaytimeAtlas.exe` 加一个选项，跳过启动选择框。`--once` 静默同步一次，`--report` 仅重建报告，`--tray` 在后台运行，`--verify` 只读核验已有库，`--dashboard` 打开已有库的本机编辑，`--help` 显示帮助，`--version` 显示版本。

## 繁體中文

**升級前請先備份。** 等候儲存和同步完成，關閉所有本機頁面，從系統匣選擇「安全結束」。確認所有執行中的 Playtime Atlas 都已結束後，使用可保留 NTFS 擁有者與存取權限的工具，備份整個 `%LOCALAPPDATA%\SteamPlaytimeAtlas` 資料夾。`playtime.db` 和 `playtime.key` 必須來自同一次備份。Windows DPAPI 會為目前使用者保護金鑰，更換電腦、帳號或重灌系統後可能無法解密。

### 開啟與匯入

1. 將壓縮檔解壓縮到本機，按兩下 `PlaytimeAtlas.exe`。預設會同步一次，在瀏覽器中開啟本機頁面。程式只能讀取這台電腦仍保留的 Steam 記錄檔，歷史可能不完整。若無可匯入的估算紀錄，會直接進入「概覽」。
2. 首次看到歡迎頁面時，核對日期、場次與預計時數，選擇「全部匯入並檢視總覽」。也可在「檢視遊戲 → 自訂選擇和日期」調整範圍，再依顯示的場次數量匯入。選擇「稍後再說」後，可在概覽按「繼續核對歷史」。日後按兩下程式通常會直接進入概覽。
3. 總時數只會計算一次重疊的時間。日期依據不足時，已知時數可以只計入總數。只有確定整場時差一致時，才選擇固定 UTC 時差。需要協助時，請開啟「使用說明」。寬螢幕的導覽列固定在左側，窄螢幕則橫排在頂端。

### 批次確認估算紀錄

1. 在本機應用程式中開啟「場次紀錄」，依遊戲或日期篩選。有可直接確認的估算紀錄時，按「批次確認」。逐場勾選，或按「全選」選取符合篩選條件且可確認的所有場次，包含尚未載入的場次。已隱藏的短場次不算在內。全選後再按一次可全部取消勾選。
2. 按「確認所選」，核對場次數、遊戲數及扣除重疊後增加的時數。超出所選日期的場次會計入整場。按「確認計入」才會儲存。超過 10,000 場時，請依提示分批確認，每批可單獨復原。
3. 在確認卡片上按「取消」會保留勾選。再按「取消」會退出選取模式並清空勾選。也可以按 Esc 逐層返回。

### 修改或復原

- 在「活動日曆」選一天，按「檢視場次」，或直接進入「場次紀錄」。展開一場，選擇「修改時間」，必要時展開「更多操作」。缺少結束時間時可按「補填結束時間」。進行中的場次請等到結束並同步後再修改。
- 調整時間後檢查自動預覽，選擇「確認儲存」或「取消」。發生衝突時請重新核對紀錄。結果不明時先按「查詢儲存結果」，若連線已中斷，請重新開啟程式核對歷史，避免重複送出。若已儲存但報告尚未更新，在「設定 → 資料管理 → 維護與日期歸屬」選擇「僅重新產生離線報告」。
- 若要復原單場修改，在該場選擇「更多操作 → 復原上次修改」。若要復原整批匯入，在「設定 → 資料管理 → 操作歷史」展開對應批次，選擇「預覽整批復原」，核對後按「復原整個批次」。其中任一場次已變動時，無法復原整批。

### 瀏覽、離線檔案與背景記錄

僅在需要時開啟應用程式，瀏覽期間程式暫時在本機執行，不會持續收集資料。請勿分享暫時網址。按「結束這次瀏覽」或關閉最後一個應用程式分頁即可結束。異常關閉可能需要等候逾時。閒置 10 分鐘或累計 60 分鐘後瀏覽結束，重新開啟程式即可再次同步和瀏覽。

在「設定 → 一般」可切換「顯示語言」。「按兩下程式時」的選項從下次按兩下起生效。

- 「直接開啟應用程式」為預設值，也能用來關閉啟動選擇視窗。
- 「啟動時讓我選擇」會顯示 Windows 選擇視窗。「開啟應用程式」進入一般流程。「檢視離線報告」只會開啟資料夾中已有的 `Dashboard.html`。若報告無法使用，請先開啟應用程式。「取消」只會結束此次啟動。
- 「在背景執行」啟用系統匣記錄。在系統匣圖示上按右鍵，選擇「開啟 Playtime Atlas」返回，也可暫停、繼續或「立即同步」。開啟應用程式會保留暫停狀態。關閉分頁後程式仍在背景執行，選擇「安全結束」即可停止。「進階」中的「登入 Windows 時啟動」需另行開啟。

**離線檔案含未加密的私人遊玩紀錄，請妥善保管。** 直接開啟 `Dashboard.html` 或副本只能檢視紀錄，不會連線至程式、同步或修改本機紀錄。副本不會隨原資料庫更新。看到唯讀提示時，請重新開啟應用程式才能修改。

**還原備份**　結束所有執行中的 Playtime Atlas，先另存現有資料夾，再以原電腦、原 Windows 帳號將整份備份連同原權限還原至原位置。首次寫入會升級 v1.0.0 的資料庫。若要回到舊版，請先還原升級前的備份，再執行舊版。備份後的變更將遺失。請勿用舊程式開啟已升級的資料庫。

### 命令列附錄

每次可在 `PlaytimeAtlas.exe` 後加一個選項，略過啟動選擇視窗。`--once` 靜默同步一次，`--report` 僅重新產生報告，`--tray` 在背景執行，`--verify` 唯讀驗證現有資料庫，`--dashboard` 開啟現有資料庫的本機編輯，`--help` 顯示說明，`--version` 顯示版本。

## English

**Back up before upgrading.** Wait for saves and syncs to finish, close all app tabs and choose **Exit safely** in the system tray. Once all instances have stopped, back up the entire `%LOCALAPPDATA%\SteamPlaytimeAtlas` folder with a tool that preserves NTFS ownership and permissions. Keep `playtime.db` and `playtime.key` from the same backup together. Windows DPAPI protects the key for the current user. Changing PCs or accounts or reinstalling Windows can make the library unreadable.

### Open the app and import history

1. Extract the ZIP to a local folder and double-click `PlaytimeAtlas.exe`. By default, the app syncs once and opens a local page in your browser. Only Steam logs still available on this PC can be read. They may cover only part of your history. If there are no eligible estimates, the app opens **Overview**.
2. When the welcome page appears, check the dates, session count and estimated playtime. Choose **Import all and view overview**. To narrow the selection, open **View games → Choose sessions and dates** and import the displayed number of sessions. If you choose **Maybe later**, select **Resume review** in Overview when ready. Future launches normally open Overview directly.
3. Overlapping time counts once in the combined total. A known duration can count toward the total even when its date is uncertain. Choose a fixed UTC offset only if it applied to the entire session. Open **Help** from the navigation bar on the left or, on narrow screens, at the top.

### Confirm estimated sessions in bulk

1. In the local app, open **Sessions** and filter by game or date. When estimates are ready to confirm, choose **Confirm in bulk**. Check individual sessions or use **Select all** to include every eligible match, even those that have yet to load. Hidden short sessions stay out of the selection. Select all again to clear it.
2. Choose **Confirm selected**. Check the session and game counts and the change in total playtime after overlaps are removed. Sessions extending beyond the selected dates count in full. Choose **Confirm and count** to save. For more than 10,000 sessions, confirm one batch at a time. You can undo each batch separately.
3. Choose **Cancel** on the confirmation card to keep your selection. Choose **Cancel** again to clear it and leave selection mode. Esc takes you back one step at a time.

### Edit or undo

- Pick a day in **Calendar** and select **View sessions**, or open **Sessions** directly. Expand a session and choose **Edit times**. Look under **More actions** if necessary. Use **Add end time** for a missing end. For a game still running, wait until it ends and sync again.
- Adjust the times, check the automatic preview and choose **Confirm save** or **Cancel**. If a record changed, review it again. If the outcome is unclear, use **Check save status** before trying again. If disconnected, reopen the app and check the history. If saved changes are missing from the offline report, use **Settings → Manage data → Maintenance and date assignments → Rebuild offline report only**.
- For one session, select **More actions → Undo last change**. For a whole import, expand the batch in **Settings → Manage data → Action history**, select **Preview batch undo**, review the impact and choose **Undo entire batch**. A change to any session in the batch prevents a batch undo.

### Browsing, offline reports and background recording

While you browse on demand, the app runs temporarily on this PC without continuous collection. Keep its temporary URL private. Choose **End session** or close the last app tab to exit. If the browser crashes, cleanup may wait for the timeout. Access ends after 10 idle minutes or 60 minutes total. Reopen the app to sync and browse again.

In **Settings → General**, use **Display language** to change languages. Under **When I double-click the app**, choose what happens on your next double-click.

- **Open the app directly** is the default. Select it to turn off the startup dialog.
- **Ask me at startup** shows a Windows dialog. **Open app** starts the usual flow. **View offline report** opens only the existing `Dashboard.html` in your data folder. If unavailable, open the app first. **Cancel** cancels just this launch.
- **Run in the background** starts tray recording. Right-click the tray icon and choose **Open Playtime Atlas** to return. You can pause, resume or select **Sync now** there. Opening the app preserves a pause. Closing tabs leaves the tray app running. Choose **Exit safely** to stop it. **Start when I sign in to Windows** is a separate option under **Advanced**.

**Keep the offline file private. It contains unencrypted play history.** Opening `Dashboard.html` or a copy directly lets you read records without connecting to the app, syncing or editing the library. Copies stay as they were when made. If a page says it is read-only, reopen the app to edit.

**To restore**, stop all instances and set the current folder aside. Restore the entire backup with its permissions to the original location on the same PC under the same Windows account. The first write upgrades a v1.0.0 library. To roll back, restore the pre-upgrade backup before running the old app. Changes since the backup will be lost. Never open a migrated library with the old app.

### Command-line reference

Use one option at a time after `PlaytimeAtlas.exe` to bypass the startup dialog. `--once` syncs once silently. `--report` only rebuilds the report. `--tray` runs in the background. `--verify` checks an existing library read-only. `--dashboard` opens the local editor for an existing library. `--help` lists options. `--version` prints the version.

## 日本語

**更新前にバックアップしてください。** 保存と同期が完了したら、アプリのタブをすべて閉じ、タスクトレイで「安全に終了」を選びます。アプリがすべて終了してから、NTFS の所有者とアクセス許可を保持できるツールで `%LOCALAPPDATA%\SteamPlaytimeAtlas` フォルダー全体をバックアップします。同じバックアップの `playtime.db` と `playtime.key` を一緒に保管してください。鍵は現在の Windows ユーザーの DPAPI で保護されます。別の PC やアカウントに移行した場合や、Windows の再インストール後には復号できないことがあります。

### アプリの起動と履歴の取り込み

1. ZIP を PC 上のフォルダーに展開し、`PlaytimeAtlas.exe` をダブルクリックします。初期設定では 1 回同期し、ブラウザーでローカルページを開きます。この PC に残っている Steam ログだけを読み取るため、履歴が一部しか残っていない場合があります。取り込める推定記録がなければ「概要」が開きます。
2. 初回の案内が表示されたら、日付、件数、推定プレイ時間を確認し、「すべて取り込んで概要を表示」を選びます。「ゲームを見る → 対象と日付を選ぶ」で対象を絞り、表示された件数を取り込むこともできます。「後で行う」を選んだ場合は、概要の「確認を再開」から続けられます。以降は通常、概要が直接開きます。
3. 合計では重複した時間を一度だけ数えます。日付が不確かでも、判明している時間は合計だけに加算できます。固定の UTC 時差を指定するのは、プレイ中ずっと同じ時差だったと確認できる場合に限ります。困ったときは「使い方」を開いてください。ナビゲーションは横幅が広い画面では左側に固定され、狭い画面では上部に横並びで表示されます。

### 推定記録の一括確定

1. アプリの「プレイ記録」でゲームや日付を絞り込みます。確定できる推定記録があるときは「一括確定」を選びます。1 件ずつチェックするか、「すべて選択」で条件に合う確定可能な記録をまとめて選びます。まだ読み込まれていない記録も対象です。非表示にした短い記録は含まれません。すべて選択した状態でもう一度押すと選択を解除できます。
2. 「選択した記録を確認」を押し、記録の件数、ゲーム数、重複を除いた合計プレイ時間の増加分を確認します。選択した日付の範囲を超える記録は全体が集計されます。「確定して集計」で保存します。10,000 件を超える場合は案内に従って分けて確定します。取り消しも同じ単位で行えます。
3. 確認画面で「キャンセル」を押すと選択を保ったまま戻ります。もう一度「キャンセル」を押すと選択を解除して選択モードを終了します。Esc キーでも 1 段階ずつ戻れます。

### 時刻の変更と取り消し

- 「カレンダー」で日付を選んで「記録を見る」を押すか、「プレイ記録」を直接開きます。記録を展開して「時刻を変更」を選びます。必要に応じて「その他の操作」を開いてください。終了時刻が欠けている場合は「終了時刻を入力」を選びます。プレイ中の記録は終了後に同期してから変更します。
- 時刻を直し、自動プレビューを確認して「保存を確定」または「キャンセル」を選びます。競合した場合は記録を確認し直します。保存できたか不明な場合は、再送する前に「保存結果を確認」を選んでください。切断された場合はアプリを開き直して履歴を確認します。保存済みでレポートだけが古いときは「設定 → データ管理 → メンテナンスと日付の割り当て → オフラインレポートのみ再作成」を選びます。
- 1 件の変更は「その他の操作 → 前回の変更を取り消す」から取り消せます。取り込み全体を取り消すには「設定 → データ管理 → 操作履歴」で該当する処理を展開し、「一括取り消しを確認」で影響を確認して「一括処理を元に戻す」を選びます。対象が 1 件でも変更されていると、一括で取り消すことはできません。

### 閲覧とオフラインレポート、バックグラウンド記録

通常の閲覧中はアプリがこの PC 上で一時的に動作し、継続的な収集は行いません。一時 URL は共有しないでください。「閲覧を終了」を選ぶか、最後のアプリのタブを閉じると終了します。ブラウザーが異常終了した場合は、タイムアウトまでかかることがあります。操作がないまま 10 分、または合計 60 分で閲覧が終了します。アプリを開き直すと再び同期して閲覧できます。

「設定 → 一般」で「表示言語」を変更できます。「ダブルクリックでの起動時」の選択は、次のダブルクリックから有効です。

- 「アプリを直接開く」が初期設定です。起動時の選択画面を無効にする場合もこれを選びます。
- 「起動時に選ぶ」にすると Windows の選択画面が表示されます。「アプリを開く」で通常どおり起動します。「オフラインレポートを表示」はデータフォルダーにある既存の `Dashboard.html` だけを開きます。表示できない場合は先にアプリを開いてください。「キャンセル」は今回の起動だけを中止します。
- 「バックグラウンドで実行」でタスクトレイに常駐して記録します。トレイのアイコンを右クリックし、「Playtime Atlas を開く」でアプリに戻れます。一時停止、再開、「今すぐ同期」も選べます。アプリを開いても一時停止は解除されません。タブを閉じても常駐は続きます。「安全に終了」で停止できます。「詳細設定」の「Windows へのサインイン時に起動」は別途設定します。

**オフラインファイルには暗号化されていない個人のプレイ履歴が含まれます。安全に保管してください。** `Dashboard.html` やそのコピーを直接開いた場合は閲覧専用で、アプリへの接続、同期、ライブラリの編集は行いません。コピーは自動更新されません。読み取り専用と表示された場合はアプリを開き直して編集してください。

**復元するには**　アプリをすべて終了し、現在のフォルダーを別に保管します。元の PC と Windows アカウントで、バックアップ全体をアクセス許可とともに元の場所に戻します。v1.0.0 のライブラリは初回書き込みで更新されます。旧版に戻すには、更新前のバックアップを復元してから旧版を起動してください。バックアップ後の変更は失われます。更新済みのライブラリを旧版で開かないでください。

### コマンドライン付録

`PlaytimeAtlas.exe` に次のオプションを 1 つ付けると起動時の選択画面を省略できます。`--once` は画面を開かず 1 回同期、`--report` はレポートの再作成のみ、`--tray` は常駐、`--verify` は既存ライブラリの読み取り専用検証、`--dashboard` は既存ライブラリのローカル編集、`--help` はヘルプ表示、`--version` はバージョン表示です。
