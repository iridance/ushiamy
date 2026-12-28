//! 使用者自己的自訂詞檔。輸入法載入字根表時直接讀取，不編進所有使用者共用的字根表。
//!
//! 放在 `%USERPROFILE%\.ushiamy\words\user.txt`，理由和設定檔相同（見 registry.rs）。
//! 市集 App（AppContainer）預設讀不到使用者資料夾，所以單獨放一個資料夾並開放讀取；
//! 不可和 learn 放在一起，學到的詞不給那些程式看。

use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SUB_CONTAINERS_AND_OBJECTS_INHERIT};
use windows::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows_core::{HSTRING, PCWSTR, PWSTR, w};

/// 自訂詞檔的位置（可能還沒有檔案）
pub fn words_file() -> Option<PathBuf> {
    Some(crate::registry::data_dir()?.join("words").join("user.txt"))
}

/// 0.1.6 以前的位置
fn old_words_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(base).join("Ushiamy").join("user.txt"))
}

/// 目前生效的自訂詞檔；最後修改時間與大小用來判斷有沒有改過。
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

impl Words {
    /// 還沒搬到新位置時用舊的。兩邊都沒有（或沒有權限讀）時是 None。
    pub fn find() -> Option<Words> {
        [words_file(), old_words_file()].into_iter().flatten().find_map(|path| {
            let meta = fs::metadata(&path).ok().filter(|m| m.is_file())?;
            Some(Words { path, modified: meta.modified().ok(), len: meta.len() })
        })
    }
}

/// 建立資料夾、開放市集 App 讀取，並複製舊位置的檔案（舊檔保留）。可以重複執行。
pub fn prepare_words() -> Result<PathBuf> {
    let file = words_file().ok_or(ErrorKind::NotFound)?;
    let dir = file.parent().ok_or(ErrorKind::NotFound)?;
    fs::create_dir_all(dir)?;
    // 授權要在建立檔案之前，檔案才會繼承。失敗時一般程式仍可使用，所以不中斷
    let shared = share_with_apps(dir);
    if !file.exists() && let Some(old) = old_words_file().filter(|p| p.is_file()) {
        // 不用 fs::copy 或改名：要用這個資料夾的權限，不是原檔的
        fs::write(&file, fs::read(old)?)?;
    }
    if let Err(e) = shared {
        eprintln!("市集 App 可能讀不到自訂詞：{e}");
    }
    Ok(file)
}

/// 讓 ALL APPLICATION PACKAGES 與 ALL RESTRICTED APPLICATION PACKAGES 可以讀取，包含之後建立的檔案。
fn share_with_apps(dir: &Path) -> Result<()> {
    let name = HSTRING::from(dir.as_os_str());
    let check = |code: windows::Win32::Foundation::WIN32_ERROR| code.ok().map_err(Error::from);
    unsafe {
        let (mut old, mut descriptor) = (std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
        check(GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&mut old), None, &mut descriptor))?;
        let mut sids = [PSID::default(); 2];
        let mut new = std::ptr::null_mut::<ACL>();
        let result = (|| {
            for (sid, text) in sids.iter_mut().zip([w!("S-1-15-2-1"), w!("S-1-15-2-2")]) {
                ConvertStringSidToSidW(text, sid)?;
            }
            let entries = sids.map(|sid| EXPLICIT_ACCESS_W {
                grfAccessPermissions: (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE).0,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
                Trustee: TRUSTEE_W {
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                    ptstrName: PWSTR(sid.0.cast()),
                    ..Default::default()
                },
            });
            check(SetEntriesInAclW(Some(&entries), Some(old), &mut new))?;
            check(SetNamedSecurityInfoW(PCWSTR(name.as_ptr()), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(new), None))
        })();
        for memory in [descriptor.0, new.cast(), sids[0].0, sids[1].0] {
            if !memory.is_null() {
                LocalFree(Some(HLOCAL(memory)));
            }
        }
        result
    }
}
