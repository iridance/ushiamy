//! 蝦米拼錯：少打、多打、順序對調、按到隔壁鍵，或同字碼選錯字時，原本可能要打哪個字。

use crate::Table;
use std::collections::{HashMap, HashSet};

const ROWS: [&str; 3] = ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,./"];

/// 鍵盤上左右與上下相鄰的鍵
fn neighbors() -> HashMap<char, Vec<char>> {
    let rows = ROWS.map(|r| r.chars().collect::<Vec<_>>());
    let mut out: HashMap<char, Vec<char>> = HashMap::new();
    let mut join = |a: char, b: char| {
        out.entry(a).or_default().push(b);
        out.entry(b).or_default().push(a);
    };
    for (r, row) in rows.iter().enumerate() {
        for (i, &c) in row.iter().enumerate() {
            if let Some(&next) = row.get(i + 1) {
                join(c, next);
            }
            // 每一排往右錯開半個鍵
            if let Some(below) = rows.get(r + 1) {
                for &b in [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|j| below.get(j)) {
                    join(c, b);
                }
            }
        }
    }
    out
}

/// 打出來的字 → 原本可能要打的字。
pub fn intended(table: &Table) -> HashMap<char, HashSet<char>> {
    let near = neighbors();
    let mut codes: HashMap<String, Vec<char>> = HashMap::new();
    for (code, c) in table.chars() {
        codes.entry(code).or_default().push(c);
    }
    let mut out: HashMap<char, HashSet<char>> = HashMap::new();
    let mut link = |typed: &[char], meant: &[char]| {
        for &c in typed {
            out.entry(c).or_default().extend(meant.iter().filter(|&&m| m != c));
        }
    };
    for (code, chars) in &codes {
        link(chars, chars);
        let keys: Vec<char> = code.chars().collect();
        for i in 0..keys.len() {
            let mut fewer = keys.clone();
            fewer.remove(i);
            // 少打與多打互為反向
            if let Some(others) = codes.get(&fewer.iter().collect::<String>()) {
                link(others, chars);
                link(chars, others);
            }
            let mut wrong = vec![];
            if i + 1 < keys.len() {
                let mut swapped = keys.clone();
                swapped.swap(i, i + 1);
                wrong.push(swapped);
            }
            for &k in near.get(&keys[i]).into_iter().flatten() {
                let mut moved = keys.clone();
                moved[i] = k;
                wrong.push(moved);
            }
            for typed in wrong {
                if let Some(others) = codes.get(&typed.into_iter().collect::<String>()) {
                    link(others, chars);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Builder;

    #[test]
    fn finds_what_was_meant() {
        let mut b = Builder::default();
        // 自編字碼，不是官方字根
        for (code, text) in [("abc", "甲"), ("ab", "乙"), ("acb", "丙"), ("abv", "丁"), ("abc", "戊"), ("xyz", "己"), ("abc", "詞組")] {
            b.add(code, text);
        }
        let all = intended(&Table::from_bytes(&b.build()).unwrap());
        let of = |c: char| {
            let mut v: Vec<char> = all.get(&c).into_iter().flatten().copied().collect();
            v.sort();
            v
        };
        let sorted = |s: &str| {
            let mut v: Vec<char> = s.chars().collect();
            v.sort();
            v
        };
        // 同碼、多打、對調、隔壁鍵（c 與 v）
        assert_eq!(of('甲'), sorted("戊乙丙丁"));
        // 少打：ab 可能是 abc、acb、abv
        assert_eq!(of('乙'), sorted("甲戊丙丁"));
        assert_eq!(of('己'), sorted(""));
    }

    #[test]
    fn keyboard() {
        let near = neighbors();
        let of = |c| {
            let mut v = near[&c].clone();
            v.sort();
            v.into_iter().collect::<String>()
        };
        assert_eq!(of('g'), "bfhtvy");
        assert_eq!(of('q'), "aw");
    }
}
