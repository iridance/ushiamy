//! 自動完成：由剛送出的字與正在打的字根，猜整個詞剩下的部分。
//!
//! 詞庫是小麥注音的詞頻檔，由 build.rs 轉成定長紀錄內嵌，直接查詢、不佔額外記憶體。

use crate::{Table, learn::Learned};
use std::collections::{HashMap, HashSet};

/// 每筆：6 個 u16（不足補 0）+ u32 次數，依字排序
static WORDS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/words.bin"));
/// 每筆：u32 字 + u32 詞首次數 + u32 詞尾次數，依字排序
static CHARS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/chars.bin"));
const LEN: usize = 6;
const WORD: usize = LEN * 2 + 4;
const CHAR: usize = 12;

/// 最多參考前面幾個字
pub const CONTEXT: usize = 3;
/// 低於這個把握就不建議，寧可少出現也不要干擾
const CONFIDENCE: f64 = 0.5;
const MIN_COUNT: u32 = 2;

type Key = [u16; LEN];

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn word(i: usize) -> (Key, u32) {
    let r = &WORDS[i * WORD..(i + 1) * WORD];
    (std::array::from_fn(|n| u16::from_le_bytes([r[n * 2], r[n * 2 + 1]])), u32_at(r, LEN * 2))
}

/// 第一筆讓 `less` 為 false 的索引
fn search(count: usize, less: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if less(mid) { lo = mid + 1 } else { hi = mid }
    }
    lo
}

/// (詞首次數, 詞尾次數)
fn char_counts(c: u16) -> (u32, u32) {
    let count = CHARS.len() / CHAR;
    let i = search(count, |i| u32_at(CHARS, i * CHAR) < u32::from(c));
    if i < count && u32_at(CHARS, i * CHAR) == u32::from(c) {
        (u32_at(CHARS, i * CHAR + 4), u32_at(CHARS, i * CHAR + 8))
    } else {
        (0, 0)
    }
}

fn total() -> f64 {
    (0..CHARS.len() / CHAR).map(|i| f64::from(u32_at(CHARS, i * CHAR + 4))).sum()
}

/// `recent` 是剛送出的字，`code` 是下一個字已打的字根。回傳從下一個字開始的建議。
pub fn complete(table: &Table, learned: &Learned, recent: &str, code: &str) -> Option<String> {
    if recent.is_empty() {
        return None;
    }
    let next: HashSet<u16> = table
        .chars_with_prefix(code)
        .into_iter()
        .filter_map(|c| u16::try_from(c as u32).ok())
        .collect();
    if next.is_empty() {
        return None;
    }
    // 使用者自己的用詞優先
    if let Some(text) = learned.complete(recent, &next).filter(|text| worth(table, text, code)) {
        return Some(text);
    }
    let starts: f64 = next.iter().map(|&c| f64::from(char_counts(c).0)).sum();
    let chance = starts / total();
    let recent: Vec<u16> = recent.encode_utf16().collect();
    // 前文越長越可靠，先試最長的
    (1..=recent.len().min(CONTEXT))
        .rev()
        .find_map(|k| best(&recent[recent.len() - k..], &next, chance))
        .filter(|text| worth(table, text, code))
}

/// `chance`：下一個字其實是新詞開頭、又剛好符合字根的機率
fn best(before: &[u16], next: &HashSet<u16>, chance: f64) -> Option<String> {
    let k = before.len();
    let mut key = [0; LEN];
    key[..k].copy_from_slice(before);
    let count = WORDS.len() / WORD;
    let from = search(count, |i| word(i).0 < key);
    let mut alone = 0; // 前文本身就是完整的詞
    let mut sum = 0;
    let mut found: HashMap<Key, u32> = HashMap::new();
    for (key, n) in (from..count).map(word).take_while(|(key, _)| key[..k] == *before) {
        if key[k] == 0 {
            alone = n;
        } else if next.contains(&key[k]) {
            sum += n;
            found.insert(key, n);
        }
    }
    if k == 1 {
        alone = char_counts(before[0]).1;
    }
    // 次數相同時固定選排序在前的，結果才會穩定
    let (key, n) = found.into_iter().max_by_key(|&(key, n)| (n, std::cmp::Reverse(key)))?;
    let confidence = f64::from(n) / (f64::from(sum) + f64::from(alone) * chance);
    (n >= MIN_COUNT && confidence >= CONFIDENCE)
        .then(|| String::from_utf16_lossy(&key[k..]).trim_end_matches('\0').to_string())
}

/// 內建詞庫裡有沒有這個詞
pub fn is_word(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut key = [0; LEN];
    let Some(slot) = key.get_mut(..units.len()) else { return false };
    slot.copy_from_slice(&units);
    let count = WORDS.len() / WORD;
    let i = search(count, |i| word(i).0 < key);
    i < count && word(i).0 == key
}

/// 只剩一個字、又快打完時，按 Tab 並不省事。
fn worth(table: &Table, text: &str, code: &str) -> bool {
    text.chars().count() > 1
        || table.shortest_code(text).is_some_and(|full| full.len() >= code.len() + 2)
}
