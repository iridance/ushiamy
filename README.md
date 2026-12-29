# 有蝦米（ushiamy）

以 Rust 重寫的無蝦米輸入法：Windows 11 使用 TSF（Text Services Framework），macOS 版使用 InputMethodKit，正在測試中。
非官方專案，與行易有限公司無關。**不含字根表**：安裝時會讀取你電腦上已安裝的官方嘸蝦米；沒有安裝時，裝好後再自己匯入字根表檔案。

## 安裝

從 [Releases](https://github.com/iridance/ushiamy/releases/latest) 下載 `UshiamySetup.exe`，雙擊後照視窗指示安裝，再按 <kbd>Win</kbd>+<kbd>空白鍵</kbd> 切換。
可與官方版並存。安裝時會自動讀取官方版的字根表；沒有安裝官方版時，裝好後在工作列的「中／英」圖示按右鍵，選「匯入字根表」，可選：

- 官方 `liu-uni.tab`（同目錄若有 `liu-uni2`–`4.tab`，會一併匯入簡體、打繁出簡、日文）
- `.cin` 字根表（UTF-8 或 UTF-16，只有繁體模式）

想改用其他字根表時，同樣選「匯入字根表」。其他指令見 `UshiamySetup.exe help`。

無聲安裝不顯示視窗，成功時結束代碼為 0；請在系統管理員的終端機執行，否則 Windows 仍會詢問授權：

    UshiamySetup.exe install --silent                      # 有官方版時自動讀取字根表
    UshiamySetup.exe install --silent --tab liu-uni.tab    # 指定字根表
    UshiamySetup.exe uninstall --silent

### macOS（測試中）

需要 macOS 12 以上。

1. 打開「終端機」，貼上這一行並按 Enter，再輸入登入密碼（輸入時不會顯示）：

        (cd "$(mktemp -d)" && curl -fL --remote-name-all "https://github.com/iridance/ushiamy/releases/latest/download/Ushiamy.pkg{,.sha256}" && shasum -a 256 -c Ushiamy.pkg.sha256 && sudo installer -pkg Ushiamy.pkg -target /)

   它會下載最新版、核對 SHA-256，相符才安裝。更新時再執行一次即可。
   安裝檔沒有 Apple 簽章，用瀏覽器下載 `Ushiamy.pkg` 再打開會被擋下，要到「系統設定 → 隱私權與安全性」按「強制打開」；用這行指令就不必。
2. 到「系統設定 → 鍵盤 → 輸入方式 → 編輯」按「＋」，在繁體中文裡加入「有蝦米」（macOS 規定第三方輸入法要由使用者自己加入）。右邊清單一片空白時直接按「加入」即可（系統的顯示問題）；仍找不到時，先登出再登入。
3. 已安裝官方 macOS 版嘸蝦米時會自動匯入字根表；沒有安裝時，第一次使用會請你選擇 `liu-uni.tab` 或 `.cin` 檔。

用 Caps Lock 切換中／英是 macOS 內建的功能：打開「系統設定 → 鍵盤 → 輸入方式」裡的「使用大寫鎖定鍵切換 ABC 輸入方式」，長按仍可鎖定大寫。macOS 版沒有 Shift 切換，也沒有「預設輸入模式」。
設定都在輸入法選單裡；自訂詞從選單的「編輯自訂詞」修改，存檔後再選「套用自訂詞」。

## 移除

### Windows

到「設定 → 應用程式 → 已安裝的應用程式」移除「有蝦米輸入法」。

會移除輸入法、登錄資料、匯入的字根表與自動完成學到的詞。還有程式在使用的檔案，會在下次開機時刪除。
自訂詞與設定會保留；要一併清除時，在 PowerShell 執行：

    Remove-Item -Recurse "$env:APPDATA\Ushiamy", "$env:USERPROFILE\.ushiamy", HKCU:\Software\Ushiamy

### macOS

1. 到「系統設定 → 鍵盤 → 輸入方式 → 編輯」選「有蝦米」，按「－」移除。
2. 在「終端機」執行：

        sudo rm -rf "/Library/Input Methods/Ushiamy.app"
        sudo pkgutil --forget io.github.iridance.inputmethod.Ushiamy
        killall Ushiamy

自訂詞、字根表與設定會保留；要一併清除時再執行：

    rm -rf ~/Library/"Application Support"/Ushiamy
    defaults delete io.github.iridance.inputmethod.Ushiamy

## 練習打字

[有蝦米打字練習](https://iridance.github.io/ushiamy/)：二十篇文章逐行輸入，即時檢查對錯並計算速度，另有字根練習表。

## 操作

| 按鍵 | 功能 |
| --- | --- |
| 空白鍵、`0` | 送出首選 |
| `1`–`9`、滑鼠 | 選字 |
| 字碼後加 `V R S F W L C B` | 第 1–8 選字（既有拆碼優先） |
| `<` `>`、PageUp/PageDown | 翻頁 |
| `*` | 萬用字元，例如 `f*a`，並顯示完整字碼 |
| Enter | 直接送出英文字母，長度不限，例如 `keyboard`、`covid19` |
| Shift 或 Caps Lock | 切換中／英（Windows），二選一，預設為 Caps Lock（要鎖定大寫時按 Shift+Caps Lock） |
| Shift+字母 | 在中文模式直接輸出英文，可選大寫（預設）或小寫 |
| Shift+空白鍵 | 全形／半形 |
| `,,T` `,,C` `,,CT` `,,J` | 繁體／簡體（`,,C` 後按空白鍵）／打繁出簡／日文 |
| `'` + 字碼 + 空白鍵 | 同音字查詢，例如 `'mnfo`（瞎）可找到「蝦」，並顯示每個字的字碼 |
| `';` + 注音 + 聲調或空白鍵 | 注音查詢（標準注音鍵盤），例如 `';vu8` |
| `,,SP` | 開關簡碼提示 |

## 設定

在工作列的「中／英」圖示按右鍵：

- 繁體中文／簡體中文／打繁出簡／日文（沒匯入的字根表會呈灰色）
- 全形
- 中英文切換鍵：Caps Lock 或 Shift（二選一）
- 預設輸入模式：中文、英文
- SHIFT輸出（Shift+字母）：大寫英文、小寫英文
- 候選字大小
- 提示字碼：簡碼、注音（可多選）
- 自動完成（beta，預設關閉，只有繁體模式）：依剛送出的字與正在打的字根猜出整個詞，按 <kbd>Tab</kbd> 採用；不影響原本的候選字
- 從打字內容學習（beta，預設關閉，在「自動完成」裡）：讓自動完成認得你常用的詞，見[下方說明](#從打字內容學習)
- 編輯自訂詞、匯入字根表（匯入會要求系統管理員權限）
- 目前的版本（在最下方）

### 從打字內容學習

開啟後，有蝦米會累計你在繁體模式送出的漢字詞，出現三次以上的才會用來建議。

- 只存在這台電腦的 `%USERPROFILE%\.ushiamy\learn`，不會傳送到任何地方；檔案沒有加密。
- 只收連續 2–6 個漢字，不收英文、數字與標點。
- 未滿三次的只存雜湊後的次數，不存文字；兩週內沒再出現就重新計算。學到的詞 90 天沒再出現就會忘掉。
- 密碼欄位、標示為無痕瀏覽的視窗，以及市集 App 等受限制的程式不記錄。無痕瀏覽要瀏覽器有告知輸入法才認得出來。
- 同一個選單可以檢視、排除或全部清除；移除有蝦米時也會一併刪除。

同音字、注音查詢與注音提示需要官方版的 `liuphon.tab`（安裝時自動匯入）；沒有時其他功能照常使用。

也可以用指令：

    UshiamySetup.exe set CapsToggle off       # 改用 Shift 切換中／英（on 為 Caps Lock）
    UshiamySetup.exe set DefaultChinese off   # 預設英文輸入
    UshiamySetup.exe set FontSize 22

自訂詞放在 `%USERPROFILE%\.ushiamy\words\user.txt`，每行「字碼 空白 字詞」。從選單的「編輯自訂詞」修改，存檔後切換視窗就會生效，不需要系統管理員權限。

- 每個 Windows 使用者各自一份，字根表則由所有使用者共用。
- 市集 App 也讀得到這個檔案，才能在裡面使用自訂詞；同一層的其他資料不開放。
- 用 `UshiamySetup.exe check` 可以檢查有沒有寫錯的行。
- 0.1.6 以前放在 `%APPDATA%\Ushiamy\user.txt`，更新時會自動複製到新位置，舊檔保留但不再使用。

## 開發

Rust 版本與編譯目標寫在 `rust-toolchain.toml`，第一次執行 `cargo` 時 rustup 會自動下載。

在 Linux／WSL 交叉編譯，不需要 Visual Studio：

    # llvm-mingw（ucrt）解壓到 ~/.local/opt/llvm-mingw，或設定 LLVM_MINGW
    cargo test          # 引擎與安裝程式參數的測試，任何平台都能跑
    ./windows/build.sh  # 產生 dist/UshiamySetup.exe
    ./windows/test.sh   # 從 WSL 在 Windows 上做端對端測試

macOS 版要在 Mac 上建置：

    cargo test -p ushiamy-mac   # 送入按鍵事件，檢查打出的字
    ./macos/build.sh            # 產生 dist/Ushiamy.pkg

所有變更（包括改版本號）都先開分支與 PR，測試通過後再合併到 main，不直接推送 main。只改文件的 PR 不會觸發測試，可直接合併。CI 對 Windows 版只做編譯與 clippy，不會實際打字；改到 `windows/` 時，合併前請在本機執行 `./windows/test.sh`。

發布新版：用 PR 修改 `Cargo.toml` 的 `version`，合併後在 main 上加同版本的標籤。GitHub Actions 會建置、試裝，並在該 commit 的測試通過後發布 Windows 與 macOS 的安裝檔：

    git switch main && git pull
    git tag v0.1.0 && git push origin v0.1.0

| 目錄 | 內容 |
| --- | --- |
| `engine` | 各平台共用：查碼、按鍵狀態機、字根表匯入 |
| `shared` | 各平台共用：使用者設定 |
| `windows/tip` | TSF 文字服務 DLL、候選窗、工作列圖示 |
| `windows/setup` | 安裝、移除、匯入、設定 |
| `windows/e2e` | 端對端測試 |
| `macos` | InputMethodKit 輸入法、候選窗、選單、安裝檔與測試 |
| `assets` | 圖示 |
| `learning` | 打字練習站（純靜態網頁，不需建置） |

練習站在本機預覽與測試：

    python3 -m http.server -d learning
    node --test learning/test/*.mjs

推送 `pages-` 開頭的標籤會更新 GitHub Pages，不影響安裝檔的版本：

    git tag pages-v1 && git push origin pages-v1

## Code signing policy

目前的安裝檔沒有受信任的數位簽章。簽章規劃、核准人員與隱私聲明見 [Code signing policy](CODE_SIGNING_POLICY.md)（草稿）。

## 授權

[MIT](LICENSE)：可自由使用、修改、散布與販售，散布時須保留授權聲明。

自動完成的詞庫取自[小麥注音](https://github.com/openvanilla/McBopomofo)（MIT，見 [授權聲明](engine/data/LICENSE-McBopomofo.txt)）。

嘸蝦米字根表與讀音資料是行易有限公司的著作，不包含在本專案中，也不在這份授權範圍內。
