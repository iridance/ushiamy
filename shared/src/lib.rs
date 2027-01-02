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
    /// 中英文切換鍵二選一：true 為 Caps Lock（不再鎖定大寫，Shift+Caps Lock 仍可鎖定），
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
    /// 錯字修正：停頓時指出剛打的錯詞，按空白鍵套用
    pub proofread: bool,
    /// 錯字修正也用本機的 AI 檢查
    pub proofread_ai: bool,
    /// 停頓多久才提示（毫秒）
    pub proofread_delay: u32,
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
            proofread: false,
            proofread_ai: false,
            proofread_delay: 500,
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
    Proofread,
    ProofreadAi,
}

impl Switch {
    pub const ALL: [Switch; 7] = [
        Switch::CapsToggle,
        Switch::DefaultChinese,
        Switch::ShiftLowercase,
        Switch::ShowHints,
        Switch::ShowPhonetics,
        Switch::Proofread,
        Switch::ProofreadAi,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Switch::CapsToggle => "CapsToggle",
            Switch::DefaultChinese => "DefaultChinese",
            Switch::ShiftLowercase => "ShiftLowercase",
            Switch::ShowHints => "ShowHints",
            Switch::ShowPhonetics => "ShowPhonetics",
            Switch::Proofread => "Proofread",
            Switch::ProofreadAi => "ProofreadAi",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Switch::CapsToggle => "中英文切換鍵：on 為 Caps Lock，off 為 Shift",
            Switch::DefaultChinese => "預設輸入模式：on 為中文，off 為英文",
            Switch::ShiftLowercase => "Shift+字母輸出小寫英文",
            Switch::ShowHints => "提示簡碼",
            Switch::ShowPhonetics => "提示注音",
            Switch::Proofread => "錯字修正（按空白鍵套用，beta，只有 Windows 版的繁體模式）",
            Switch::ProofreadAi => "錯字修正也用 AI 檢查（beta，在這台電腦上執行）",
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
            proofread: flag(Switch::Proofread, d.proofread),
            proofread_ai: flag(Switch::ProofreadAi, d.proofread_ai),
            proofread_delay: read("ProofreadDelay").unwrap_or(d.proofread_delay).clamp(100, 5000),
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
            Switch::Proofread => self.proofread = on,
            Switch::ProofreadAi => self.proofread_ai = on,
        }
    }

    pub fn get(&self, s: Switch) -> bool {
        match s {
            Switch::CapsToggle => self.caps_toggle,
            Switch::DefaultChinese => self.default_chinese,
            Switch::ShiftLowercase => self.shift_lowercase,
            Switch::ShowHints => self.show_hints,
            Switch::ShowPhonetics => self.show_phonetics,
            Switch::Proofread => self.proofread,
            Switch::ProofreadAi => self.proofread_ai,
        }
    }
}
