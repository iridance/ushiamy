//! 背景學習：從送出的漢字累計常用詞，給自動完成使用。只處理資料，要不要記錄由各平台決定。
//!
//! 看過的次數還沒到門檻時，只在 `counts.bin` 累計雜湊後的次數，不留下文字；
//! 達到門檻才以文字寫進 `learned.txt`。太久沒再出現的都會忘掉。

use crate::suggest;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Read};
use std::ops::Bound;
use std::path::Path;

/// 只記 2–6 個字的片段
const LEN: std::ops::RangeInclusive<usize> = 2..=6;
/// 出現這麼多次才記下文字
const PROMOTE: u32 = 3;
/// 建議時要有的把握
const CONFIDENCE: f64 = 0.6;
/// 連續輸入超過這個長度就先結算，避免一直佔著記憶體
const RUN: usize = 40;
/// 文字最多留這麼多筆；超過時先忘掉次數少、又久沒出現的
const LIMIT: usize = 20_000;
/// 這麼多天沒再出現就忘掉
const KEEP_DAYS: u32 = 90;

const COUNTS: &str = "counts.bin";
pub const LEARNED: &str = "learned.txt";
/// 使用者不想要的詞，每行一個
pub const EXCLUDE: &str = "exclude.txt";

/// 很少當詞首、詞尾的字；內建詞庫裡有的詞不受此限
const NOT_FIRST: &str = "的了是在和與及或也都就還又很把被對從到讓而但並著過嗎呢吧啊們之所以要會能可再才只";
const NOT_LAST: &str = "的了是在和與及或也都就還又很把被對從讓而但並著嗎呢吧啊之以要會能可再才只不我你他她它這那";

pub fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}')
}

/// 收集這個程式裡送出的字，等 `Book::merge` 併入檔案。
#[derive(Default)]
pub struct Learner {
    /// 還沒中斷的連續漢字
    run: String,
    grams: HashMap<String, u32>,
}

impl Learner {
    pub fn push(&mut self, text: &str) {
        for c in text.chars() {
            if !is_han(c) {
                self.cut();
                continue;
            }
            self.run.push(c);
            if self.run.chars().count() >= RUN {
                self.cut();
            }
        }
    }

    /// 使用者刪掉前一個字
    pub fn backspace(&mut self) {
        self.run.pop();
    }

    /// 後面的字和前面無關了：結算目前這一段。
    pub fn cut(&mut self) {
        let run: Vec<char> = std::mem::take(&mut self.run).chars().collect();
        for n in LEN {
            for gram in run.windows(n) {
                *self.grams.entry(gram.iter().collect()).or_default() += 1;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.run.is_empty() && self.grams.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Learner::default();
    }
}

/// 未達門檻的次數。每格 1 byte：高 4 bit 是第幾週（只留餘數），低 4 bit 是次數。
/// 不同片段會落在同一格，所以無法由檔案反推出原文，只是偶爾多算。
struct Counts {
    /// 每次建立都不同；清除後就換新，其他程式才知道手上的資料要丟掉
    salt: u64,
    slots: Vec<u8>,
}

const SLOTS: usize = 1 << 20;

impl Counts {
    fn new() -> Self {
        Counts { salt: RandomState::new().hash_one(SLOTS), slots: vec![0; SLOTS] }
    }

    fn read(dir: &Path) -> Option<Self> {
        let data = fs::read(dir.join(COUNTS)).ok().filter(|d| d.len() == SLOTS + 8)?;
        let (salt, slots) = data.split_first_chunk::<8>()?;
        Some(Counts { salt: u64::from_le_bytes(*salt), slots: slots.to_vec() })
    }

    /// 兩個格子取較小的，降低碰撞的影響
    fn slots_of(&self, gram: &str) -> [usize; 2] {
        // 演算法要固定，不同版本才讀得懂彼此的檔案，所以不用標準函式庫的雜湊
        let mut h = self.salt ^ 0xcbf2_9ce4_8422_2325;
        for b in gram.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^= h >> 31;
        [h as usize % SLOTS, (h >> 32) as usize % SLOTS]
    }

    /// 加上 `n` 次並回傳累計；兩週內沒再出現的重新起算。
    fn add(&mut self, gram: &str, n: u32, week: u8) -> u32 {
        let counts = self.slots_of(gram).map(|i| {
            let slot = self.slots[i];
            let old = if (week.wrapping_sub(slot >> 4) & 15) < 2 { u32::from(slot & 15) } else { 0 };
            let new = (old + n).min(15);
            self.slots[i] = (week & 15) << 4 | new as u8;
            new
        });
        counts[0].min(counts[1])
    }
}

/// 檔案裡累計的結果
pub struct Book {
    counts: Counts,
    /// 片段 → (次數, 最後出現的日子)
    grams: BTreeMap<String, (u32, u32)>,
}

impl Default for Book {
    fn default() -> Self {
        Book { counts: Counts::new(), grams: BTreeMap::new() }
    }
}

fn read_grams(dir: &Path) -> BTreeMap<String, (u32, u32)> {
    let text = fs::read_to_string(dir.join(LEARNED)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let gram = parts.next().filter(|g| LEN.contains(&g.chars().count()) && g.chars().all(is_han))?;
            Some((gram.to_string(), (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)))
        })
        .collect()
}

/// 先寫暫存檔再改名，其他程式不會讀到一半。
fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

/// 同一時間只讓一個程式改檔案；程式異常結束時系統會自動放開。
fn lock(dir: &Path) -> io::Result<File> {
    let file = File::create(dir.join("lock"))?;
    file.try_lock()?;
    Ok(file)
}

impl Book {
    /// `day`：1970 年起的天數
    pub fn merge(&mut self, learner: &mut Learner, day: u32) {
        learner.cut();
        for (gram, n) in std::mem::take(&mut learner.grams) {
            if let Some(entry) = self.grams.get_mut(&gram) {
                *entry = (entry.0.saturating_add(n), day);
            } else {
                let total = self.counts.add(&gram, n, (day / 7) as u8);
                if total >= PROMOTE {
                    self.grams.insert(gram, (total, day));
                }
            }
        }
        self.grams.retain(|_, (_, last)| *last + KEEP_DAYS >= day);
        if self.grams.len() > LIMIT {
            let mut order: Vec<_> = self.grams.iter().map(|(g, &(n, last))| (n, last, g.clone())).collect();
            order.sort_unstable();
            for (_, _, gram) in &order[..order.len() - LIMIT] {
                self.grams.remove(gram);
            }
        }
    }

    /// 把 `learner` 併入 `dir` 的檔案。`known` 是先前載入時的識別值：
    /// 不一樣就代表使用者已經清除，還沒寫入的也要丟掉。別的程式正在寫時回傳錯誤，之後再試。
    pub fn update(dir: &Path, learner: &mut Learner, known: Option<u64>, day: u32) -> io::Result<()> {
        if known.is_none() {
            fs::create_dir_all(dir)?;
        }
        let _lock = lock(dir)?;
        let counts = Counts::read(dir);
        if known.is_some() && known != counts.as_ref().map(|c| c.salt) {
            learner.clear();
            return Ok(());
        }
        let grams = if counts.is_some() { read_grams(dir) } else { BTreeMap::new() };
        let mut book = Book { counts: counts.unwrap_or_else(Counts::new), grams };
        book.merge(learner, day);
        let text: String = book.grams.iter().map(|(g, (n, last))| format!("{g}\t{n}\t{last}\n")).collect();
        replace(&dir.join(LEARNED), text.as_bytes())?;
        replace(&dir.join(COUNTS), &[&book.counts.salt.to_le_bytes()[..], &book.counts.slots].concat())
    }

    pub fn learned(&self, exclude: &str) -> Learned {
        Learned::new(self.grams.iter().map(|(g, &(n, _))| (g.clone(), n)).collect(), exclude, Some(self.counts.salt))
    }
}

/// 清除學到的一切，只留下使用者自己寫的排除清單。
pub fn forget(dir: &Path) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    // 等正在寫入的程式寫完，否則它會把舊資料寫回來
    let file = File::create(dir.join("lock"))?;
    file.lock()?;
    for name in [COUNTS, LEARNED] {
        match fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// 整理後可以拿來建議的詞
#[derive(Debug, Default)]
pub struct Learned {
    grams: BTreeMap<String, u32>,
    words: HashSet<String>,
    /// 載入時的識別值，見 `Book::update`
    pub id: Option<u64>,
}

impl Learned {
    pub fn load(dir: &Path) -> Self {
        let id = File::open(dir.join(COUNTS)).ok().and_then(|mut f| {
            let mut salt = [0; 8];
            f.read_exact(&mut salt).ok()?;
            Some(u64::from_le_bytes(salt))
        });
        let grams = read_grams(dir).into_iter().map(|(g, (n, _))| (g, n)).collect();
        Learned::new(grams, &fs::read_to_string(dir.join(EXCLUDE)).unwrap_or_default(), id)
    }

    fn new(grams: BTreeMap<String, u32>, exclude: &str, id: Option<u64>) -> Self {
        let edges = |g: &str| {
            !g.starts_with(|c| NOT_FIRST.contains(c)) && !g.ends_with(|c| NOT_LAST.contains(c))
        };
        // 幾乎總是出現在某個更長的詞裡，本身就只是片段，例如「庫存數」之於「庫存數量」
        let mut partial: HashSet<&str> = HashSet::new();
        for (gram, &n) in grams.iter().filter(|(g, _)| edges(g)) {
            let (first, last) = (gram.chars().next().unwrap(), gram.chars().last().unwrap());
            for part in [&gram[first.len_utf8()..], &gram[..gram.len() - last.len_utf8()]] {
                if grams.get(part).is_some_and(|&m| f64::from(n) >= 0.8 * f64::from(m)) {
                    partial.insert(part);
                }
            }
        }
        let exclude: HashSet<&str> = exclude.trim_start_matches('\u{feff}').lines().map(str::trim).collect();
        let words = grams
            .keys()
            .filter(|g| !exclude.contains(g.as_str()))
            .filter(|g| suggest::is_word(g) || edges(g) && !partial.contains(g.as_str()))
            .cloned()
            .collect();
        Learned { grams, words, id }
    }

    /// 給使用者看的清單，常用的在前
    pub fn words(&self) -> Vec<(&str, u32)> {
        let mut out: Vec<_> = self.words.iter().map(|w| (w.as_str(), self.grams[w])).collect();
        out.sort_by_key(|&(w, n)| (std::cmp::Reverse(n), w));
        out
    }

    /// `next`：下一個字可能是哪些。回傳從下一個字開始的建議。
    pub(crate) fn complete(&self, recent: &str, next: &HashSet<u16>) -> Option<String> {
        if self.words.is_empty() {
            return None;
        }
        let starts: Vec<usize> = recent.char_indices().map(|(i, _)| i).collect();
        starts.iter().find_map(|&at| {
            let before = &recent[at..];
            let mut total = 0;
            let mut found: Vec<(&str, u32)> = vec![];
            let from = (Bound::Excluded(before), Bound::Unbounded);
            for (gram, &n) in self.grams.range::<str, _>(from).take_while(|(g, _)| g.starts_with(before)) {
                let rest = &gram[before.len()..];
                let mut chars = rest.chars();
                if !chars.next().is_some_and(|c| next.contains(&(c as u16))) {
                    continue;
                }
                if chars.next().is_none() {
                    total += n;
                }
                found.push((rest, n));
            }
            found
                .into_iter()
                .filter(|&(_, n)| f64::from(n) / f64::from(total + 1) >= CONFIDENCE)
                // 補完的地方要剛好是某個詞的結尾，不可停在詞中間
                .filter(|(rest, _)| {
                    starts.iter().any(|&s| s >= at && self.words.contains(&format!("{}{rest}", &recent[s..])))
                })
                .max_by_key(|&(rest, n)| (rest.len(), n))
                .map(|(rest, _)| rest.to_string())
        })
    }
}
