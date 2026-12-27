# 有蝦米（ushiamy）

以 Rust 重寫的 Windows 11 無蝦米輸入法，使用 TSF（Text Services Framework）。
非官方專案，與行易有限公司無關。**不含字根表**：安裝時會讀取你電腦上已安裝的官方嘸蝦米；沒有安裝時，會請你自己指定字根表檔案。

## 安裝

從 [Releases](https://github.com/iridance/ushiamy/releases/latest) 下載 `UshiamySetup.exe`，雙擊即安裝，再按 <kbd>Win</kbd>+<kbd>空白鍵</kbd> 切換。
可與官方版並存。沒有安裝官方版時會跳出選檔視窗，可選：

- 官方 `liu-uni.tab`（同目錄若有 `liu-uni2`–`4.tab`，會一併匯入簡體、打繁出簡、日文）
- `.cin` 字根表（UTF-8 或 UTF-16，只有繁體模式）

想改用其他字根表時，執行 `UshiamySetup.exe import --pick`。其他指令見 `UshiamySetup.exe help`。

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
| Shift 或 Caps Lock | 切換中／英，二選一，預設為 Caps Lock（要鎖定大寫時按 Shift+Caps Lock） |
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
- 中英切換熱鍵：Caps Lock 或 Shift（二選一）
- 預設輸入模式：中文、英文
- Shift+字母輸出：大寫英文、小寫英文
- 候選字大小
- 提示字碼：簡碼、注音（可多選）

同音字、注音查詢與注音提示需要官方版的 `liuphon.tab`（安裝時自動匯入）；沒有時其他功能照常使用。

也可以用指令：

    UshiamySetup.exe set CapsToggle off       # 改用 Shift 切換中／英（on 為 Caps Lock）
    UshiamySetup.exe set DefaultChinese off   # 預設英文輸入
    UshiamySetup.exe set FontSize 22

自訂詞放在 `%APPDATA%\Ushiamy\user.txt`，每行「字碼 空白 字詞」，改完執行 `UshiamySetup.exe import`。

## 開發

在 Linux／WSL 交叉編譯，不需要 Visual Studio：

    rustup target add x86_64-pc-windows-gnullvm i686-pc-windows-gnullvm
    # llvm-mingw（ucrt）解壓到 ~/.local/opt/llvm-mingw，或設定 LLVM_MINGW
    cargo test          # 引擎測試，任何平台都能跑
    ./build.sh          # 產生 dist/UshiamySetup.exe
    ./test-windows.sh   # 從 WSL 在 Windows 上做端對端測試

發布新版：改 `Cargo.toml` 的 `version`，commit 後推送同版本的標籤，GitHub Actions 會測試、建置、試裝並發布安裝檔：

    git tag v0.1.0 && git push origin v0.1.0

| 目錄 | 內容 |
| --- | --- |
| `engine` | 查碼、按鍵狀態機、字根表匯入；不依賴作業系統 |
| `tip` | TSF 文字服務 DLL、候選窗、工作列圖示 |
| `setup` | 安裝、移除、匯入、設定 |
| `shared` | 識別碼與設定 |
| `e2e` | 端對端測試 |
| `learning` | 打字練習站（純靜態網頁，不需建置） |

練習站在本機預覽與測試：

    python3 -m http.server -d learning
    node --test learning/test/*.mjs

推送 `pages-` 開頭的標籤會更新 GitHub Pages，不影響安裝檔的版本：

    git tag pages-v1 && git push origin pages-v1

## 授權

[MIT + Commons Clause](LICENSE)，原始碼公開，但不是 OSI 定義的開源授權：

- 可以：個人或公司使用（包括商業工作）、修改、免費轉發，轉發時須保留授權聲明
- 不可以：收費販售本軟體或其修改版，或販售價值主要來自本軟體的產品與服務

以上是摘要，以 [LICENSE](LICENSE) 內容為準。
嘸蝦米字根表與讀音資料是行易有限公司的著作，不包含在本專案中，也不在這份授權範圍內。
