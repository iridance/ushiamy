//! 字根表載入。每種模式第一次用到時才讀檔，每個執行緒各一份。

use ushiamy_engine::source::read_user_file;
use ushiamy_engine::{Lang, PHONETICS_FILE, Table};
use ushiamy_shared::{SETUP, Words};
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

/// DLL 所在的 `<安裝目錄>\app-<版本>\`
fn app() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(Some(crate::module()), &mut buf) } as usize;
    let dll = PathBuf::from(String::from_utf16_lossy(buf.get(..n)?));
    Some(dll.parent()?.to_path_buf())
}

/// `<安裝目錄>\tables\`
fn directory() -> Option<PathBuf> {
    Some(app()?.parent()?.join("tables"))
}

/// 安裝時一起放進來的設定程式
pub fn setup() -> Option<PathBuf> {
    app().map(|dir| dir.join(SETUP)).filter(|exe| exe.exists())
}

pub fn exists(lang: Lang) -> bool {
    directory().is_some_and(|d| d.join(lang.file_name()).exists())
}

pub fn has_phonetics() -> bool {
    directory().is_some_and(|d| d.join(PHONETICS_FILE).exists())
}

/// 載入字根表，並加入目前使用者的自訂詞。
pub fn load(lang: Lang, words: Option<&Words>) -> Rc<Table> {
    let mut table = directory().map(|dir| Table::load(&dir, lang)).unwrap_or_default();
    if let Some(words) = words {
        table.add_user(&read_user_file(&words.path));
    }
    Rc::new(table)
}
