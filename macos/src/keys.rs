//! NSEvent → 引擎按鍵。

use objc2_app_kit::{NSEvent, NSEventModifierFlags as Flags};
use ushiamy_engine::Key;

pub const CAPS_LOCK: u16 = 57;
pub const LEFT_SHIFT: u16 = 56;
pub const RIGHT_SHIFT: u16 = 60;
pub const SPACE: u16 = 49;

pub fn has_modifier(flags: Flags) -> bool {
    flags.intersects(Flags::Command | Flags::Control | Flags::Option)
}

/// 不受 Caps Lock 影響的字元（仍受 Shift 影響）
pub fn character(event: &NSEvent) -> Option<char> {
    let text = event.charactersIgnoringModifiers()?.to_string();
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c @ ' '..='~'), None) => Some(c),
        _ => None,
    }
}

/// `lowercase`：Shift+字母輸出小寫。`caps_is_toggle`：Caps Lock 用來切換中英，不鎖定大寫。
pub fn translate(event: &NSEvent, lowercase: bool, caps_is_toggle: bool) -> Option<Key> {
    let flags = event.modifierFlags();
    let shift = flags.contains(Flags::Shift);
    let caps = flags.contains(Flags::CapsLock);
    Some(match event.keyCode() {
        SPACE => Key::Space,
        36 | 76 => Key::Enter,
        51 => Key::Backspace,
        53 => Key::Escape,
        123 | 126 => Key::Prev,
        124 | 125 => Key::Next,
        116 => Key::PageUp,
        121 => Key::PageDown,
        48 | 114 | 115 | 117 | 119 => Key::Inert,
        _ => match character(event)? {
            c if !c.is_ascii_alphabetic() => Key::Char(c),
            c if caps && !caps_is_toggle => {
                // 大寫鎖定時照一般鍵盤規則：直接出英文，Shift 反轉大小寫
                let c = if shift { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() };
                Key::Letter { c, native: true }
            }
            c if !shift => Key::Char(c.to_ascii_lowercase()),
            c if lowercase => Key::Letter { c: c.to_ascii_lowercase(), native: false },
            c => Key::Letter { c: c.to_ascii_uppercase(), native: true },
        },
    })
}
