# Code signing policy

> **草稿（Draft）**：有蝦米還沒有申請 SignPath Foundation，目前發布的檔案都沒有受信任的數位簽章。
> This is a draft. Ushiamy has not applied to SignPath Foundation yet, and current releases are not signed.

## 簽章

Windows 版預計申請 SignPath Foundation 的免費簽章。通過並開始簽章後，這一節會改為：

> Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org)

macOS 版不在 SignPath 的範圍內。

- 只簽由本專案原始碼建置的檔案：`UshiamySetup.exe` 與其中的 `ushiamy.dll`（64 與 32 位元）。
- 檔案由 [GitHub Actions](.github/workflows/release.yml) 從公開的版本標籤自動建置，不簽在個人電腦上建置的檔案。
- 每次發布都要由核准者手動核准簽章。

## 人員

| 角色 | 成員 |
| --- | --- |
| Committers and reviewers | [iridance](https://github.com/iridance) |
| Approvers | [iridance](https://github.com/iridance) |

其他人提出的變更，都要由 reviewer 審查後才會合併。

## 隱私聲明（Privacy policy）

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

有蝦米沒有連網功能，不會把你輸入的內容傳送出去。字根表、自訂詞與設定只存在你的電腦上。

Windows 版可以選擇開啟「從打字內容學習」（預設關閉），在你的電腦上累計常用的漢字詞，隨時可以檢視與清除。記錄的內容與保存方式見 [README](README.md#從打字內容學習)。

## 系統變更與移除

Windows 版安裝時會要求系統管理員權限，把輸入法放進 `Program Files\Ushiamy`、向系統登錄，並加入目前使用者的語言清單。移除方式見 [README](README.md#移除)。

## 回報問題

懷疑檔案遭竄改或簽章有問題時，請到 [Issues](https://github.com/iridance/ushiamy/issues) 回報。
