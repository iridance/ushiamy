//! 無蝦米查碼引擎。不依賴 Windows，可在任何平台測試。

pub mod import;
pub mod phonetics;
pub mod session;
pub mod slip;
pub mod source;
pub mod table;
pub mod typo;
pub mod words;

pub use phonetics::Phonetics;
pub use session::{Candidate, Command, Key, Outcome, Session};
pub use table::{Builder, Table};

/// 一個字最多五個字根。
pub const MAX_CODE: usize = 5;
/// 每頁候選字數，對應數字鍵 0-9。
pub const PAGE: usize = 10;

/// 讀音表的檔名，與字根表放在一起。
pub const PHONETICS_FILE: &str = "phonetics.txt";

/// 輸出模式，各自對應一張字根表。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Traditional,
    Simplified,
    /// 打繁出簡
    TradToSimp,
    Japanese,
}

impl Lang {
    pub const ALL: [Lang; 4] = [
        Lang::Traditional,
        Lang::Simplified,
        Lang::TradToSimp,
        Lang::Japanese,
    ];

    pub fn file_name(self) -> &'static str {
        match self {
            Lang::Traditional => "trad.ushiamy",
            Lang::Simplified => "simp.ushiamy",
            Lang::TradToSimp => "t2s.ushiamy",
            Lang::Japanese => "japanese.ushiamy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::Traditional => "繁體中文",
            Lang::Simplified => "簡體中文",
            Lang::TradToSimp => "打繁出簡",
            Lang::Japanese => "日文",
        }
    }

    /// 工作列圖示用的單字。
    pub fn glyph(self) -> &'static str {
        match self {
            Lang::Traditional => "中",
            Lang::Simplified => "简",
            Lang::TradToSimp => "台",
            Lang::Japanese => "日",
        }
    }
}
