# 關於方寸 Draw 和更新

方寸 Draw 免費且開放原始碼。本頁說明如何查看你的版本、如何取得較新的版本，
以及在哪裡尋求協助。

## 關於方塊 {#about}

選擇 [[menu.help > menu.help.about]] 可查看執行中的版本、作者、授權、原始碼
連結以及程式的組成。按 [[dialog.close]]、<kbd>Enter</kbd> 或 <kbd>Esc</kbd>
關閉。

![關於對話方塊](../../img/welcome-about-and-updates-about.png)

## 檢查更新 {#updates}

方寸 Draw 桌面版（Microsoft Store 版除外）支援新版本通知和手動檢查更新。

1. 選擇 [[menu.help > menu.help.updates]]。
2. 方寸 Draw 會比較目前版本和 GitHub 上的最新正式版本，略過草稿和預發行版本。
3. 如有新版本，請選擇相應的操作。
   - **下載** 在瀏覽器中開啟適合目前系統的下載連結。如果沒有相符的檔案，會開啟該版本的發行頁面。
   - **版本資訊** 開啟該版本的變更清單。
   - **略過此版本** 不再提醒你更新至該版本。
   - [[dialog.close]] 關閉方塊。

如果目前的安裝方式支援在應用程式內更新，且有相符的更新套件，對話方塊也會提供 **安裝**。
選擇後，方寸 Draw 會顯示下載、檢查和安裝進度。更新就緒後，請依照視窗提示重新啟動。

若檢查失敗（例如沒有網際網路連線），方塊會說明並提供發行頁面。

![更新方塊](../../img/welcome-about-and-updates-updates.png)

### 自動檢查 {#automatic-check}

支援自動檢查的桌面版可在 [[menu.tools > menu.tools.options > menu.tools.options_global]] 的
[[options.general]] 頁面變更啟動時檢查更新的設定。

首次啟動時，方寸 Draw 會請你選擇 [[updates.policy_always]] 或 [[updates.policy_never]]。
在你選擇前，應用程式不會自動檢查更新。開啟後，通常每天啟動時檢查一次。如果你既未安裝
也未略過已發現的新版本，應用程式可能會在每次啟動時重新檢查。

網頁版可透過 [[menu.help > menu.help.updates]] 手動查詢最新版本，啟動時不會自動檢查。

透過 Microsoft Store 或 Google Play 安裝的版本由商店更新，更新命令會開啟相應的商店頁面。
手動安裝 Android APK 的使用者可用相同命令開啟發行頁面，也可在一般選項中開啟新版本通知。

## 歡迎畫面 {#welcome-screen}

歡迎畫面是方寸 Draw 啟動時的第一個索引標籤。你可以在這裡建立繪圖、開啟最近
使用的繪圖（每個都附縮圖；[[menu.file.clear_recent]] 會清除它們）、從範本
開始、閱讀新聞並找到學習資源。選擇 [[menu.help > menu.help.welcome_screen]]
可再次顯示它。[[menu.help > menu.help.video_tutorials]]、
[[menu.help.quick_start_guide]] 和 [[menu.help.user_guide]] 開啟它的學習頁面，
[[menu.help.whats_new]] 開啟它的新聞。

## 社群和支援 {#community}

- [[menu.help > menu.help.community]] 開啟專案的討論論壇，你可以在那裡提問和
  分享想法。
- [[menu.help > menu.help.support]] 開啟問題追蹤系統，你可以在那裡回報問題。
- [[menu.help > menu.help.message_settings]] 開啟方寸 Draw 的訊息設定。

## 方寸 Draw 因錯誤而結束時 {#problem-reports}

方寸 Draw 因錯誤而結束後，如果當機報告來自相同版本，且產生時間未超過 14 天，
下次啟動時會提示你檢視或傳送報告。短暫停止回應不會觸發這則提示。

1. 按一下 **[[report.show]]** 閱讀報告，分享前先檢查是否含有私人資訊。
2. 按一下 **[[report.send]]** 會將摘要傳給 GitHub，開啟預先填妥的問題表單，同時開啟報告所在的資料夾。這一步不會自動附上完整報告或提交問題。
3. 如果願意分享完整報告，將它拖曳到表單中。寫下當時的操作，在 GitHub 上提交問題。

按一下 **[[report.not_now]]** 關閉提示。每份報告只提示一次。
