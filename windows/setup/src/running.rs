//! 找出仍載入舊版 DLL 的程式。DLL 使用中無法替換，只能等程式重開。

use crate::register;
use std::collections::BTreeSet;
use std::path::Path;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&c| c == 0).next().unwrap_or_default())
}

fn is_ours(module: &str) -> bool {
    let name = module.to_ascii_lowercase();
    ["ushiamy-x64.dll", "ushiamy-x86.dll", "shrimp-x64.dll", "shrimp-x86.dll"].contains(&name.as_str())
}

/// 沒有權限查看的程式（系統管理員身分執行的）會略過。
fn loads_old_dll(process: u32, current: &Path) -> bool {
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, process) else {
            return false;
        };
        let mut entry = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut more = Module32FirstW(snapshot, &mut entry).is_ok();
        let mut old = false;
        while more && !old {
            old = is_ours(&text(&entry.szModule))
                && Path::new(&text(&entry.szExePath)).parent() != Some(current);
            more = Module32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        old
    }
}

pub fn outdated() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let Some(dll) = register::current_dll() else { return names };
    let Some(current) = Path::new(&dll).parent() else { return names };
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return names };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            // 0 代表「自己」，不是真正的程式
            if entry.th32ProcessID != 0 && loads_old_dll(entry.th32ProcessID, current) {
                names.insert(text(&entry.szExeFile));
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    names
}
