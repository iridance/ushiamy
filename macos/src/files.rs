//! 字根表與自訂詞的位置、匯入。

use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ushiamy_engine::source::{self, Compiled};
use ushiamy_engine::{Lang, PHONETICS_FILE};

/// `~/Library/Application Support/Ushiamy`；`USHIAMY_HOME` 供測試改用別的位置。
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("USHIAMY_HOME") {
        return dir.into();
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/Ushiamy")
}

pub fn tables() -> PathBuf {
    root().join("tables")
}

pub fn user_dict() -> PathBuf {
    root().join("user.txt")
}

pub fn exists(lang: Lang) -> bool {
    tables().join(lang.file_name()).exists()
}

pub fn has_phonetics() -> bool {
    tables().join(PHONETICS_FILE).exists()
}

/// 最後修改時間與大小，用來判斷自訂詞檔有沒有改過
pub type Stamp = (Option<SystemTime>, u64);

pub fn words_stamp() -> Option<Stamp> {
    let meta = std::fs::metadata(user_dict()).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// 記下匯入的檔案；第二行代表自訂詞沒有編進字根表
fn source_note() -> PathBuf {
    root().join("source.txt")
}
const SEPARATE: &str = "自訂詞另外載入";

/// 0.4.0 以前把自訂詞編進字根表，刪掉的詞會一直留著，所以從原本的檔案重新匯入一次。
/// 原本的檔案已經不在時維持原狀。
pub fn separate_words() {
    let Ok(note) = std::fs::read_to_string(source_note()) else { return };
    let mut lines = note.lines();
    let path = PathBuf::from(lines.next().unwrap_or_default().trim());
    if lines.next().is_none()
        && path.is_file()
        && let Err(e) = import(&path)
    {
        eprintln!("Ushiamy：無法重新匯入 {}：{e}", path.display());
    }
}

/// 官方 macOS 版嘸蝦米內附的字根表
const OFFICIAL: &str = "Library/Input Methods/Boshiamy.app/Contents/Resources/Modules/IMBoshiamy.bundle/Contents/Resources/liu-uni.tab";

/// 還沒有字根表時，自動匯入已安裝的官方版。回傳是否有字根表可用。
pub fn ensure_table() -> bool {
    if exists(Lang::Traditional) {
        return true;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    [Path::new("/"), &home].iter().map(|dir| dir.join(OFFICIAL)).any(|path| {
        path.is_file()
            && match import(&path) {
                Ok(lines) => {
                    println!("{}", lines.join("\n"));
                    true
                }
                Err(e) => {
                    eprintln!("Ushiamy：無法匯入 {}：{e}", path.display());
                    false
                }
            }
    })
}

/// 匯入 `liu-uni.tab` 或 `.cin`，成功時回傳給使用者看的說明。
pub fn import(path: &Path) -> Result<Vec<String>, String> {
    // 自訂詞在載入時才加入，改了不必重新匯入
    let beside = [path.to_path_buf()];
    let compiled: Compiled = if source::is_cin(path) {
        source::compile_cin(path, "", &beside)?
    } else {
        source::compile_tab(path, "", &beside)?
    };
    compiled
        .write(&tables())
        .and_then(|()| std::fs::write(source_note(), format!("{}\n{SEPARATE}\n", path.display())))
        .map_err(|e| format!("無法寫入 {}：{e}", tables().display()))?;
    Ok(compiled.report)
}
