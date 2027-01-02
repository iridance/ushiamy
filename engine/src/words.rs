//! 內建詞庫：錯字修正用來判斷一串字本身是不是詞。
//!
//! 取自小麥注音的詞頻檔，由 build.rs 轉成定長紀錄內嵌，直接查詢、不佔額外記憶體。

/// 每筆：6 個 u16（不足補 0），依字排序
static WORDS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/words.bin"));
const LEN: usize = 6;
const SIZE: usize = LEN * 2;

fn word(i: usize) -> [u16; LEN] {
    let r = &WORDS[i * SIZE..(i + 1) * SIZE];
    std::array::from_fn(|n| u16::from_le_bytes([r[n * 2], r[n * 2 + 1]]))
}

/// 內建詞庫裡有沒有這個詞
pub fn is_word(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut key = [0; LEN];
    let Some(slot) = key.get_mut(..units.len()) else { return false };
    slot.copy_from_slice(&units);
    let (mut lo, mut hi) = (0, WORDS.len() / SIZE);
    while lo < hi {
        let mid = (lo + hi) / 2;
        match word(mid).cmp(&key) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    false
}
