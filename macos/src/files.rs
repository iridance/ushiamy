//! 字根表與自訂詞的位置、匯入。

use std::path::{Path, PathBuf};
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

/// 記住上次匯入的檔案，改了自訂詞才能重新匯入。
fn source_note() -> PathBuf {
    root().join("source.txt")
}

pub fn last_source() -> Option<PathBuf> {
    let path = PathBuf::from(std::fs::read_to_string(source_note()).ok()?.trim());
    path.is_file().then_some(path)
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
    let user = source::read_user_file(&user_dict());
    let beside = [path.to_path_buf()];
    let compiled: Compiled = if source::is_cin(path) {
        source::compile_cin(path, &user, &beside)?
    } else {
        source::compile_tab(path, &user, &beside)?
    };
    compiled
        .write(&tables())
        .and_then(|()| std::fs::write(source_note(), path.to_string_lossy().as_bytes()))
        .map_err(|e| format!("無法寫入 {}：{e}", tables().display()))?;
    Ok(compiled.report)
}
