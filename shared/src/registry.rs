//! Windows 的識別碼與登錄檔設定。

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows_core::{GUID, HSTRING, PCWSTR, Result, w};

pub const CLSID_SERVICE: GUID = GUID::from_u128(0x6c1e6a52_3f0b_4c3e_9d5b_7a52e1c84f10);
pub const GUID_PROFILE: GUID = GUID::from_u128(0x0d9b3c77_52a4_4b1f_8a36_b0f4c92e6d21);
pub const GUID_DISPLAY_ATTRIBUTE: GUID = GUID::from_u128(0x8f4b21d6_91ce_4e07_b8d3_25c60af7e932);
pub const GUID_CANDIDATE_UI: GUID = GUID::from_u128(0xe27a40b9_0c65_4d92_a1f8_63d95b1c7e43);
/// zh-TW
pub const LANGID: u16 = 0x0404;

/// 安裝時和 DLL 放在同一個目錄的設定程式
pub const SETUP: &str = "UshiamySetup.exe";

pub const KEY: PCWSTR = w!("Software\\Ushiamy");

pub(crate) fn read(name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

/// 市集 App（AppContainer）內沒有寫入權限，會回傳錯誤。
pub fn write(name: &str, value: u32) -> Result<()> {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            &HSTRING::from(name),
            REG_DWORD.0,
            Some((&raw const value).cast()),
            4,
        )
        .ok()
    }
}
