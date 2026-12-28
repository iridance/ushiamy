//! Windows 的識別碼與設定。
//!
//! 設定以 `%USERPROFILE%\.ushiamy\settings.txt` 為準。輸入法在每個程式裡執行，而系統會把部分
//! 套件式程式（MSIX）對登錄檔的寫入、在 AppData 新建的資料夾，隔離成那個程式專用的一份；
//! 使用者資料夾底下的其他位置則由所有程式共用。登錄檔只給讀不到檔案的市集 App 當備援。

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows_core::{Error, GUID, HSTRING, PCWSTR, Result, w};

pub const CLSID_SERVICE: GUID = GUID::from_u128(0x6c1e6a52_3f0b_4c3e_9d5b_7a52e1c84f10);
pub const GUID_PROFILE: GUID = GUID::from_u128(0x0d9b3c77_52a4_4b1f_8a36_b0f4c92e6d21);
pub const GUID_DISPLAY_ATTRIBUTE: GUID = GUID::from_u128(0x8f4b21d6_91ce_4e07_b8d3_25c60af7e932);
pub const GUID_CANDIDATE_UI: GUID = GUID::from_u128(0xe27a40b9_0c65_4d92_a1f8_63d95b1c7e43);
/// zh-TW
pub const LANGID: u16 = 0x0404;

/// 安裝時和 DLL 放在同一個目錄的設定程式
pub const SETUP: &str = "UshiamySetup.exe";

pub(crate) fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(base).join(".ushiamy"))
}

/// 背景學習的資料夾
pub fn learn_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("learn"))
}

type Values = BTreeMap<String, u32>;

/// 檔案還不存在時回傳 `Ok(None)`。
fn read_file() -> std::io::Result<Option<Values>> {
    let path = data_dir().ok_or(ErrorKind::NotFound)?.join("settings.txt");
    let text = match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let pair = |line: &str| {
        let (name, value) = line.split_once('=')?;
        Some((name.trim().to_string(), value.trim().parse().ok()?))
    };
    Ok(Some(text.lines().filter_map(pair).collect()))
}

/// 會記錄輸入內容，所以只認大家共用的檔案，不看可能只屬於某個程式的登錄檔
fn is_shared_only(name: &str) -> bool {
    name == crate::Switch::Learn.name()
}

pub(crate) fn reader() -> impl Fn(&str) -> Option<u32> {
    let file = read_file().ok().flatten();
    move |name| match &file {
        Some(values) => values.get(name).copied(),
        None if is_shared_only(name) => None,
        None => read(name),
    }
}

pub fn write(name: &str, value: u32) -> Result<()> {
    let file = write_file(name, value).map_err(Error::from);
    if is_shared_only(name) {
        return file;
    }
    let registry = write_registry(name, value);
    file.or(registry)
}

fn write_file(name: &str, value: u32) -> std::io::Result<()> {
    let dir = data_dir().ok_or(ErrorKind::NotFound)?;
    let mut values = match read_file()? {
        Some(values) => values,
        // 第一次寫入：沿用舊版存在登錄檔的設定
        None => crate::Switch::ALL
            .iter()
            .map(|s| s.name())
            .chain(["FontSize"])
            .filter(|name| !is_shared_only(name))
            .filter_map(|name| Some((name.to_string(), read(name)?)))
            .collect(),
    };
    values.insert(name.to_string(), value);
    let text: String = values.iter().map(|(name, value)| format!("{name}={value}\r\n")).collect();
    fs::create_dir_all(&dir)?;
    // 先寫暫存檔再改名，其他程式不會讀到一半
    let tmp = dir.join(format!("settings.{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, dir.join("settings.txt")).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

pub const KEY: PCWSTR = w!("Software\\Ushiamy");

fn read(name: &str) -> Option<u32> {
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
fn write_registry(name: &str, value: u32) -> Result<()> {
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
