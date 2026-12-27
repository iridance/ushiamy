use std::path::PathBuf;
use ushiamy_engine::learn::{Book, EXCLUDE, LEARNED, Learned, Learner, forget};

const DAY: u32 = 20_000;

/// 測試結束時刪除的暫存資料夾
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("ushiamy-learn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Dir(dir)
    }
    fn update(&self, text: &str, known: Option<u64>, day: u32) {
        let mut learner = Learner::default();
        learner.push(text);
        Book::update(&self.0, &mut learner, known, day).unwrap();
        assert!(learner.is_empty());
    }
    fn words(&self) -> Vec<String> {
        Learned::load(&self.0).words().into_iter().map(|(w, _)| w.to_string()).collect()
    }
    fn all_bytes(&self) -> Vec<u8> {
        std::fs::read_dir(&self.0).unwrap().flat_map(|e| std::fs::read(e.unwrap().path()).unwrap()).collect()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn contains(data: &[u8], text: &str) -> bool {
    data.windows(text.len()).any(|w| w == text.as_bytes())
}

#[test]
fn 三次才記下文字() {
    let dir = Dir::new("promote");
    for _ in 0..2 {
        dir.update("鯨魚罐頭，", None, DAY);
    }
    assert!(dir.words().is_empty());
    let data = dir.all_bytes();
    assert!(!contains(&data, "鯨魚") && !contains(&data, "罐頭"), "未達門檻不可留下文字");
    dir.update("鯨魚罐頭", None, DAY);
    assert_eq!(dir.words().iter().filter(|w| w.contains("鯨魚罐頭")).count(), 1);
    assert!(!dir.words().contains(&"魚罐".to_string()), "只是片段");
}

#[test]
fn 太久沒出現會忘掉() {
    let dir = Dir::new("expire");
    dir.update("鯨魚罐頭，鯨魚罐頭", None, DAY);
    dir.update("鯨魚罐頭", None, DAY + 30);
    assert!(dir.words().is_empty(), "隔太久的次數不累加");
    dir.update("鯨魚罐頭，鯨魚罐頭", None, DAY + 30);
    assert!(!dir.words().is_empty());
    dir.update("別的", None, DAY + 200);
    assert!(dir.words().is_empty());
}

#[test]
fn 標點與英文會切斷() {
    let dir = Dir::new("cut");
    dir.update("鯨，魚。鯨a魚1鯨 魚，鯨\n魚", None, DAY);
    assert_eq!(dir.words(), Vec::<String>::new());
}

#[test]
fn 退格移除前一個字() {
    let dir = Dir::new("backspace");
    let mut learner = Learner::default();
    for _ in 0..3 {
        learner.push("鯨魚");
        learner.backspace();
        learner.push("鯊");
        learner.cut();
    }
    Book::update(&dir.0, &mut learner, None, DAY).unwrap();
    assert_eq!(dir.words(), ["鯨鯊"]);
}

#[test]
fn 清除後不會被舊資料寫回() {
    let dir = Dir::new("forget");
    dir.update("鯨魚，鯨魚，鯨魚", None, DAY);
    std::fs::write(dir.0.join(EXCLUDE), "鯊魚\n").unwrap();
    let id = Learned::load(&dir.0).id;
    assert!(id.is_some());
    forget(&dir.0).unwrap();
    assert!(dir.words().is_empty() && !dir.0.join(LEARNED).exists());
    assert!(dir.0.join(EXCLUDE).exists(), "使用者自己寫的要留著");
    dir.update("鯨魚，鯨魚，鯨魚", id, DAY); // 清除前就在記憶體裡的
    assert!(!dir.0.join(LEARNED).exists());
    dir.update("海豹，海豹，海豹", None, DAY);
    dir.update("鯨魚，鯨魚，鯨魚", id, DAY);
    assert_eq!(dir.words(), ["海豹"]);
}

#[test]
fn 排除清單() {
    let dir = Dir::new("exclude");
    dir.update("鯨魚，鯨魚，鯨魚，海豹，海豹，海豹", None, DAY);
    std::fs::write(dir.0.join(EXCLUDE), "\u{feff}# 說明\r\n鯨魚\r\n").unwrap();
    assert_eq!(dir.words(), ["海豹"]);
}

#[test]
fn 多個程式同時寫入() {
    let dir = Dir::new("lock");
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let mut learner = Learner::default();
                learner.push("鯨魚");
                // 別人正在寫時會失敗，資料要留著重試
                while Book::update(&dir.0, &mut learner, None, DAY).is_err() {
                    assert!(!learner.is_empty());
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            });
        }
    });
    assert_eq!(Learned::load(&dir.0).words(), [("鯨魚", 4)]);
}
