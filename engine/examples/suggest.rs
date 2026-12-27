//! 開發用：用真正的按鍵狀態機估算自動完成省多少按鍵。
//! 用法：suggest [--learn] <trad.ushiamy> <文章.txt>…
//! （--learn：依序學習每一篇，用來猜後面的；假設每次猜對都按 Tab，所以是上限）
use std::time::{Duration, Instant};
use std::rc::Rc;
use ushiamy_engine::learn::{Book, Learned, Learner};
use ushiamy_engine::{Key, PAGE, Session, Table};

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let learn = args.iter().position(|a| a == "--learn").map(|i| args.remove(i)).is_some();
    let (mut book, mut learner, mut learned) = (Book::default(), Learner::default(), Rc::new(Learned::default()));
    let table = Table::from_bytes(&std::fs::read(&args[1]).unwrap()).unwrap();
    let (mut chars, mut plain, mut used, mut shown, mut hit, mut odd) = (0, 0, 0, 0, 0, 0);
    let (mut presses, mut time, mut worst) = (0, Duration::ZERO, Duration::ZERO);
    for path in &args[2..] {
        let text = std::fs::read_to_string(path).unwrap();
        for run in text.split(|c| !matches!(c, '\u{3400}'..='\u{9fff}')).filter(|r| !r.is_empty()) {
            let mut s = Session::default();
            s.suggest = true;
            s.learned = learned.clone();
            let mut rest = run;
            chars += run.chars().count();
            plain += run.chars().map(|c| table.shortest_code(&c.to_string()).map_or(6, |k| k.len() + 1)).sum::<usize>();
            while let Some(c) = rest.chars().next() {
                let Some(code) = table.shortest_code(&c.to_string()) else {
                    s.forget();
                    used += 6;
                    rest = &rest[c.len_utf8()..];
                    continue;
                };
                let mut last = None;
                let mut taken = None;
                for k in code.chars() {
                    let begin = Instant::now();
                    s.press(&table, Key::Char(k));
                    let took = begin.elapsed();
                    (presses, time, worst) = (presses + 1, time + took, worst.max(took));
                    used += 1;
                    let now = s.suggestion().map(String::from);
                    if now.is_some() && now != last {
                        shown += 1;
                    }
                    if let Some(word) = now.clone().filter(|w| rest.starts_with(w.as_str())) {
                        hit += 1;
                        s.press(&table, Key::Tab);
                        taken = Some(word.len());
                        break;
                    }
                    last = now;
                }
                used += 1;
                rest = &rest[taken.unwrap_or_else(|| {
                    let n = table.exact(&code).iter().position(|t| t.chars().eq([c])).unwrap_or(0);
                    let key = if n == 0 { Key::Space } else { Key::Char((b'0' + (n % PAGE) as u8) as char) };
                    if s.press(&table, key).commit.as_deref() != Some(c.to_string().as_str()) {
                        odd += 1;
                        s.reset();
                    }
                    c.len_utf8()
                })..];
            }
        }
        if learn {
            learner.push(&text);
            book.merge(&mut learner, 20_000);
            learned = Rc::new(book.learned(""));
        }
    }
    if learn {
        let words: Vec<String> = learned.words().iter().take(40).map(|(w, n)| format!("{w}{n}")).collect();
        println!("學到 {} 個詞：{}", learned.words().len(), words.join(" "));
    }
    println!(
        "{chars} 字，每百字出現 {:.1} 次，命中 {:.0}%，省 {:.1}% 按鍵；每鍵平均 {:?}、最久 {worst:?}；{odd} 字未照預期送出",
        100.0 * shown as f64 / chars as f64,
        100.0 * hit as f64 / shown.max(1) as f64,
        100.0 * (plain - used) as f64 / plain as f64,
        time / presses.max(1) as u32,
    );
}
