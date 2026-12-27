//! 向 COM 與 TSF 登錄。

use ushiamy_shared::*;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Stdio;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::*;
use windows_core::{BOOL, GUID, HSTRING, Interface, PCWSTR, PWSTR, Result, s, w};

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

/// 語言清單裡代表本輸入法的字串
fn tip() -> String {
    format!("{LANGID:04X}:{{{CLSID_SERVICE:?}}}{{{GUID_PROFILE:?}}}")
}

const LANGUAGES: PCWSTR = w!("Control Panel\\International\\User Profile");

/// 「設定 → 語言」實際使用的清單裡有沒有本輸入法。
///
/// 剛安裝完時，右下角的輸入法選單可能已經看得到，清單裡卻沒有，所以要另外確認。
pub fn in_language_list() -> bool {
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, LANGUAGES, None, KEY_READ, &mut root) != ERROR_SUCCESS {
            return false;
        }
        let tip = HSTRING::from(tip());
        let mut found = false;
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let status = RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None);
            if found || status != ERROR_SUCCESS {
                break;
            }
            found = RegGetValueW(root, PCWSTR(name.as_ptr()), &tip, RRF_RT_ANY, None, None, None) == ERROR_SUCCESS;
        }
        let _ = RegCloseKey(root);
        found
    }
}

/// 把輸入法加入（或移出）目前使用者的語言清單，回傳清單是否真的變成要求的樣子。
pub fn set_user_profile(enabled: bool) -> bool {
    // InstallLayoutOrTip 的回傳值不可靠，以讀回的結果為準；沒寫進去時改用 PowerShell 的語言清單指令
    let applied = || {
        (0..10).any(|_| {
            in_language_list() == enabled || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                false
            }
        })
    };
    install_layout(enabled);
    applied() || (edit_language_list(enabled) && applied())
}

fn install_layout(enabled: bool) {
    type InstallLayoutOrTip = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    let tip = HSTRING::from(tip());
    unsafe {
        let Ok(input) = LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let Some(f) = GetProcAddress(input, s!("InstallLayoutOrTip")) else { return };
        let install: InstallLayoutOrTip = std::mem::transmute(f);
        let _ = install(PCWSTR(tip.as_ptr()), u32::from(!enabled)); // 1 = ILOT_UNINSTALL
    }
}

/// 沒有繁體中文（台灣）時會一併加入這個語言。
fn edit_language_list(enabled: bool) -> bool {
    let tip = tip();
    let change = if enabled {
        format!(
            "if (-not $zh) {{ $zh = (New-WinUserLanguageList zh-Hant-TW)[0]; $list.Add($zh) }}
             if ($zh.InputMethodTips -notcontains '{tip}') {{ $zh.InputMethodTips.Add('{tip}') }}"
        )
    } else {
        format!(
            "foreach ($lang in $list) {{
                 foreach ($t in @($lang.InputMethodTips | Where-Object {{ $_ -eq '{tip}' }})) {{ [void]$lang.InputMethodTips.Remove($t) }}
             }}"
        )
    };
    let script = format!(
        "$ErrorActionPreference = 'Stop'
         $list = Get-WinUserLanguageList
         $zh = $list | Where-Object {{ $_.LanguageTag -in 'zh-Hant-TW', 'zh-TW' }} | Select-Object -First 1
         {change}
         Set-WinUserLanguageList $list -Force"
    );
    let Some(windows) = std::env::var_os("SystemRoot") else { return false };
    let powershell = Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    std::process::Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success())
}

/// 讓目前登入的工作階段立刻切換到本輸入法。
pub fn activate() -> Result<()> {
    unsafe {
        let profiles: ITfInputProcessorProfiles =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        profiles.cast::<ITfInputProcessorProfileMgr>()?.ActivateProfile(
            TF_PROFILETYPE_INPUTPROCESSOR, LANGID, &CLSID_SERVICE, &GUID_PROFILE, HKL::default(),
            TF_IPPMF_FORSESSION | TF_IPPMF_ENABLEPROFILE | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE)
    }
}

const APP_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Ushiamy");

/// 登錄到「設定 → 已安裝的應用程式」，可以從那裡移除。
pub fn add_app(root: &Path, setup: &Path, size_kb: u32) -> Result<()> {
    let exe = setup.display();
    let texts = [
        (w!("DisplayName"), format!("{NAME}輸入法")),
        (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").into()),
        (w!("Publisher"), "iridance".into()),
        (w!("DisplayIcon"), format!("{exe}")),
        (w!("InstallLocation"), format!("{}", root.display())),
        (w!("URLInfoAbout"), "https://github.com/iridance/ushiamy".into()),
        (w!("UninstallString"), format!("\"{exe}\" uninstall")),
        (w!("QuietUninstallString"), format!("\"{exe}\" uninstall --silent")),
    ];
    let numbers = [(w!("NoModify"), 1), (w!("NoRepair"), 1), (w!("EstimatedSize"), size_kb)];
    unsafe {
        for (name, text) in texts {
            let text = HSTRING::from(text);
            let bytes = (text.len() as u32 + 1) * 2;
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, APP_KEY, name, REG_SZ.0, Some(text.as_ptr().cast()), bytes).ok()?;
        }
        for (name, n) in numbers {
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, APP_KEY, name, REG_DWORD.0, Some((&raw const n).cast()), 4).ok()?;
        }
    }
    Ok(())
}

pub fn remove_app() -> Result<()> {
    let status = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, APP_KEY) };
    if status == ERROR_FILE_NOT_FOUND { Ok(()) } else { status.ok() }
}
