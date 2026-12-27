//! 字根表載入。每種模式第一次用到時才讀檔，每個執行緒各一份。

use ushiamy_engine::{Lang, PHONETICS_FILE, Phonetics, Table};
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

/// DLL 在 `<安裝目錄>\app-<版本>\`，字根表在 `<安裝目錄>\tables\`。
fn directory() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(Some(crate::module()), &mut buf) } as usize;
    let dll = PathBuf::from(String::from_utf16_lossy(buf.get(..n)?));
    Some(dll.parent()?.parent()?.join("tables"))
}

pub fn exists(lang: Lang) -> bool {
    directory().is_some_and(|d| d.join(lang.file_name()).exists())
}

pub fn has_phonetics() -> bool {
    directory().is_some_and(|d| d.join(PHONETICS_FILE).exists())
}

/// 沒有或損毀時回傳空表：引擎不會吃任何鍵，使用者仍能打英文。
pub fn load(lang: Lang) -> Rc<Table> {
    let Some(dir) = directory() else { return Rc::default() };
    let mut table = std::fs::read(dir.join(lang.file_name()))
        .ok()
        .and_then(|data| Table::from_bytes(&data).ok())
        .unwrap_or_default();
    if let Ok(text) = std::fs::read_to_string(dir.join(PHONETICS_FILE)) {
        table.phonetics = Phonetics::from_text(&text);
    }
    Rc::new(table)
}
