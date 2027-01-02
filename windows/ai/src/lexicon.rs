//! 提出候選：字庫的錯詞、易混字、同音字（不分聲調）、蝦米拼錯的字，再依詞頻排序。只負責提出，要不要改由模型判斷。

use std::collections::{HashMap, HashSet};
use ushiamy_engine::{Table, slip};

/// 字庫以外，依詞頻取幾個候選
const EXTRA: usize = 12;
/// 同一個位置最多幾個
const EACH: usize = 2;
/// 蝦米拼錯的名額另外算，才不會擠掉易混字與同音字
const EXTRA_SLIPS: usize = 4;
/// 詞庫裡出現次數比這少的字不當候選
const RARE: u32 = 5;
const LONGEST: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// 第幾個字開始
    pub at: usize,
    pub old: String,
    pub new: String,
    /// 來自字庫的錯詞
    pub known: bool,
    /// 來自蝦米拼錯
    pub slip: bool,
}

type Links = HashMap<char, HashSet<char>>;

pub struct Lexicon {
    words: HashMap<&'static str, Vec<&'static str>>,
    groups: Links,
    same: Links,
    sounds: Links,
    /// 打出來的字 → 原本可能要打的字
    slips: Links,
    count: HashMap<&'static str, u32>,
    total: f64,
}

fn is_han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

/// 文字與每個字的位元組位置，取子字串時不必配置記憶體
struct Text {
    text: String,
    at: Vec<usize>,
}

impl Text {
    fn new(chars: impl Iterator<Item = char>) -> Self {
        let text: String = chars.collect();
        let at = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        Text { text, at }
    }
    fn len(&self) -> usize {
        self.at.len() - 1
    }
    fn get(&self, i: usize, j: usize) -> &str {
        &self.text[self.at[i]..self.at[j]]
    }
}

impl Lexicon {
    /// `phonetics` 與 `table`：匯入的讀音資料與字根表；沒有時就少了同音字與拼錯的字。
    pub fn new(phonetics: Option<&str>, table: &Table) -> Self {
        let mut count = HashMap::new();
        for line in include_str!("../../../engine/data/phrase.occ").lines() {
            let mut parts = line.split_whitespace();
            if let (Some(word), Some(Ok(n))) = (parts.next(), parts.next().map(str::parse)) {
                count.insert(word, n);
            }
        }
        let total = count.values().map(|&n: &u32| f64::from(n)).sum();
        let mut out = Lexicon {
            words: HashMap::new(),
            groups: Links::new(),
            same: Links::new(),
            sounds: Links::new(),
            slips: slip::intended(table),
            count,
            total,
        };
        for line in include_str!("../../../engine/data/typos.txt").lines().map(str::trim) {
            if let Some(chars) = line.strip_prefix('=') {
                link(&mut out.groups, &chars.chars().collect());
            } else if let Some(chars) = line.strip_prefix('~') {
                link(&mut out.same, &chars.chars().collect());
            } else if let Some((wrong, right)) = line.split_once(' ').filter(|_| !line.starts_with('#')) {
                out.words.entry(wrong).or_default().push(right);
            }
        }
        let mut sets: HashMap<&str, HashSet<char>> = HashMap::new();
        for line in phonetics.unwrap_or_default().lines() {
            let (keys, chars) = line.split_once(' ').unwrap_or((line, ""));
            sets.entry(keys.trim_end_matches(['6', '3', '4', '7'])).or_default().extend(chars.trim().chars());
        }
        for chars in sets.values() {
            let common = out.common(chars.iter().copied());
            link(&mut out.sounds, &common);
        }
        // 聲旁相同、部首不同的形近字，例如「侮悔」「緞鍛」
        for line in include_str!("../data/shapes.txt").lines().filter(|l| !l.starts_with('#')) {
            let common = out.common(line.chars());
            link(&mut out.groups, &common);
        }
        let mut slips = std::mem::take(&mut out.slips);
        slips.values_mut().for_each(|meant| *meant = out.common(meant.iter().copied()));
        out.slips = slips;
        out
    }

    fn common(&self, chars: impl Iterator<Item = char>) -> HashSet<char> {
        chars.filter(|&c| is_han(c) && self.count_char(c) >= RARE).collect()
    }

    pub fn count_char(&self, c: char) -> u32 {
        self.count(c.encode_utf8(&mut [0; 4]))
    }

    pub fn count(&self, word: &str) -> u32 {
        self.count.get(word).copied().unwrap_or(0)
    }

    pub fn is_group(&self, a: char, b: char) -> bool {
        self.groups.get(&a).is_some_and(|g| g.contains(&b))
    }

    /// 最佳斷詞的 log 機率
    fn score(&self, chars: impl Iterator<Item = char>) -> f64 {
        let text = Text::new(chars);
        let mut best = vec![f64::NEG_INFINITY; text.len() + 1];
        best[0] = 0.0;
        for j in 1..=text.len() {
            for i in j.saturating_sub(LONGEST)..j {
                let p = match self.count.get(text.get(i, j)) {
                    Some(&n) => ((f64::from(n) + 0.5) / self.total).ln(),
                    None if j - i > 1 => continue,
                    None => -16.0,
                };
                best[j] = best[j].max(best[i] + p);
            }
        }
        best[text.len()]
    }

    /// 只看詞頻，改了之後好多少
    pub fn change(&self, text: &[char], at: usize, old: usize, new: &str) -> f64 {
        let (lo, hi) = (at.saturating_sub(6), (at + old + 6).min(text.len()));
        let (before, after) = (&text[lo..at], &text[at + old..hi]);
        self.score(before.iter().copied().chain(new.chars()).chain(after.iter().copied()))
            - self.score(text[lo..hi].iter().copied())
    }

    pub fn candidates(&self, chars: &[char]) -> Vec<Edit> {
        let text = Text::new(chars.iter().copied());
        let mut out: Vec<Edit> = vec![];
        for i in 0..chars.len() {
            for n in 2..=LONGEST.min(chars.len() - i) {
                let wrong = &chars[i..i + n];
                for right in self.words.get(text.get(i, i + n)).into_iter().flatten() {
                    let right: Vec<char> = right.chars().collect();
                    let same = wrong.iter().zip(&right).take_while(|(a, b)| a == b).count();
                    let tail = wrong.iter().rev().zip(right.iter().rev()).take_while(|(a, b)| a == b).count();
                    let part = |c: &[char]| c[same..n - tail].iter().collect();
                    let edit = Edit { at: i + same, old: part(wrong), new: part(&right), known: true, slip: false };
                    if !out.contains(&edit) {
                        out.push(edit);
                    }
                }
            }
        }
        let none = HashSet::new();
        let (mut ranked, mut slips) = (vec![], vec![]);
        for (i, &c) in chars.iter().enumerate().filter(|&(_, &c)| is_han(c)) {
            let links = |table: &'_ Links| table.get(&c).unwrap_or(&none).clone();
            let same = links(&self.same);
            let alike = &links(&self.groups) | &links(&self.sounds);
            let best = |chosen: HashSet<char>| {
                let mut here: Vec<(f64, usize, char, char)> = chosen
                    .into_iter()
                    .filter(|x| !same.contains(x))
                    .filter(|x| !out.iter().any(|e| e.at == i && e.new.chars().eq([*x])))
                    .map(|x| (self.change(chars, i, 1, x.encode_utf8(&mut [0; 4])), i, c, x))
                    .collect();
                here.sort_by(descending);
                here.truncate(EACH);
                here
            };
            slips.extend(best(&links(&self.slips) - &alike));
            ranked.extend(best(alike));
        }
        for (mut list, most, slip) in [(ranked, EXTRA, false), (slips, EXTRA_SLIPS, true)] {
            list.sort_by(descending);
            out.extend(list.into_iter().take(most).map(|(_, at, old, new)| Edit {
                at,
                old: old.into(),
                new: new.into(),
                known: false,
                slip,
            }));
        }
        out
    }

    /// 把修改擴大成整個詞，提示才看得懂：「在」→「再」變成「在次」→「再次」。回傳 (開始, 結束)。
    pub fn widen(&self, chars: &[char], edit: &Edit) -> (usize, usize) {
        let end = edit.at + edit.old.chars().count();
        let new: Vec<char> = chars[..edit.at].iter().copied().chain(edit.new.chars()).chain(chars[end..].iter().copied()).collect();
        let text = Text::new(new.into_iter());
        (2..=LONGEST)
            .rev()
            .flat_map(|n| (end.saturating_sub(n)..=edit.at).map(move |i| (i, i + n)))
            .filter(|&(i, j)| j >= end && j <= chars.len() && self.count(text.get(i, j)) > 0)
            .max_by_key(|&(i, j)| (j - i, self.count(text.get(i, j))))
            .unwrap_or((edit.at, end))
    }
}

fn descending(a: &(f64, usize, char, char), b: &(f64, usize, char, char)) -> std::cmp::Ordering {
    b.0.total_cmp(&a.0).then_with(|| (b.1, b.2, b.3).cmp(&(a.1, a.2, a.3)))
}

/// 同一組的字互相連結
fn link(table: &mut Links, chars: &HashSet<char>) {
    for &c in chars {
        table.entry(c).or_default().extend(chars.iter().filter(|&&x| x != c));
    }
}
