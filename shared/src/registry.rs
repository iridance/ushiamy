//! Windows 的識別碼與設定。
//!
//! 設定以 `%USERPROFILE%\.ushiamy\settings.txt` 為準。輸入法在每個程式裡執行，而系統會把部分
//! 套件式程式（MSIX）對登錄檔的寫入、在 AppData 新建的資料夾，隔離成那個程式專用的一份；
//! 使用者資料夾底下的其他位置則由所有程式共用。登錄檔只給讀不到檔案的市集 App 當備援。

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_core::{Error, GUID, HSTRING, PCWSTR, PWSTR, Result, w};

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

/// 清掉 0.1.6 到 0.3.0 的自動完成從打字內容累計的資料，更新與移除時用。
pub fn clear_learned() -> std::io::Result<()> {
    let Some(dir) = data_dir().map(|d| d.join("learn")).filter(|d| d.exists()) else { return Ok(()) };
    // 先關閉，還在用舊版的程式才不會又寫回去
    write_file("Learn", 0)?;
    fs::remove_dir_all(dir)
}

/// 錯字修正的 AI：背景程式與模型的資料夾
pub fn ai_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("ai"))
}

pub const AI: &str = "ushiamy-ai.exe";

/// 背景程式的具名管道，每個使用者一個。要求是「剛打的字數、換行、游標前的文字」，
/// 回應每行「錯詞到結尾的字數、Tab、錯詞、Tab、正詞」，字數都以 UTF-16 計。
pub fn ai_pipe() -> Option<String> {
    let dir = data_dir()?.to_string_lossy().to_lowercase();
    let hash = dir.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some(format!(r"\\.\pipe\ushiamy-ai-{hash:016x}"))
}

/// 目前帳號的 SID；`kind` 是 TokenUser，或 TokenOwner（新建物件的預設擁有者，提高權限時是系統管理員群組）
fn account(kind: TOKEN_INFORMATION_CLASS) -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // 以 u64 配置，對齊才夠放結構
        let (mut buf, mut size) = ([0u64; 32], 0);
        let got = GetTokenInformation(token, kind, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut size);
        let _ = CloseHandle(token);
        got?;
        // TOKEN_USER 與 TOKEN_OWNER 開頭都是 SID 的指標
        sid_text(*buf.as_ptr().cast::<PSID>())
    }
}

unsafe fn sid_text(sid: PSID) -> Result<String> {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text)?;
        let out = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(out?)
    }
}

/// 只有目前帳號能連的存取規則（SDDL），用來建立管道
pub fn only_me() -> Result<String> {
    let me = account(TokenUser)?;
    Ok(format!("O:{me}D:P(A;;GA;;;{me})"))
}

/// 管道是不是自己的帳號建立的。名稱猜得到，送出文字前要確認不是別的帳號搶先建立的。
pub fn is_mine(pipe: HANDLE) -> bool {
    let owner = || unsafe {
        let (mut sid, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        GetSecurityInfo(pipe, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut sid), None, None, None, Some(&mut descriptor))
            .ok()?;
        let out = sid_text(sid);
        LocalFree(Some(HLOCAL(descriptor.0)));
        out
    };
    owner().is_ok_and(|o| [TokenUser, TokenOwner].into_iter().any(|k| account(k).is_ok_and(|me| me == o)))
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

pub(crate) fn reader() -> impl Fn(&str) -> Option<u32> {
    let file = read_file().ok().flatten();
    move |name| match &file {
        Some(values) => values.get(name).copied(),
        None => read(name),
    }
}

pub fn write(name: &str, value: u32) -> Result<()> {
    let file = write_file(name, value).map_err(Error::from);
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
