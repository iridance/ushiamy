//! 錯字修正：在已送出的文字裡找字庫（data/typos.txt）收錄的錯詞。
//!
//! 字庫也收了單看詞無法判斷對錯的寫法，這裡只提示有把握的，寧可少改。

use crate::words::is_word;
use std::collections::HashMap;
use std::sync::OnceLock;

/// 往前最多看幾個 UTF-16 單位
pub const LOOK_BACK: usize = 128;
/// 詞庫的詞長上限
const LONGEST: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typo {
    /// 錯詞開頭到文字結尾有幾個 UTF-16 單位
    pub back: usize,
    pub wrong: String,
    pub right: String,
}

/// 錯詞 → 正詞；有好幾種正確寫法的不收
fn words() -> &'static HashMap<&'static str, &'static str> {
    static WORDS: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut all: HashMap<&str, Option<&str>> = HashMap::new();
        for line in include_str!("../data/typos.txt").lines() {
            if line.starts_with(['#', '=', '~']) {
                continue;
            }
            if let Some((wrong, right)) = line.trim().split_once(' ') {
                all.entry(wrong).and_modify(|r| *r = None).or_insert(Some(right));
            }
        }
        all.into_iter().filter_map(|(wrong, right)| Some((wrong, right?))).filter(|(w, r)| is_certain(w, r)).collect()
    })
}

/// 錯詞本身也是詞，或只差在「的、得、地」時，要看上下文才知道對錯
fn is_certain(wrong: &str, right: &str) -> bool {
    !is_word(wrong) && !wrong.chars().zip(right.chars()).any(|(a, b)| a != b && "的得地".contains(a))
}

/// 標點或空白，用來分段
pub fn is_boundary(c: char) -> bool {
    c.is_whitespace() || c.is_ascii_punctuation() || matches!(c, '\u{2010}'..='\u{2027}' | '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff40}' | '\u{ff5b}'..='\u{ff65}' | '\u{fffc}')
}

/// 在游標前的文字裡找第一個錯詞：看最後一段，以及 `fresh`（剛打的 UTF-16 單位數）所在的各段。
pub fn find(text: &str, fresh: usize, skip: impl Fn(&Typo) -> bool) -> Option<Typo> {
    let chars: Vec<char> = text.chars().collect();
    let units = |c: &[char]| c.iter().map(|c| c.len_utf16()).sum::<usize>();
    let mut end = chars.len() - chars.iter().rev().take_while(|&&c| is_boundary(c)).count();
    let mut found = None;
    while end > 0 {
        let start = chars[..end].iter().rposition(|&c| is_boundary(c)).map_or(0, |i| i + 1);
        let typo = |at: usize, wrong: &str, right: &str| Typo { back: units(&chars[start + at..]), wrong: wrong.into(), right: right.into() };
        if let Some((at, wrong, right)) = in_segment(&chars[start..end], |at, wrong, right| skip(&typo(at, wrong, right))) {
            found = Some(typo(at, wrong, right));
        }
        end = start - chars[..start].iter().rev().take_while(|&&c| is_boundary(c)).count();
        if units(&chars[end..]) >= fresh {
            break;
        }
    }
    found
}

fn in_segment(text: &[char], skip: impl Fn(usize, &str, &str) -> bool) -> Option<(usize, &'static str, &'static str)> {
    let longest = words().keys().map(|w| w.chars().count()).max().unwrap_or(0);
    for i in 0..text.len() {
        for j in (i + 2..=text.len().min(i + longest)).rev() {
            let word: String = text[i..j].iter().collect();
            if let Some((&wrong, &right)) = words().get_key_value(word.as_str())
                && !skip(i, wrong, right)
                && !crosses(text, i, j)
            {
                return Some((i, wrong, right));
            }
        }
    }
    None
}

/// 是否有別的詞跨過兩端或把它包在裡面，例如「可以經過」裡的「以經」
fn crosses(text: &[char], i: usize, j: usize) -> bool {
    (0..j).any(|a| {
        (i + 1..=text.len().min(a + LONGEST)).any(|b| {
            let (len, inside) = (b.saturating_sub(a), i <= a && b <= j);
            len >= 2 && !inside && is_word(&text[a..b].iter().collect::<String>())
        })
    })
}
