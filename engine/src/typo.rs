//! 錯字修正：在已送出的文字裡找字庫（data/typos.txt）收錄的錯詞。
//!
//! 字庫也收了單看詞無法判斷對錯的寫法，這裡只提示有把握的，寧可少改。

use crate::words::is_word;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// 往前最多看幾個 UTF-16 單位
pub const LOOK_BACK: usize = 128;
/// 放在文字開頭，代表前面還有沒讀到的內容
pub const CUT: char = '\u{fffc}';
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

/// 沒理會提示、繼續打字時，同一處最多提示幾次
pub const TIMES: u32 = 3;
/// 最多記住幾處提示過的地方
const REMEMBER: usize = 64;

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 從 `text` 開頭到錯詞為止，以 `word` 取代錯詞
pub fn up_to(text: &str, typo: &Typo, word: &str) -> Option<String> {
    let all: Vec<u16> = text.encode_utf16().collect();
    let at = all.len().checked_sub(typo.back)?;
    Some(String::from_utf16_lossy(&all[..at]).trim_start_matches(CUT).to_string() + word)
}

/// 看得到文件開頭，沒有被截斷
fn is_whole(text: &str) -> bool {
    units(text) < LOOK_BACK && !text.starts_with(CUT)
}

/// 記下的 `seen` 是不是現在 `text` 裡的 `place`。文字夠長時，繼續打字會讓開頭往後移。
fn is_same(seen: &str, place: &str, text: &str) -> bool {
    seen == place || !is_whole(text) && seen.ends_with(place)
}

/// 提示過與關掉的錯詞
#[derive(Default)]
pub struct Memory {
    /// 提示過的地方與次數。記的是從取到的文字開頭到那個詞為止，別處的同一個詞才不會被擋住
    seen: Vec<(String, u32)>,
    /// 按 Esc 關掉的錯詞，之後不再提示
    dismissed: HashSet<String>,
}

impl Memory {
    /// 這個詞關掉過，或這一處提示超過 `times` 次
    pub fn skips(&self, text: &str, typo: &Typo, times: u32) -> bool {
        if self.dismissed.contains(&typo.wrong) {
            return true;
        }
        let Some(place) = up_to(text, typo, &typo.wrong) else { return true };
        self.seen.iter().any(|(s, n)| *n > times && is_same(s, &place, text))
    }

    /// 記下這一處又提示了一次
    pub fn count(&mut self, place: String, text: &str) {
        if let Some((_, n)) = self.seen.iter_mut().find(|(s, _)| is_same(s, &place, text)) {
            *n += 1;
            return;
        }
        if self.seen.len() >= REMEMBER {
            self.seen.remove(0);
        }
        self.seen.push((place, 1));
    }

    /// 改好之後：後面各處的開頭跟著變，改好的詞也不要再建議改回去
    pub fn replaced(&mut self, old: &str, new: String) {
        self.seen.retain(|(s, _)| s != old);
        for (s, _) in self.seen.iter_mut() {
            if let Some(rest) = s.strip_prefix(old) {
                *s = format!("{new}{rest}");
            }
        }
        self.seen.push((new, TIMES));
    }

    /// 已經改掉或送出的地方不用再記，重打時才會從頭提示。文字太長時看不到開頭，無法判斷。
    pub fn prune(&mut self, text: &str, erasing: bool) {
        if is_whole(text) {
            // 在後面的地方：正在刪就不算了，否則可能只是游標在前面
            let after = |s: &str| !erasing && !text.is_empty() && s.starts_with(text);
            self.seen.retain(|(s, _)| after(s) || text.starts_with(s.as_str()) && !(erasing && s == text));
        }
    }

    pub fn dismiss(&mut self, wrong: String) {
        self.dismissed.insert(wrong);
    }

    /// 換了輸入位置。關掉的詞仍然記得
    pub fn forget_places(&mut self) {
        self.seen.clear();
    }
}
