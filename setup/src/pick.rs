//! 沒有安裝官方嘸蝦米時，請使用者自己指定字根表。

use ushiamy_shared::NAME;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, PWSTR, w};

/// 使用者取消時回傳 None。
pub fn table_file() -> Option<PathBuf> {
    let title = HSTRING::from(format!("{NAME}：選擇字根表"));
    let mut buf = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: w!("字根表 (*.tab;*.cin)\0*.tab;*.cin\0所有檔案 (*.*)\0*.*\0"),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_EXPLORER,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(OsString::from_wide(&buf[..len])))
}

pub fn ask_retry(reason: &str) -> bool {
    let text = HSTRING::from(format!("這個檔案無法使用：\n{reason}\n\n要選擇其他檔案嗎？"));
    let title = HSTRING::from(NAME);
    let flags = MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &text, &title, flags) == IDRETRY }
}
