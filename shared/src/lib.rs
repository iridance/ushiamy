//! 各平台共用的使用者設定；儲存位置依平台而定。
#![cfg(any(windows, target_os = "macos"))]

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod words;

#[cfg(target_os = "macos")]
use mac::reader;
#[cfg(target_os = "macos")]
pub use mac::write;
#[cfg(windows)]
use registry::reader;
#[cfg(windows)]
pub use registry::*;
#[cfg(windows)]
pub use words::*;

pub const NAME: &str = "有蝦米";

/// Windows 存在使用者資料夾的 .ushiamy\settings.txt，macOS 存在 UserDefaults。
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
    /// 自動完成：顯示建議的詞，按 Tab 採用
    pub suggest: bool,
    /// 背景學習：累計送出的漢字詞，給自動完成使用
    pub learn: bool,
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
            suggest: false,
            learn: false,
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
    Suggest,
    Learn,
}

impl Switch {
    pub const ALL: [Switch; 7] = [
        Switch::CapsToggle,
        Switch::DefaultChinese,
        Switch::ShiftLowercase,
        Switch::ShowHints,
        Switch::ShowPhonetics,
        Switch::Suggest,
        Switch::Learn,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Switch::CapsToggle => "CapsToggle",
            Switch::DefaultChinese => "DefaultChinese",
            Switch::ShiftLowercase => "ShiftLowercase",
            Switch::ShowHints => "ShowHints",
            Switch::ShowPhonetics => "ShowPhonetics",
            Switch::Suggest => "Suggest",
            Switch::Learn => "Learn",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Switch::CapsToggle => "中英切換熱鍵：on 為 Caps Lock，off 為 Shift",
            Switch::DefaultChinese => "預設輸入模式：on 為中文，off 為英文",
            Switch::ShiftLowercase => "Shift+字母輸出小寫英文",
            Switch::ShowHints => "提示簡碼",
            Switch::ShowPhonetics => "提示注音",
            Switch::Suggest => "自動完成（按 Tab 採用，beta，只有 Windows 版的繁體模式）",
            Switch::Learn => "自動完成從打字內容學習（beta，只存在這台電腦）",
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let d = Settings::default();
        let read = reader();
        let flag = |s: Switch, default| read(s.name()).map_or(default, |v| v != 0);
        Settings {
            caps_toggle: flag(Switch::CapsToggle, d.caps_toggle),
            default_chinese: flag(Switch::DefaultChinese, d.default_chinese),
            shift_lowercase: flag(Switch::ShiftLowercase, d.shift_lowercase),
            show_hints: flag(Switch::ShowHints, d.show_hints),
            show_phonetics: flag(Switch::ShowPhonetics, d.show_phonetics),
            suggest: flag(Switch::Suggest, d.suggest),
            learn: flag(Switch::Learn, d.learn),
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
            Switch::Suggest => self.suggest = on,
            Switch::Learn => self.learn = on,
        }
    }

    pub fn get(&self, s: Switch) -> bool {
        match s {
            Switch::CapsToggle => self.caps_toggle,
            Switch::DefaultChinese => self.default_chinese,
            Switch::ShiftLowercase => self.shift_lowercase,
            Switch::ShowHints => self.show_hints,
            Switch::ShowPhonetics => self.show_phonetics,
            Switch::Suggest => self.suggest,
            Switch::Learn => self.learn,
        }
    }
}
