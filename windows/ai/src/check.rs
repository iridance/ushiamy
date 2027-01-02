//! 分段檢查一小段文字。

use crate::decider::choose;
use crate::lexicon::{Edit, Lexicon};
use crate::model::{Error, Model};
use std::fmt::Write;
use std::path::Path;
use std::time::Instant;
use ushiamy_engine::typo::{LOOK_BACK, is_boundary};
use ushiamy_engine::{Lang, PHONETICS_FILE, Table};

/// 用匯入的字根表與讀音資料建立候選；沒有時只用字庫與形近字
fn lexicon() -> Lexicon {
    let dir = std::env::var_os("ProgramFiles").map(|base| Path::new(&base).join("Ushiamy").join("tables"));
    let phonetics = dir.as_ref().and_then(|d| std::fs::read_to_string(d.join(PHONETICS_FILE)).ok());
    Lexicon::new(phonetics.as_deref(), &dir.map(|d| Table::load(&d, Lang::Traditional)).unwrap_or_default())
}

/// 以標點或空白為界切開，標點跟著前一段
fn split(text: &str) -> Vec<Vec<char>> {
    let mut out: Vec<Vec<char>> = vec![];
    let mut ended = true;
    for c in text.chars() {
        let boundary = is_boundary(c);
        if ended && !boundary {
            out.push(vec![]);
        }
        if out.is_empty() {
            out.push(vec![]);
        }
        ended = boundary;
        out.last_mut().unwrap().push(c);
    }
    out
}

/// 記住最近幾段的結果：打完一段就先算，停頓時直接回覆。只留在記憶體裡。
const REMEMBER: usize = 64;

pub struct Checker {
    lexicon: Lexicon,
    model: Model,
    done: Vec<(String, Vec<Edit>)>,
}

fn units(chars: &[char]) -> usize {
    chars.iter().map(|c| c.len_utf16()).sum()
}

impl Checker {
    pub fn load(dir: &Path) -> Result<Self, Error> {
        Ok(Checker { lexicon: lexicon(), model: Model::load(dir)?, done: vec![] })
    }

    /// 處理一個要求，格式見 `ushiamy_shared::ai_pipe`。
    pub fn answer(&mut self, request: &str) -> Result<String, Error> {
        let (fresh, text) = request.split_once('\n').ok_or("格式不對")?;
        let fresh: usize = fresh.parse()?;
        let mut segments = split(text);
        // 取到的文字可能從一段的中間開始
        if text.encode_utf16().count() >= LOOK_BACK && segments.len() > 1 {
            segments.remove(0);
        }
        // 從最後一段往前，到涵蓋剛打的字為止
        let (mut first, mut covered) = (segments.len(), 0);
        while first > 0 && (first == segments.len() || covered < fresh) {
            first -= 1;
            covered += units(&segments[first]);
        }
        let mut out = String::new();
        for i in first..segments.len() {
            let after: usize = segments[i..].iter().map(|s| units(s)).sum();
            for e in self.check(&segments[context(&segments, i)..=i])? {
                let segment = &segments[i];
                let (from, to) = self.lexicon.widen(segment, &e);
                let end = e.at + e.old.chars().count();
                let part = |c: &[char]| c.iter().collect::<String>();
                let (old, new) = (part(&segment[from..to]), [part(&segment[from..e.at]), e.new, part(&segment[end..to])].concat());
                writeln!(out, "{}\t{old}\t{new}", after - units(&segment[..from]))?;
            }
        }
        Ok(out)
    }

    fn check(&mut self, segments: &[Vec<char>]) -> Result<Vec<Edit>, Error> {
        let Some(last) = segments.last() else { return Ok(vec![]) };
        // 用控制字元隔開，前文相同、分段也相同才算同一個
        let key: String = segments.iter().flat_map(|s| s.iter().copied().chain(['\u{1}'])).collect();
        if let Some((_, edits)) = self.done.iter().find(|(k, _)| *k == key) {
            return Ok(edits.clone());
        }
        let scored = self.model.judge(&self.lexicon, segments)?;
        let edits = choose(&self.lexicon, last, &scored);
        if self.done.len() >= REMEMBER {
            self.done.remove(0);
        }
        self.done.push((key, edits.clone()));
        Ok(edits)
    }
}

/// 第 `i` 段要參考的前文從哪一段開始：這一句與前一句。固定從句首開始，算過的前文才能沿用。
fn context(segments: &[Vec<char>], i: usize) -> usize {
    let ends = |s: &Vec<char>| s.iter().any(|c| "。！？!?\n\r".contains(*c));
    (0..i).rev().filter(|&k| ends(&segments[k])).nth(1).map_or(0, |k| k + 1)
}

/// 開發用：替每行「錯句 TAB 正句」分段評分，寫成 JSON，和 Python 版的結果比較。
pub fn score(dir: &Path, input: &str, output: &str, seconds: u64) -> Result<(), Error> {
    let lexicon = lexicon();
    let begin = Instant::now();
    let mut model = Model::load(dir)?;
    let loaded = begin.elapsed();
    let (mut out, mut times) = (String::new(), vec![]);
    let begin = Instant::now();
    for line in std::fs::read_to_string(input)?.lines() {
        let Some((wrong, right)) = line.split_once('\t').filter(|_| begin.elapsed().as_secs() < seconds) else { break };
        write!(out, "{{\"wrong\":{wrong:?},\"right\":{right:?}")?;
        for (name, text) in [("wrong", wrong), ("right", right)] {
            let segments = split(text);
            write!(out, ",\"{name}_seg\":[")?;
            for i in 0..segments.len() {
                let start = Instant::now();
                let scored = model.judge(&lexicon, &segments[..=i])?;
                let sure = choose(&lexicon, &segments[i], &scored);
                times.push(start.elapsed().as_millis());
                let list = |v: Vec<String>| v.join(",");
                let edit = |e: &Edit| format!("[{},{:?},{:?},{:?}]", e.at, e.old, e.new, if e.known { "word" } else { "char" });
                write!(
                    out,
                    "{}[{:?},[{}],[{}]]",
                    if i > 0 { "," } else { "" },
                    segments[i].iter().collect::<String>(),
                    list(scored.iter().map(|(g, e)| format!("[{g},{}]", edit(e))).collect()),
                    list(sure.iter().map(edit).collect()),
                )?;
            }
            out += "]";
        }
        out += "}\n";
    }
    std::fs::write(output, out)?;
    times.sort_unstable();
    let at = |f: f64| times[(times.len() as f64 * f) as usize];
    std::fs::write(format!("{output}.txt"), format!("載入 {loaded:?}，{} 段，中位 {} 90% {} 最慢 {} ms\n", times.len(), at(0.5), at(0.9), times[times.len() - 1]))?;
    Ok(())
}
