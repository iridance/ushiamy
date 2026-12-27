-- 打開「系統設定 → 鍵盤 → 編輯 → ＋ → 繁體中文」，每一步截圖並印出畫面上的文字。
property shots : ""

on snap(label)
	delay 2
	do shell script "screencapture -x " & quoted form of (shots & "/" & label & ".png")
end snap

on texts()
	set out to {}
	tell application "System Events" to tell process "System Settings"
		repeat with e in (get entire contents of window 1)
			try
				if role of e is "AXStaticText" then set end of out to (value of e as text)
			end try
		end repeat
	end tell
	set AppleScript's text item delimiters to " | "
	return out as text
end texts

on press(names)
	tell application "System Events" to tell process "System Settings"
		repeat with e in (get entire contents of window 1)
			try
				if role of e is "AXButton" then
					set label to ""
					try
						set label to (name of e as text)
					end try
					try
						set label to label & "/" & (description of e as text)
					end try
					repeat with n in names
						if label contains n then
							click e
							return label
						end if
					end repeat
				end if
			end try
		end repeat
	end tell
	return "找不到按鈕"
end press

on run argv
	set shots to item 1 of argv
	do shell script "open 'x-apple.systempreferences:com.apple.Keyboard-Settings.extension'"
	delay 6
	my snap("1-keyboard")
	log "編輯：" & my press({"Edit"})
	my snap("2-sources")
	log "目前：" & my texts()
	log "加入：" & my press({"Add", "add"})
	my snap("3-add")
	log "語言：" & my texts()
	tell application "System Events" to tell process "System Settings"
		repeat with e in (get entire contents of window 1)
			try
				if role of e is "AXRow" then
					if (value of static text 1 of UI element 1 of e as text) contains "Traditional" then
						select e
						exit repeat
					end if
				end if
			end try
		end repeat
	end tell
	my snap("4-traditional")
	log "清單：" & my texts()
end run
