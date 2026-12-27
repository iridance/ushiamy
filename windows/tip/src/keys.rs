//! 虛擬鍵 → 引擎按鍵。

use ushiamy_engine::Key;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::GetMessageExtraInfo;

/// 標記我們自己補送的 Caps Lock，避免又被當成使用者按鍵。
const INJECTED: usize = 0x5348_524d;

pub fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

/// 長按造成的重複 keydown
pub fn is_repeat(lparam: LPARAM) -> bool {
    lparam.0 & (1 << 30) != 0
}

pub fn has_modifier() -> bool {
    [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(is_down)
}

pub fn is_injected() -> bool {
    unsafe { GetMessageExtraInfo().0 as usize == INJECTED }
}

/// 輸入法吃掉 Caps Lock 也擋不住系統切換鎖定狀態，所以在放開後補按一次還原。
/// 回傳是否真的有補送按鍵。
pub fn release_caps_lock() -> bool {
    if unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 == 0 {
        return false;
    }
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VK_CAPITAL, wScan: 0x3a, dwFlags: flags, time: 0, dwExtraInfo: INJECTED },
        },
    };
    unsafe {
        SendInput(&[input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) > 0
    }
}

/// `lowercase`：Shift+字母要輸出小寫。
pub fn translate(wparam: WPARAM, lparam: LPARAM, lowercase: bool) -> Option<Key> {
    let vk = VIRTUAL_KEY(wparam.0 as u16);
    Some(match vk {
        VK_SPACE => Key::Space,
        VK_RETURN => Key::Enter,
        VK_BACK => Key::Backspace,
        VK_ESCAPE => Key::Escape,
        VK_UP | VK_LEFT => Key::Prev,
        VK_DOWN | VK_RIGHT => Key::Next,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_TAB if !is_down(VK_SHIFT) => Key::Tab,
        VK_TAB | VK_HOME | VK_END | VK_DELETE | VK_INSERT => Key::Inert,
        VK_PACKET | VK_PROCESSKEY => return None,
        VIRTUAL_KEY(0x41..=0x5a) => {
            let c = character(vk, lparam)?;
            let caps = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
            match (caps, is_down(VK_SHIFT)) {
                (false, false) => Key::Char(c),
                // 大寫鎖定時照一般鍵盤規則：直接出英文，Shift 反轉大小寫
                (true, _) => Key::Letter { c, native: true },
                (false, true) if lowercase => Key::Letter { c: c.to_ascii_lowercase(), native: false },
                (false, true) => Key::Letter { c, native: true },
            }
        }
        _ => Key::Char(character(vk, lparam)?),
    })
}

fn character(vk: VIRTUAL_KEY, lparam: LPARAM) -> Option<char> {
    let mut state = [0u8; 256];
    let mut buf = [0u16; 4];
    let scan = (lparam.0 >> 16) as u32 & 0xff;
    // 旗標 1<<2：不改動系統的 dead key 狀態
    let n = unsafe {
        GetKeyboardState(&mut state).ok()?;
        ToUnicode(vk.0 as u32, scan, Some(&state), &mut buf, 1 << 2)
    };
    let c = char::from_u32(buf[0] as u32)?;
    (n == 1 && (' '..='~').contains(&c)).then_some(c)
}
