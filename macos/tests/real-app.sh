#!/bin/bash
# 在 GitHub 的 Mac 上照使用者的步驟走一次（中文介面）：系統設定 → 加入有蝦米 → 在「文字編輯」打字。
# 每一步截圖到 $1。按鈕以座標點選，因為系統設定的按鈕沒有可用的名稱；只適用 1920x1080。
set -u
shots=$1; mkdir -p "$shots"
ime="/Library/Input Methods/Ushiamy.app/Contents/MacOS/Ushiamy"
at() { osascript -e "tell application \"System Events\" to click at {$1, $2}" >/dev/null; sleep 2; }
key() { osascript -e "tell application \"System Events\" to key code $1 ${2:-}"; sleep 0.5; }
shot() { sleep 1; screencapture -x "$shots/$1.png"; }

defaults write -g AppleLanguages '("zh-Hant-TW", "en-US")'
killall "System Settings" 2>/dev/null; sleep 1
open "x-apple.systempreferences:com.apple.Keyboard-Settings.extension"; sleep 6
shot 1-設定
at 1019 617            # 有詢問視窗時按「允許」
at 1262 559            # 輸入方式：編輯…
at 656 731; shot 2-加入 # ＋
key 125; key 126; shot 3-換語言再換回來
at 1185 675; shot 4-已加入
"$ime" status
# 錯字修正預設關閉；設定要在輸入法啟動前寫入
defaults write io.github.iridance.inputmethod.Ushiamy Proofread -int 1
killall Ushiamy 2>/dev/null; sleep 1
"$ime" install --select || exit 1
killall "System Settings"

touch note.txt; open -e note.txt; sleep 5
key 45; key 0; shot 5-組字中
key 49; shot 6-已送出
key 1 "using command down"; sleep 2; shot 7-已存檔
echo "打出的字：$(cat note.txt)"
grep -q 測 note.txt || exit 1

# 錯字修正：己經了 → 停頓後出現提示 → 空白鍵套用
for k in 8 49 2 49 14 49; do key $k; done
sleep 1; shot 8-錯字提示
key 49; shot 9-已套用
key 1 "using command down"; sleep 2
echo "套用後：$(cat note.txt)"
pgrep -lx Ushiamy; ls ~/Library/Logs/DiagnosticReports 2>/dev/null
grep -q 已經了 note.txt
