//! 把小麥注音的詞頻檔（data/phrase.occ）轉成可直接二分搜尋的定長紀錄，見 src/words.rs。

use std::collections::BTreeSet;
use std::path::Path;

/// 詞長上限，和 words.rs 一致
const LEN: usize = 6;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=data/phrase.occ");
    let text = std::fs::read_to_string("data/phrase.occ").expect("讀不到 data/phrase.occ");
    let mut words: BTreeSet<[u16; LEN]> = BTreeSet::new();
    for line in text.lines() {
        let Some((word, count)) = line.split_once(' ') else { continue };
        let count: u32 = count.trim().parse().unwrap_or(0);
        let units: Vec<u16> = word.encode_utf16().collect();
        if count > 0 && (2..=LEN).contains(&units.len()) && units.iter().all(|u| (0x3400..0xa000).contains(u)) {
            let mut key = [0; LEN];
            key[..units.len()].copy_from_slice(&units);
            words.insert(key);
        }
    }
    let words: Vec<u8> = words.iter().flatten().flat_map(|u| u.to_le_bytes()).collect();
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("words.bin"), words).unwrap();
}
