//! 把小麥注音的詞頻檔（data/phrase.occ）轉成可直接二分搜尋的定長紀錄，見 src/suggest.rs。

use std::collections::BTreeMap;
use std::path::Path;

/// 詞長上限，和 suggest.rs 一致
const LEN: usize = 6;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=data/phrase.occ");
    let text = std::fs::read_to_string("data/phrase.occ").expect("讀不到 data/phrase.occ");
    let mut words: BTreeMap<[u16; LEN], u32> = BTreeMap::new();
    // 字 → (出現在詞首的次數, 出現在詞尾的次數)，單字詞也算
    let mut chars: BTreeMap<u16, (u32, u32)> = BTreeMap::new();
    for line in text.lines() {
        let Some((word, count)) = line.split_once(' ') else { continue };
        let count: u32 = count.trim().parse().unwrap_or(0);
        let units: Vec<u16> = word.encode_utf16().collect();
        if count == 0 || !units.iter().all(|u| (0x3400..0xa000).contains(u)) {
            continue;
        }
        chars.entry(units[0]).or_default().0 += count;
        chars.entry(units[units.len() - 1]).or_default().1 += count;
        if (2..=LEN).contains(&units.len()) {
            let mut key = [0; LEN];
            key[..units.len()].copy_from_slice(&units);
            words.insert(key, count);
        }
    }
    let out = std::env::var("OUT_DIR").unwrap();
    let words: Vec<u8> = words
        .iter()
        .flat_map(|(key, n)| key.iter().flat_map(|u| u.to_le_bytes()).chain(n.to_le_bytes()))
        .collect();
    let chars: Vec<u8> = chars
        .iter()
        .flat_map(|(c, (start, end))| [u32::from(*c), *start, *end].into_iter().flat_map(u32::to_le_bytes))
        .collect();
    std::fs::write(Path::new(&out).join("words.bin"), words).unwrap();
    std::fs::write(Path::new(&out).join("chars.bin"), chars).unwrap();
}
