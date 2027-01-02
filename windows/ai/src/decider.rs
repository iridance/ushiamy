//! 估計每個修改「改對」的機率（邏輯迴歸），寧可少改。特徵與 proofread/decide.py 相同。

use crate::lexicon::{Edit, Lexicon};

/// 估計的機率高於這個才提示
const SURE: f64 = 0.7;
/// 蝦米拼錯的候選多半和原字毫無關聯，要更有把握
const SURE_SLIP: f64 = 0.8;
const FEATURES: usize = 9;

// 以分段評分的 133 組作文句子學得（L2 = 3）；門檻與權重是一組的，要一起換
const MEAN: [f64; FEATURES] = [-2.97999, -4.18397, -6.01662, 2.00257, 0.01114, 0.38833, 8.77944, 10.12598, 12.0069];
const STD: [f64; FEATURES] = [7.18872, 6.88096, 7.65204, 2.76138, 0.10496, 0.48737, 1.8919, 1.56026, 5.02381];
const BIAS: f64 = -4.58393;
const WEIGHT: [f64; FEATURES] = [0.70376, 0.86444, 0.36241, 0.77892, 0.18881, 0.29225, 0.46749, -0.75195, -0.19183];

/// `scored` 是 (整句 log 機率增加多少, 修改)。回傳有把握、彼此不相鄰的修改，依位置排序。
pub fn choose(lexicon: &Lexicon, text: &[char], scored: &[(f64, Edit)]) -> Vec<Edit> {
    let len = |e: &Edit| e.old.chars().count();
    let mut sure: Vec<(f64, &Edit)> = scored
        .iter()
        .enumerate()
        .map(|(n, (gain, e))| {
            // 沒有其他候選時，和「不改」比。權重學的時候沒有拼錯的候選，所以其他候選不和它們比
            let best = |here: bool| {
                scored
                    .iter()
                    .enumerate()
                    .filter(|&(m, (_, o))| m != n && (e.slip || !o.slip) && (!here || o.at <= e.at && e.at < o.at + len(o)))
                    .map(|(_, (g, _))| *g)
                    .fold(0.0, f64::max)
            };
            let one = |s: &str| {
                let mut c = s.chars();
                c.next().filter(|_| c.next().is_none())
            };
            let x = [
                *gain,
                gain - best(true),
                gain - best(false),
                lexicon.change(text, e.at, len(e), &e.new),
                f64::from(e.known),
                f64::from(one(&e.old).zip(one(&e.new)).is_some_and(|(a, b)| lexicon.is_group(a, b))),
                f64::from(lexicon.count(&e.old)).ln_1p(),
                f64::from(lexicon.count(&e.new)).ln_1p(),
                text.len() as f64,
            ];
            let z: f64 = (0..FEATURES).map(|i| (x[i] - MEAN[i]) / STD[i] * WEIGHT[i]).sum();
            (1.0 / (1.0 + (-(z + BIAS)).exp()), e)
        })
        .filter(|(p, e)| *p > if e.slip { SURE_SLIP } else { SURE })
        .collect();
    sure.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Edit> = vec![];
    for (_, e) in sure {
        if out.iter().all(|o| e.at + len(e) < o.at || o.at + len(o) < e.at) {
            out.push(e.clone());
        }
    }
    out.sort_by_key(|e| e.at);
    out
}
