-- 照使用者的步驟：在系統設定允許輸入法，再到「文字編輯」實際打字。每一步都截圖。
-- 按鈕以座標點選（GitHub 的 Mac 解析度固定），因為系統設定的按鈕沒有可用的名稱。
property shots : ""
property ime : "'/Library/Input Methods/Ushiamy.app/Contents/MacOS/Ushiamy' "

on snap(label)
	delay 2
	do shell script "screencapture -x " & quoted form of (shots & "/" & label & ".png")
end snap

on clickAt(x, y)
	tell application "System Events" to click at {x, y}
end clickAt

on run argv
	set shots to item 1 of argv
	do shell script "open 'x-apple.systempreferences:com.apple.Keyboard-Settings.extension'"
	delay 6
	my snap("1-ask")
	my clickAt(1019, 617) -- 允許
	my snap("2-allowed")
	log "允許後：" & (do shell script ime & "status")
	my clickAt(1262, 559) -- 輸入方式：編輯…
	my snap("3-sources")
	tell application "System Events" to key code 53
	try
		log "切換：" & (do shell script ime & "install --select 2>&1")
	on error e
		log "切換失敗：" & e
	end try
	log "切換後：" & (do shell script ime & "status; defaults read com.apple.HIToolbox AppleSelectedInputSources")

	tell application "TextEdit"
		activate
		make new document
	end tell
	delay 4
	my snap("4-textedit")
	tell application "System Events"
		key code 45
		delay 0.3
		key code 0
	end tell
	my snap("5-composing")
	tell application "System Events" to key code 49
	my snap("6-committed")
	tell application "TextEdit" to set typed to text of document 1
	log "打出的字：" & typed
	if typed does not contain "測" then error "沒有打出「測」"
end run
