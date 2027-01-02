//! 開發用：列出錯字修正會在文字裡標出什麼。用法：typos <文字檔>…
use ushiamy_engine::typo;

fn main() {
    let (mut chars, mut count) = (0, 0);
    for path in std::env::args().skip(1) {
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            chars += line.chars().count();
            let mut rest = line;
            while !rest.is_empty() {
                let end = rest.find(typo::is_boundary).map_or(rest.len(), |i| i + rest[i..].chars().next().unwrap().len_utf8());
                let segment = &rest[..end];
                rest = &rest[end..];
                if let Some(t) = typo::find(segment, 0, |_| false) {
                    count += 1;
                    println!("{} → {}\t{segment}", t.wrong, t.right);
                }
            }
        }
    }
    println!("{chars} 字，{count} 處");
}
