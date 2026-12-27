//! DLL 與安裝工具共用的識別碼與使用者設定。
#![cfg(windows)]

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows_core::{GUID, HSTRING, PCWSTR, Result, w};

pub const NAME: &str = "有蝦米";
pub const CLSID_SERVICE: GUID = GUID::from_u128(0x6c1e6a52_3f0b_4c3e_9d5b_7a52e1c84f10);
pub const GUID_PROFILE: GUID = GUID::from_u128(0x0d9b3c77_52a4_4b1f_8a36_b0f4c92e6d21);
pub const GUID_DISPLAY_ATTRIBUTE: GUID = GUID::from_u128(0x8f4b21d6_91ce_4e07_b8d3_25c60af7e932);
pub const GUID_CANDIDATE_UI: GUID = GUID::from_u128(0xe27a40b9_0c65_4d92_a1f8_63d95b1c7e43);
/// zh-TW
pub const LANGID: u16 = 0x0404;

pub const KEY: PCWSTR = w!("Software\\Ushiamy");

/// 存在 HKCU\Software\Ushiamy，全部是 DWORD。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 中英切換熱鍵二選一：true 為 Caps Lock（不再鎖定大寫，Shift+Caps Lock 仍可鎖定），
    /// false 為單按 Shift
    pub caps_toggle: bool,
    /// 切到本輸入法時預設為中文（否則英文）
    pub default_chinese: bool,
    /// 中文模式下 Shift+字母輸出小寫英文（否則大寫）
    pub shift_lowercase: bool,
    /// 在候選字旁提示簡碼
    pub show_hints: bool,
    /// 在候選字旁提示注音
    pub show_phonetics: bool,
    /// 候選字大小（DIP）
    pub font_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            caps_toggle: true,
            default_chinese: true,
            shift_lowercase: false,
            show_hints: true,
            show_phonetics: false,
            font_size: 18,
        }
    }
}

/// 可開關的設定
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    CapsToggle,
    DefaultChinese,
    ShiftLowercase,
    ShowHints,
    ShowPhonetics,
}

impl Switch {
    pub const ALL: [Switch; 5] = [
        Switch::CapsToggle,
        Switch::DefaultChinese,
        Switch::ShiftLowercase,
        Switch::ShowHints,
        Switch::ShowPhonetics,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Switch::CapsToggle => "CapsToggle",
            Switch::DefaultChinese => "DefaultChinese",
            Switch::ShiftLowercase => "ShiftLowercase",
            Switch::ShowHints => "ShowHints",
            Switch::ShowPhonetics => "ShowPhonetics",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Switch::CapsToggle => "中英切換熱鍵：on 為 Caps Lock，off 為 Shift",
            Switch::DefaultChinese => "預設輸入模式：on 為中文，off 為英文",
            Switch::ShiftLowercase => "Shift+字母輸出小寫英文",
            Switch::ShowHints => "提示簡碼",
            Switch::ShowPhonetics => "提示注音",
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let d = Settings::default();
        let flag = |s: Switch, default| read(s.name()).map_or(default, |v| v != 0);
        Settings {
            caps_toggle: flag(Switch::CapsToggle, d.caps_toggle),
            default_chinese: flag(Switch::DefaultChinese, d.default_chinese),
            shift_lowercase: flag(Switch::ShiftLowercase, d.shift_lowercase),
            show_hints: flag(Switch::ShowHints, d.show_hints),
            show_phonetics: flag(Switch::ShowPhonetics, d.show_phonetics),
            font_size: read("FontSize").unwrap_or(d.font_size).clamp(12, 48),
        }
    }

    pub fn set(&mut self, s: Switch, on: bool) {
        match s {
            Switch::CapsToggle => self.caps_toggle = on,
            Switch::DefaultChinese => self.default_chinese = on,
            Switch::ShiftLowercase => self.shift_lowercase = on,
            Switch::ShowHints => self.show_hints = on,
            Switch::ShowPhonetics => self.show_phonetics = on,
        }
    }

    pub fn get(&self, s: Switch) -> bool {
        match s {
            Switch::CapsToggle => self.caps_toggle,
            Switch::DefaultChinese => self.default_chinese,
            Switch::ShiftLowercase => self.shift_lowercase,
            Switch::ShowHints => self.show_hints,
            Switch::ShowPhonetics => self.show_phonetics,
        }
    }
}

fn read(name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

/// 市集 App（AppContainer）內沒有寫入權限，會回傳錯誤。
pub fn write(name: &str, value: u32) -> Result<()> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            &HSTRING::from(name),
            REG_DWORD.0,
            Some((&raw const value).cast()),
            4,
        )
        .ok()
    }
}
