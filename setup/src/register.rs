//! 向 COM 與 TSF 登錄。

use ushiamy_shared::*;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::*;
use windows_core::{BOOL, GUID, HSTRING, Interface, PCWSTR, Result, s, w};

const CATEGORIES: [GUID; 7] = [
    GUID_TFCAT_TIP_KEYBOARD,
    GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIPCAP_UIELEMENTENABLED,
    GUID_TFCAT_TIPCAP_INPUTMODECOMPARTMENT,
    GUID_TFCAT_TIPCAP_COMLESS,
    GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
    GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
];

fn class_key() -> String {
    format!("Software\\Classes\\CLSID\\{{{CLSID_SERVICE:?}}}")
}

/// 目前登錄的 64 位元 DLL 路徑
pub fn current_dll() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(format!("{}\\InprocServer32", class_key())),
            None,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|&c| c == 0)?;
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..len]))
}

fn write_class(view: REG_SAM_FLAGS, dll: &Path) -> Result<()> {
    let set = |path: &str, name: Option<PCWSTR>, value: &str| unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), None, None,
            REG_OPTION_NON_VOLATILE, KEY_WRITE | view, None, &mut key, None).ok()?;
        let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let result = RegSetValueExW(key, name.unwrap_or(PCWSTR::null()), None, REG_SZ, Some(&bytes)).ok();
        let _ = RegCloseKey(key);
        result
    };
    let server = format!("{}\\InprocServer32", class_key());
    set(&class_key(), None, NAME)?;
    set(&server, None, &dll.to_string_lossy())?;
    set(&server, Some(w!("ThreadingModel")), "Apartment")
}

fn delete_class(view: REG_SAM_FLAGS) -> Result<()> {
    unsafe {
        let mut root = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("Software\\Classes\\CLSID"), None,
            KEY_READ | KEY_WRITE | DELETE_ACCESS | view, &mut root).ok()?;
        let status = RegDeleteTreeW(root, &HSTRING::from(format!("{{{CLSID_SERVICE:?}}}")));
        let _ = RegCloseKey(root);
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_SUCCESS { Ok(()) } else { status.ok() }
    }
}

const DELETE_ACCESS: REG_SAM_FLAGS = REG_SAM_FLAGS(0x0001_0000);

/// 輸入法清單的圖示沒有底色，要配合系統深淺色選白蝦（0）或黑蝦（1）。
fn icon_index() -> u32 {
    let (mut light, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    u32::from(status == ERROR_SUCCESS && light != 0)
}

pub fn register(dll64: &Path, dll32: &Path) -> Result<()> {
    write_class(KEY_WOW64_64KEY, dll64)?;
    write_class(KEY_WOW64_32KEY, dll32)?;
    unsafe {
        let profiles: ITfInputProcessorProfiles =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        let name: Vec<u16> = NAME.encode_utf16().collect();
        let icon: Vec<u16> = dll64.to_string_lossy().encode_utf16().collect();
        profiles.cast::<ITfInputProcessorProfileMgr>()?.RegisterProfile(
            &CLSID_SERVICE, LANGID, &GUID_PROFILE, &name, &icon, icon_index(), HKL::default(), 0, true, 0)?;
        let categories: ITfCategoryMgr =
            CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
        for c in &CATEGORIES {
            categories.RegisterCategory(&CLSID_SERVICE, c, &CLSID_SERVICE)?;
        }
    }
    Ok(())
}

pub fn unregister() -> Result<()> {
    unsafe {
        let categories: ITfCategoryMgr =
            CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
        for c in &CATEGORIES {
            let _ = categories.UnregisterCategory(&CLSID_SERVICE, c, &CLSID_SERVICE);
        }
        let profiles: ITfInputProcessorProfiles =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        let _ = profiles.Unregister(&CLSID_SERVICE);
    }
    delete_class(KEY_WOW64_64KEY)?;
    delete_class(KEY_WOW64_32KEY)
}

/// 把輸入法加入（或移出）目前使用者的語言清單。
pub fn set_user_profile(enabled: bool) -> bool {
    let tip = HSTRING::from(format!("{LANGID:04x}:{{{CLSID_SERVICE:?}}}{{{GUID_PROFILE:?}}}"));
    type InstallLayoutOrTip = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    unsafe {
        let Ok(input) = LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return false;
        };
        let Some(f) = GetProcAddress(input, s!("InstallLayoutOrTip")) else { return false };
        let install: InstallLayoutOrTip = std::mem::transmute(f);
        install(PCWSTR(tip.as_ptr()), u32::from(!enabled)).as_bool() // 1 = ILOT_UNINSTALL
    }
}
