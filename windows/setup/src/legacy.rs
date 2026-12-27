//! 從改名前（ShrimpIME）的版本升級。

use std::path::PathBuf;
use std::{env, fs};
use ushiamy_shared::KEY;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows_core::{PCWSTR, w};

/// 舊的 Program Files 與 APPDATA 目錄名稱
pub const DIRECTORY: &str = "ShrimpIME";
const OLD_KEY: PCWSTR = w!("Software\\ShrimpIME");

fn exists(key: PCWSTR) -> bool {
    let mut handle = HKEY::default();
    unsafe {
        let found = RegOpenKeyExW(HKEY_CURRENT_USER, key, None, KEY_READ, &mut handle) == ERROR_SUCCESS;
        if found {
            let _ = RegCloseKey(handle);
        }
        found
    }
}

/// 搬移目前使用者的設定與自訂詞。已有新版資料時不覆蓋。
pub fn migrate_user() {
    if exists(OLD_KEY) {
        unsafe {
            if exists(KEY) {
                // 第一次升級時還有程式載入舊版、會讀舊設定，所以到下一次安裝才清掉
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, OLD_KEY);
            } else {
                let mut new = HKEY::default();
                if RegCreateKeyW(HKEY_CURRENT_USER, KEY, &mut new) == ERROR_SUCCESS {
                    let _ = RegCopyTreeW(HKEY_CURRENT_USER, OLD_KEY, new);
                    let _ = RegCloseKey(new);
                }
            }
        }
    }
    if let Some(data) = env::var_os("APPDATA").map(PathBuf::from) {
        let (old, new) = (data.join(DIRECTORY), data.join("Ushiamy"));
        if old.exists() && !new.exists() {
            let _ = fs::rename(old, new);
        }
    }
}
