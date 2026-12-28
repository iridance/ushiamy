//! 編譯後的字根表：依字根排序的定長陣列，直接二分搜尋。
//!
//! 檔案格式（little-endian）：
//! `USHIAMY1` | u32 筆數 | u32 字串池長度 | 筆數 × (u32 key, u32 value) | 字串池
//!
//! key 每個字根佔 6 bit、靠左對齊，所以同一前綴的所有字碼必定相鄰。
//! value 是 Unicode 碼位；最高位為 1 時是字串池位移（詞組），池內為 u16 長度 + UTF-8。

use crate::{Lang, MAX_CODE, PHONETICS_FILE, Phonetics};
use std::collections::HashSet;
use std::path::Path;

const MAGIC: &[u8; 8] = b"USHIAMY1";
const HEADER: usize = 16;
const POOLED: u32 = 1 << 31;
/// 索引 +1 即為 6-bit 值，0 保留為「結尾」。
const ROOTS: &[u8; 44] = b"abcdefghijklmnopqrstuvwxyz,.'[]0123456789;/-";
/// 可作為第一個字根的數量（輔助字根不能開頭）。
const PRIMARY: usize = 31;

fn root_index(c: char) -> Option<usize> {
    ROOTS.iter().position(|&r| r as char == c)
}

/// a-z 與 `, . ' [ ]`
pub fn is_primary_root(c: char) -> bool {
    root_index(c).is_some_and(|i| i < PRIMARY)
}

pub fn is_root(c: char) -> bool {
    root_index(c).is_some()
}

pub fn encode(code: &str) -> Option<u32> {
    let mut key = 0;
    let mut n = 0;
    for c in code.chars() {
        if n == MAX_CODE {
            return None;
        }
        key |= (root_index(c)? as u32 + 1) << (6 * (MAX_CODE - 1 - n));
        n += 1;
    }
    (n > 0).then_some(key)
}

fn decode(key: u32) -> String {
    (0..MAX_CODE)
        .map(|n| (key >> (6 * (MAX_CODE - 1 - n))) & 63)
        .take_while(|&v| v != 0)
        .filter_map(|v| ROOTS.get(v as usize - 1).map(|&b| b as char))
        .collect()
}

#[derive(Default)]
pub struct Table {
    entries: Vec<(u32, u32)>,
    pool: Vec<u8>,
    /// 沒有讀音資料時是空的，同音字與注音查詢就不啟用
    pub phonetics: Phonetics,
}

impl Table {
    /// 從匯入後的目錄載入。沒有或損毀時回傳空表：引擎不會吃任何鍵，使用者仍能打英文。
    pub fn load(dir: &Path, lang: Lang) -> Table {
        let mut table = std::fs::read(dir.join(lang.file_name()))
            .ok()
            .and_then(|data| Table::from_bytes(&data).ok())
            .unwrap_or_default();
        if let Ok(text) = std::fs::read_to_string(dir.join(PHONETICS_FILE)) {
            table.phonetics = Phonetics::from_text(&text);
        }
        table
    }

    /// 加入自訂詞，排在同字碼的原有字後面；已經有的不重複加。
    /// 沒有字根表時不加，否則會變成只打得出自訂詞。
    pub fn add_user(&mut self, text: &str) {
        if self.is_empty() {
            return;
        }
        let mut user = Builder::default();
        crate::import::read_user(text, &mut user);
        let mut added = vec![];
        for (key, text) in user.items {
            if !self.range(key, key + 1).iter().any(|e| self.text(e.1).as_ref() == Some(&text)) {
                // 重複的已由 Builder 濾掉，所以最後再一次排序就好
                added.push((key, store(&text, &mut self.pool)));
            }
        }
        self.entries.append(&mut added);
        self.entries.sort_by_key(|e| e.0); // 穩定排序，保留候選順序
    }

    /// 把這張表打得出來的字排到前面（例如打繁出簡時簡體字優先），其餘順序不變。
    pub fn typeable_first(&self, chars: Vec<char>) -> Vec<char> {
        let known: HashSet<u32> = self.entries.iter().map(|e| e.1).collect();
        let (mut out, rest): (Vec<_>, Vec<_>) =
            chars.into_iter().partition(|&c| known.contains(&(c as u32)));
        out.extend(rest);
        out
    }

    pub fn from_bytes(data: &[u8]) -> Result<Table, String> {
        let u32_at = |o: usize| -> Option<u32> {
            Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?))
        };
        if data.get(..8) != Some(MAGIC) {
            return Err("不是 ushiamy 字根表".into());
        }
        let count = u32_at(8).ok_or("檔案不完整")? as usize;
        let pool_len = u32_at(12).ok_or("檔案不完整")? as usize;
        let body = count
            .checked_mul(8)
            .and_then(|n| n.checked_add(HEADER))
            .ok_or("筆數錯誤")?;
        if body.checked_add(pool_len) != Some(data.len()) {
            return Err("檔案長度不符".into());
        }
        let entries: Vec<_> = data[HEADER..body]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| {
                (
                    u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
                )
            })
            .collect();
        if !entries.is_sorted_by_key(|e| e.0) {
            return Err("字根表未排序".into());
        }
        Ok(Table { entries, pool: data[body..].to_vec(), phonetics: Phonetics::default() })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn text(&self, value: u32) -> Option<String> {
        if value & POOLED == 0 {
            return char::from_u32(value).map(String::from);
        }
        let at = (value & !POOLED) as usize;
        let len = u16::from_le_bytes(self.pool.get(at..at + 2)?.try_into().ok()?) as usize;
        let bytes = self.pool.get(at + 2..at + 2 + len)?;
        std::str::from_utf8(bytes).ok().map(String::from)
    }

    fn range(&self, lo: u32, hi: u32) -> &[(u32, u32)] {
        let a = self.entries.partition_point(|e| e.0 < lo);
        let b = self.entries.partition_point(|e| e.0 < hi);
        &self.entries[a..b]
    }

    /// 字碼完全相符的字，依原表順序。
    pub fn exact(&self, code: &str) -> Vec<String> {
        let Some(key) = encode(code) else { return vec![] };
        self.range(key, key + 1).iter().filter_map(|e| self.text(e.1)).collect()
    }

    /// 是否有任何字碼以 `code` 開頭（含完全相符）。
    pub fn has_prefix(&self, code: &str) -> bool {
        let Some(key) = encode(code) else { return false };
        let span = 1 << (6 * (MAX_CODE - code.chars().count()));
        !self.range(key, key + span).is_empty()
    }

    /// 字碼以 `code` 開頭（含完全相符）的單字，可能重複；不含詞組。
    pub fn chars_with_prefix(&self, code: &str) -> Vec<char> {
        let Some(key) = encode(code) else { return vec![] };
        let span = 1 << (6 * (MAX_CODE - code.chars().count()));
        self.range(key, key + span).iter().filter_map(|e| char::from_u32(e.1)).collect()
    }

    /// `*` 代表任意個字根。回傳 (字, 完整字碼)，同字只留第一筆。
    pub fn wildcard(&self, pattern: &str, limit: usize) -> Vec<(String, String)> {
        // 用 `*` 前的固定前綴縮小掃描範圍。
        let fixed = &pattern[..pattern.find('*').unwrap_or(pattern.len())];
        let slice = match encode(fixed) {
            Some(key) => self.range(key, key + (1 << (6 * (MAX_CODE - fixed.chars().count())))),
            None if fixed.is_empty() => &self.entries[..],
            None => return vec![],
        };
        let pattern: Vec<char> = pattern.chars().collect();
        let mut seen = HashSet::new();
        let mut out = vec![];
        for &(key, value) in slice {
            if out.len() == limit {
                break;
            }
            let code = decode(key);
            let chars: Vec<char> = code.chars().collect();
            if glob(&pattern, &chars) && seen.insert(value) {
                out.extend(self.text(value).map(|t| (t, code)));
            }
        }
        out
    }

    /// 打出 `text` 按鍵最少的字碼（非首選要多按一次選字鍵）。
    pub fn shortest_code(&self, text: &str) -> Option<String> {
        let mut chars = text.chars();
        let target = match (chars.next(), chars.next()) {
            (Some(c), None) => c as u32,
            _ => return None,
        };
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.1 == target)
            .map(|(i, e)| {
                let first = i == 0 || self.entries[i - 1].0 != e.0;
                let code = decode(e.0);
                (code.len() + usize::from(!first), !first, code)
            })
            .min()
            .map(|(_, _, code)| code)
    }
}

fn glob(pattern: &[char], s: &[char]) -> bool {
    match pattern.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|i| glob(rest, &s[i..])),
        Some((c, rest)) => s.first() == Some(c) && glob(rest, &s[1..]),
    }
}

/// 轉成表裡的 value；詞組會寫進字串池。
fn store(text: &str, pool: &mut Vec<u8>) -> u32 {
    let mut chars = text.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c as u32;
    }
    let at = pool.len() as u32;
    pool.extend((text.len() as u16).to_le_bytes());
    pool.extend(text.as_bytes());
    at | POOLED
}

/// 收集字碼並輸出成檔案。同字碼先加入者排前面。
#[derive(Default)]
pub struct Builder {
    items: Vec<(u32, String)>,
    seen: HashSet<(u32, String)>,
}

impl Builder {
    /// 字碼不合規則時回傳 false；重複的字直接忽略。
    pub fn add(&mut self, code: &str, text: &str) -> bool {
        if text.is_empty() || text.len() > u16::MAX as usize {
            return false;
        }
        let code = code.to_ascii_lowercase();
        if !code.chars().next().is_some_and(is_primary_root) {
            return false;
        }
        let Some(key) = encode(&code) else { return false };
        if self.seen.insert((key, text.to_string())) {
            self.items.push((key, text.to_string()));
        }
        true
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn build(mut self) -> Vec<u8> {
        self.items.sort_by_key(|i| i.0); // 穩定排序，保留候選順序
        let mut pool: Vec<u8> = vec![];
        let mut body = Vec::with_capacity(self.items.len() * 8);
        for (key, text) in &self.items {
            body.extend(key.to_le_bytes());
            body.extend(store(text, &mut pool).to_le_bytes());
        }
        let mut out = MAGIC.to_vec();
        out.extend((self.items.len() as u32).to_le_bytes());
        out.extend((pool.len() as u32).to_le_bytes());
        out.extend(body);
        out.extend(pool);
        out
    }
}
