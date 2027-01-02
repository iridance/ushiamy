#!/bin/bash
# 在 GitHub 的 Mac 上照使用者的步驟走一次（中文介面）：系統設定 → 加入有蝦米 → 在「文字編輯」打字。
# 每一步截圖到 $1。按鈕以座標點選，因為系統設定的按鈕沒有可用的名稱；只適用 1920x1080。
set -u
shots=$1; mkdir -p "$shots"
ime="/Library/Input Methods/Ushiamy.app/Contents/MacOS/Ushiamy"
# 程式沒有回應時不要一直等
osa() { perl -e 'alarm 20; exec @ARGV' osascript "$@"; }
at() { osa -e "tell application \"System Events\" to click at {$1, $2}" >/dev/null; sleep 2; }
key() { osa -e "tell application \"System Events\" to key code $1 ${2:-}"; sleep 0.5; }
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
defaults write com.apple.TextInputMenu visible -bool true
"$ime" install --select || exit 1
killall "System Settings"

touch note.txt; open -e note.txt; sleep 5
key 45; key 0; shot 5-組字中
key 49; shot 6-已送出
key 1 "using command down"; sleep 2; shot 7-已存檔
echo "打出的字：$(cat note.txt)"
grep -q 測 note.txt || exit 1

# 錯字修正預設關閉，從選單列的輸入法選單開啟
status=0
setting() { defaults read io.github.iridance.inputmethod.Ushiamy Proofread 2>/dev/null || echo 沒有設定; }
osa -e 'tell application "System Events" to get {name, menu bar items of menu bars} of (processes whose name contains "TextInput")'
osa <<'END' &
tell application "System Events" to tell process "TextInputMenuAgent"
  click menu bar item 1 of menu bar (count of menu bars)
end tell
END
sleep 3; shot 8-選單
osa -e 'tell application "System Events" to tell process "TextInputMenuAgent" to get {name, enabled} of menu items of menu 1 of menu bar item 1 of menu bar (count of menu bars)'
osa -e 'tell application "System Events" to tell process "TextInputMenuAgent" to click (first menu item whose name contains "顯示提示") of menu 1 of menu bar item 1 of menu bar (count of menu bars)'
sleep 2; shot 9-點選後
echo "選單設定後：$(setting)"
if [ "$(setting)" != 1 ]; then
  echo "FAIL 選單沒有改到設定"; status=1
  key 53
  defaults write io.github.iridance.inputmethod.Ushiamy Proofread -int 1
  killall Ushiamy; sleep 2
fi

# 己經了 → 停頓後出現提示 → 空白鍵套用
typo() { for k in 8 49 2 49 14 49; do key $k; done; sleep 1; shot "$1-提示"; key 49; shot "$1-套用"; }
osa -e 'tell application "TextEdit" to activate'; sleep 2
typo 文字編輯
key 1 "using command down"; sleep 2
echo "文字編輯：$(cat note.txt)"
grep -q 已經了 note.txt || status=1

cat > page.html <<'END'
<meta charset=utf-8><textarea id=t autofocus style="font-size:24px;margin:150px;width:600px;height:200px"></textarea>
<script>t.oninput = () => document.title = t.value</script>
END
# 像一般網站的編輯區：可編輯的段落，前面已經有很多字
cat > editor.html <<'END'
<meta charset=utf-8><div id=t contenteditable style="font-size:20px;margin:80px;width:700px"></div>
<script>
t.innerHTML = ('<p>' + '這是原本就有的文字。'.repeat(12) + '</p>').repeat(3) + '<p id=last>開頭</p>';
t.focus(); getSelection().selectAllChildren(last); getSelection().collapseToEnd();
t.oninput = () => document.title = last.innerText;
</script>
END
for app in Safari "Google Chrome" "Microsoft Edge"; do
  for page in page editor 網址列; do
    echo "== $app $page"
    file=$page.html; [ "$page" = 網址列 ] && file=page.html
    if [ "$app" = Safari ]; then
      open -a Safari "$file"
    else
      "/Applications/$app.app/Contents/MacOS/$app" --no-first-run --no-default-browser-check --use-mock-keychain \
        --user-data-dir="$PWD/profile-$app" "file://$PWD/$file" >/dev/null 2>&1 &
    fi
    # 第一次啟動很慢，太早打的字會不見：先試打到頁面有反應，再清空
    for _ in $(seq 20); do
      sleep 2; [ "$(osa -e "tell application \"System Events\" to get frontmost of process \"$app\"" 2>/dev/null)" = true ] && break
    done
    sleep 5
    if [ "$page" = page ]; then
      for _ in $(seq 10); do
        key 14; key 49; sleep 1
        case $(osa -e "tell application \"System Events\" to get name of windows of process \"$app\"") in *了*) break;; esac
      done
      key 0 "using command down"; key 51; sleep 1
    fi
    if [ "$page" = 網址列 ]; then
      key 37 "using command down"; typo "$app-$page"  # 結果看截圖
      killall "$app"; sleep 2; continue
    fi
    typo "$app-$page"
    title=$(osa -e "tell application \"System Events\" to get name of windows of process \"$app\"")
    echo "${app} ${page}：$title"
    case $title in *已經了*) ;; *) echo "FAIL $app $page"; status=1;; esac
    killall "$app"; sleep 2
  done
done
exit $status
