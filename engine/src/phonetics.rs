//! 注音讀音表：同音字查詢、注音查詢與注音提示共用。
//!
//! 檔案是 UTF-8 文字，每行「標準注音鍵盤按鍵 空白 同音字」，字依常用程度排列，
//! 例如 `vu8 蝦瞎`。一聲不加聲調鍵。

const KEYS: &str = "1qaz2wsxedcrfv5tgbyhnujm8ik,9ol.0p;/-6347";
const SYMBOLS: &str = "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦˊˇˋ˙";

/// 聲母 0、介音 1、韻母 2、聲調 3
fn slot(key: char) -> Option<usize> {
    KEYS.find(key).map(|i| match i {
        0..=20 => 0,
        21..=23 => 1,
        24..=36 => 2,
        _ => 3,
    })
}

pub fn is_tone(key: char) -> bool {
    slot(key) == Some(3)
}

/// 加上一個注音鍵；同類的符號以新的取代，並維持聲、介、韻、調的順序。
pub fn put(keys: &str, key: char) -> Option<String> {
    let new = slot(key)?;
    let mut all: Vec<char> = keys.chars().filter(|&k| slot(k) != Some(new)).collect();
    all.push(key);
    all.sort_by_key(|&k| slot(k));
    Some(all.into_iter().collect())
}

/// 按鍵 → 注音符號
pub fn spell(keys: &str) -> String {
    keys.chars().filter_map(|k| SYMBOLS.chars().nth(KEYS.find(k)?)).collect()
}

#[derive(Default)]
pub struct Phonetics {
    groups: Vec<(String, Vec<char>)>,
}

impl Phonetics {
    pub fn from_text(text: &str) -> Phonetics {
        let groups = text
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(keys, chars)| (keys.to_string(), chars.chars().collect()))
            .collect();
        Phonetics { groups }
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// 這個讀音的所有字
    pub fn exact(&self, keys: &str) -> Vec<char> {
        self.groups.iter().find(|g| g.0 == keys).map_or(vec![], |g| g.1.clone())
    }

    /// 這個字的所有讀音（注音符號）
    pub fn readings(&self, c: char) -> Vec<String> {
        self.groups.iter().filter(|g| g.1.contains(&c)).map(|g| spell(&g.0)).collect()
    }

    /// 與這個字任一讀音相同的字；破音字會依讀音接續列出。
    pub fn homophones(&self, c: char) -> Vec<char> {
        let mut out: Vec<char> = vec![];
        for group in self.groups.iter().filter(|g| g.1.contains(&c)) {
            for &other in &group.1 {
                if !out.contains(&other) {
                    out.push(other);
                }
            }
        }
        out
    }
}
