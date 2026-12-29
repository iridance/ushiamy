# 有蝦米（ushiamy）

以 Rust 重寫的無蝦米輸入法，支援 Windows 11 與 macOS（測試中）。

非官方專案，與行易有限公司無關。**不含字根表**：會自動讀取電腦上已安裝的官方嘸蝦米，沒有安裝時請自備字根表檔案。

[安裝](#安裝)｜[操作](#操作)｜[設定](#設定)｜[移除](#移除)｜[打字練習](https://iridance.github.io/ushiamy/)｜[開發](#開發)

## 安裝

### Windows

1. 從 [Releases](https://github.com/iridance/ushiamy/releases/latest) 下載 `UshiamySetup.exe`，雙擊後照指示安裝。可與官方版並存。
2. 按 <kbd>Win</kbd>+<kbd>空白鍵</kbd> 切換到「有蝦米」。
3. 沒有安裝官方版，或想換字根表時，在工作列的「中／英」圖示按右鍵，選「匯入字根表」：
   - 官方 `liu-uni.tab`：同目錄的 `liu-uni2`–`4.tab`（簡體、打繁出簡、日文）會一併匯入
   - `.cin`：UTF-8 或 UTF-16，只有繁體模式

更新時重新執行新版安裝檔，已開啟的程式要重開才會使用新版。

### macOS（測試中）

需要 macOS 12 以上。

1. 在「終端機」貼上這一行並輸入登入密碼，會下載最新版、核對 SHA-256 後安裝。更新時再執行一次：

        (cd "$(mktemp -d)" && curl -fL --remote-name-all "https://github.com/iridance/ushiamy/releases/latest/download/Ushiamy.pkg{,.sha256}" && shasum -a 256 -c Ushiamy.pkg.sha256 && sudo installer -pkg Ushiamy.pkg -target /)

   安裝檔沒有 Apple 簽章，用瀏覽器下載再打開會被擋下，要到「系統設定 → 隱私權與安全性」按「強制打開」。
2. 到「系統設定 → 鍵盤 → 輸入方式 → 編輯」按「＋」，在繁體中文裡加入「有蝦米」。右邊清單空白時直接按「加入」；找不到時先登出再登入。
3. 沒有安裝官方版時，第一次使用會請你選擇 `liu-uni.tab` 或 `.cin` 檔。

## 操作

| 按鍵 | 功能 |
| --- | --- |
| 空白鍵、`0` | 送出首選 |
| `1`–`9`、滑鼠 | 選字 |
| 字碼後加 `V R S F W L C B` | 第 1–8 選字（既有拆碼優先） |
| `<` `>`、PageUp/PageDown | 翻頁 |
| `*` | 萬用字元，例如 `f*a`，並顯示完整字碼 |
| Enter | 直接送出英文字母，例如 `keyboard`、`covid19` |
| Caps Lock 或 Shift | 切換中／英（Windows），預設為 Caps Lock；要鎖定大寫時按 Shift+Caps Lock |
| Shift+字母 | 在中文模式輸出英文，預設大寫 |
| Shift+空白鍵 | 全形／半形 |
| Tab | 採用[自動完成](#自動完成beta)的建議（Windows，要先開啟） |
| `,,T` `,,C` `,,CT` `,,J` | 繁體／簡體（`,,C` 後按空白鍵）／打繁出簡／日文 |
| `,,SP` | 開關簡碼提示 |
| `'` + 字碼 + 空白鍵 | 同音字查詢，例如 `'mnfo`（瞎）可找到「蝦」 |
| `';` + 注音 + 聲調或空白鍵 | 注音查詢（標準注音鍵盤），例如 `';vu8` |

同音字、注音查詢與注音提示需要官方版的 `liuphon.tab`，會隨字根表自動匯入。

macOS 用系統內建的方式切換中／英：開啟「系統設定 → 鍵盤 → 輸入方式」裡的「使用大寫鎖定鍵切換 ABC 輸入方式」。

## 設定

Windows 在工作列的「中／英」圖示按右鍵：

| 選單 | 內容 |
| --- | --- |
| 繁體中文、簡體中文、打繁出簡、日文 | 切換輸入模式；沒匯入字根表的呈灰色 |
| 全形 | 切換全形／半形 |
| 中英文切換鍵 | Caps Lock（預設）或 Shift |
| 預設輸入模式 | 中文（預設）或英文 |
| SHIFT輸出 | Shift+字母輸出大寫（預設）或小寫英文 |
| 候選字大小 | 小、中、大、特大 |
| 提示字碼 | 在候選字旁顯示簡碼、注音 |
| 自動完成 (beta) | 見[下方說明](#自動完成beta) |
| 編輯自訂詞 | 見[下方說明](#自訂詞) |
| 匯入字根表 | 需要系統管理員權限，所有使用者共用 |

最下方顯示目前的版本。

macOS 在選單列的輸入法選單設定，沒有中英文切換鍵、預設輸入模式與自動完成。

### 自訂詞

從選單選「編輯自訂詞」，每行寫「字碼 空白 字詞」。Windows 存檔後切換視窗就生效；macOS 存檔後要再選「套用自訂詞」。

Windows 的自訂詞放在 `%USERPROFILE%\.ushiamy\words\user.txt`，每個使用者各自一份。`UshiamySetup.exe check` 可以檢查有沒有寫錯的行。

### 自動完成（beta）

只有 Windows 版的繁體模式，預設關閉。開啟「顯示建議」後，會依剛送出的字與正在打的字根猜出整個詞，按 <kbd>Tab</kbd> 採用，不影響原本的候選字。

### 從打字內容學習

在「自動完成」選單裡，預設關閉。開啟後會累計你在繁體模式送出的漢字詞，出現三次以上的才用來建議。

- 只存在這台電腦的 `%USERPROFILE%\.ushiamy\learn`，不會傳送到任何地方；檔案沒有加密。
- 只收連續 2–6 個漢字，不收英文、數字與標點。
- 未滿三次的只存雜湊後的次數，不存文字，兩週內沒再出現就重新計算。學到的詞 90 天沒再出現就會忘掉。
- 不記錄密碼欄位、無痕瀏覽的視窗（瀏覽器有告知輸入法時），以及市集 App 等受限制的程式。
- 可以從同一個選單檢視、排除或全部清除。

### 指令（Windows）

    UshiamySetup.exe install --silent                      # 無聲安裝，自動讀取官方版字根表
    UshiamySetup.exe install --silent --tab liu-uni.tab    # 指定字根表
    UshiamySetup.exe uninstall --silent
    UshiamySetup.exe set CapsToggle off                    # 改用 Shift 切換中／英

無聲安裝與移除請在系統管理員的終端機執行，否則仍會詢問授權；成功時結束代碼為 0。其他指令見 `UshiamySetup.exe help`，設定名稱見 `UshiamySetup.exe status`。

## 移除

### Windows

到「設定 → 應用程式 → 已安裝的應用程式」移除「有蝦米輸入法」。匯入的字根表與自動完成學到的詞會一併刪除；使用中的檔案會在下次開機時刪除。

自訂詞與設定會保留，要一併清除時，在 PowerShell 執行：

    Remove-Item -Recurse "$env:APPDATA\Ushiamy", "$env:USERPROFILE\.ushiamy", HKCU:\Software\Ushiamy

### macOS

1. 到「系統設定 → 鍵盤 → 輸入方式 → 編輯」選「有蝦米」，按「－」移除。
2. 在「終端機」執行：

        sudo rm -rf "/Library/Input Methods/Ushiamy.app"
        sudo pkgutil --forget io.github.iridance.inputmethod.Ushiamy
        killall Ushiamy

自訂詞、字根表與設定會保留，要一併清除時再執行：

    rm -rf ~/Library/"Application Support"/Ushiamy
    defaults delete io.github.iridance.inputmethod.Ushiamy

## 開發

需要 rustup，會依 `rust-toolchain.toml` 自動下載對應的 Rust 版本。

Windows 版在 Linux／WSL 交叉編譯，另需 [llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases)（ucrt），解壓到 `~/.local/opt/llvm-mingw` 或設定 `LLVM_MINGW`：

    cargo test          # 引擎與安裝程式參數的測試，任何平台都能跑
    ./windows/build.sh  # 產生 dist/UshiamySetup.exe
    ./windows/test.sh   # 從 WSL 在 Windows 上做端對端測試

macOS 版要在 Mac 上建置：

    cargo test -p ushiamy-mac   # 送入按鍵事件，檢查打出的字
    ./macos/build.sh            # 產生 dist/Ushiamy.pkg

打字練習站是純靜態網頁，不需建置：

    python3 -m http.server -d learning
    node --test learning/test/*.mjs

| 目錄 | 內容 |
| --- | --- |
| `engine` | 各平台共用：查碼、按鍵狀態機、字根表匯入、自動完成 |
| `shared` | 各平台共用：使用者設定 |
| `windows/tip` | TSF 文字服務 DLL、候選窗、工作列圖示與選單 |
| `windows/setup` | 安裝、移除、匯入、設定 |
| `windows/e2e` | 端對端測試 |
| `macos` | InputMethodKit 輸入法、候選窗、選單、安裝檔與測試 |
| `assets` | 圖示 |
| `learning` | 打字練習站 |

### 變更與發布

所有變更（包括改版本號）都先開分支與 PR，測試通過後再合併到 main。只改文件的 PR 不會觸發測試，可直接合併。CI 對 Windows 版只做編譯與 clippy，改到 `windows/` 時，合併前請在本機執行 `./windows/test.sh`。

發布新版：用 PR 修改 `Cargo.toml` 的 `version`，合併後在 main 上加同版本的標籤，GitHub Actions 會建置、試裝並發布安裝檔：

    git switch main && git pull
    git tag v0.1.0 && git push origin v0.1.0

更新打字練習站：推送 `pages-` 開頭的標籤：

    git tag pages-v1 && git push origin pages-v1

## Code signing policy

目前的安裝檔沒有受信任的數位簽章，規劃與隱私聲明見 [Code signing policy](CODE_SIGNING_POLICY.md)（草稿）。

## 授權

[MIT](LICENSE)：可自由使用、修改、散布與販售，散布時須保留授權聲明。

- 自動完成的詞庫取自[小麥注音](https://github.com/openvanilla/McBopomofo)（MIT，見[授權聲明](engine/data/LICENSE-McBopomofo.txt)）。
- 嘸蝦米字根表與讀音資料是行易有限公司的著作，不包含在本專案中，也不在這份授權範圍內。
