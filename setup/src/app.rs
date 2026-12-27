use crate::{legacy, pick, register, running};
use ushiamy_engine::{Builder, Lang, PHONETICS_FILE, import};
use ushiamy_shared::{NAME, Settings, Switch};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{env, fs};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Console::{SetConsoleCP, SetConsoleOutputCP};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

static DLL_X64: &[u8] = include_bytes!(env!("USHIAMY_DLL_X64"));
static DLL_X86: &[u8] = include_bytes!(env!("USHIAMY_DLL_X86"));

const HELP: &str = "\
用法：
  ushiamy-setup install [字根表]                     安裝或更新，並匯入字根表
  ushiamy-setup import  [字根表]                     只重新匯入字根表與自訂詞
  ushiamy-setup check   [字根表]                     只檢查字根表能不能用，不安裝
  ushiamy-setup uninstall                            移除
  ushiamy-setup set <設定> <on|off>                  變更設定
  ushiamy-setup set FontSize <12-48>                 候選字大小
  ushiamy-setup status                               顯示目前設定

[字根表] 可以是下列其中一種；不寫時讀取已安裝的官方嘸蝦米，找不到就跳出視窗讓你選：
  --from 目錄    內含 liu-uni.tab 的目錄
  --tab 檔案     官方 .tab（同目錄的簡體、日文字根表會一併匯入）
  --cin 檔案     .cin（UTF-8 或 UTF-16）
  --pick         一律跳出視窗選檔

自訂詞：%APPDATA%\\Ushiamy\\user.txt，每行「字碼 空白 字詞」。";

pub fn main() {
    unsafe {
        let _ = SetConsoleOutputCP(65001);
        let _ = SetConsoleCP(65001);
    }
    let mut args: Vec<String> = env::args().skip(1).collect();
    // 直接雙擊等同安裝
    let interactive = args.is_empty();
    if interactive {
        args.push("install".into());
    }
    let elevated_child = args.iter().any(|a| a == "--elevated");
    let result = run(&args);
    if let Err(e) = &result {
        eprintln!("失敗：{e}");
    }
    if interactive || (elevated_child && result.is_err()) {
        println!("按 Enter 關閉…");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(i32::from(result.is_err()));
}

fn option(args: &[String], name: &str) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).map(PathBuf::from)
}

fn run(args: &[String]) -> Res {
    match args[0].as_str() {
        "install" | "import" | "uninstall" => admin(args),
        "check" => {
            choose_source(args, &user_dict(args)?)?;
            println!("字根表可以使用。");
            Ok(())
        }
        "set" => set(args),
        "status" => {
            let s = Settings::load();
            for sw in Switch::ALL {
                println!("{:<15} {:<4} {}", sw.name(), if s.get(sw) { "on" } else { "off" }, sw.label());
            }
            println!("{:<15} {:<4} 候選字大小", "FontSize", s.font_size);
            report_outdated();
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn set(args: &[String]) -> Res {
    let [_, name, value] = args else { return Err(HELP.into()) };
    if name.eq_ignore_ascii_case("FontSize") {
        let n: u32 = value.parse()?;
        if !(12..=48).contains(&n) {
            return Err("FontSize 必須在 12 到 48 之間".into());
        }
        ushiamy_shared::write("FontSize", n)?;
    } else {
        let sw = Switch::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(name))
            .ok_or("沒有這個設定，請用 status 查看名稱")?;
        let on = match value.as_str() {
            "on" => 1,
            "off" => 0,
            _ => return Err("值必須是 on 或 off".into()),
        };
        ushiamy_shared::write(sw.name(), on)?;
    }
    println!("已更新，切換到其他視窗後生效。");
    Ok(())
}

/// 需要系統管理員的動作。未提權時自己重新啟動一份提權的，再回來做「目前使用者」的部分。
fn admin(args: &[String]) -> Res {
    let command = args[0].as_str();
    let elevated_child = args.iter().any(|a| a == "--elevated");
    if command != "uninstall" && !elevated_child {
        legacy::migrate_user();
    }
    let dict = user_dict(args)?;
    // 在提權前就選好並驗證字根表，有錯誤時使用者才看得到訊息
    let args = &if command == "uninstall" || elevated_child {
        args.to_vec()
    } else {
        choose_source(args, &dict)?
    };
    if command == "uninstall" && !elevated_child {
        register::set_user_profile(false);
    }
    if is_elevated() {
        match command {
            "uninstall" => uninstall()?,
            _ => {
                let tables = build_tables(args, &dict)?;
                if command == "install" {
                    install(&tables)?;
                } else {
                    write_tables(&tables)?;
                }
            }
        }
    } else if elevated_child {
        return Err("沒有取得系統管理員權限".into()); // 避免無限重新啟動自己
    } else {
        elevate(args, &dict)?;
    }
    if elevated_child {
        return Ok(());
    }
    match command {
        "install" => {
            if !register::set_user_profile(true) {
                println!("無法自動加入語言清單，請到「設定 → 時間與語言 → 語言 → 繁體中文 → 語言選項」新增「{NAME}」。");
            }
            println!("安裝完成。按 Win + 空白鍵切換到「{NAME}」；新開的程式會直接使用新版。");
            report_outdated();
        }
        "import" => println!("匯入完成，重新切換輸入法後生效。"),
        _ => println!("已移除。你的自訂詞與設定仍保留。"),
    }
    Ok(())
}

fn report_outdated() {
    let names = running::outdated();
    if !names.is_empty() {
        println!("\n這些程式還在用舊版，要完全結束再重開（或登出 Windows 再登入）才會更新：");
        for name in names {
            println!("  {name}");
        }
    }
}

fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut size = size_of::<TOKEN_ELEVATION>() as u32;
        let ok = GetTokenInformation(token, TokenElevation, Some((&raw mut info).cast()), size, &mut size);
        let _ = CloseHandle(token);
        ok.is_ok() && info.TokenIsElevated != 0
    }
}

fn elevate(args: &[String], dict: &Path) -> Res {
    let mut exe = env::current_exe()?;
    let mut copied = None;
    if exe.to_string_lossy().starts_with("\\\\") {
        // 從網路或 WSL 路徑執行時，提權後可能讀不到，先複製到本機
        let local = env::temp_dir().join(format!("ushiamy-setup-{}.exe", std::process::id()));
        fs::copy(&exe, &local)?;
        copied = Some(local.clone());
        exe = local;
    }
    let mut params: Vec<String> = args.to_vec();
    for flag in SOURCES {
        if let Some(i) = params.iter().position(|a| a == flag)
            && let Some(p) = params.get_mut(i + 1)
        {
            // 提權後看不到網路磁碟機代號，換成完整的實際路徑
            *p = fs::canonicalize(&*p)?.to_string_lossy().into_owned();
        }
    }
    params.extend(["--elevated".into(), "--dict".into(), dict.to_string_lossy().into_owned()]);
    let line = params.iter().map(|p| format!("\"{}\"", p.trim_end_matches('\\'))).collect::<Vec<_>>().join(" ");
    let (file, line) = (HSTRING::from(exe.as_os_str()), HSTRING::from(line));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(line.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let code = unsafe {
        ShellExecuteExW(&mut info).map_err(|e| format!("無法取得系統管理員權限：{}", e.message()))?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        code
    };
    if let Some(p) = copied {
        let _ = fs::remove_file(p);
    }
    if code == 0 { Ok(()) } else { Err("提權後的步驟沒有完成".into()) }
}

fn program_files() -> Res<PathBuf> {
    Ok(PathBuf::from(env::var_os("ProgramFiles").ok_or("找不到 ProgramFiles")?))
}

fn root() -> Res<PathBuf> {
    Ok(program_files()?.join("Ushiamy"))
}

/// (檔名, 內容)
type Tables = Vec<(&'static str, Vec<u8>)>;

const SOURCES: [&str; 3] = ["--from", "--tab", "--cin"];

fn user_dict(args: &[String]) -> Res<PathBuf> {
    match option(args, "--dict") {
        Some(p) => Ok(p),
        None => Ok(PathBuf::from(env::var_os("APPDATA").ok_or("找不到 APPDATA")?).join("Ushiamy\\user.txt")),
    }
}

fn official_table() -> Res<PathBuf> {
    Ok(program_files()?.join("BoshiamyTIP\\liu-uni.tab"))
}

/// 決定字根表來源並確認能用。沒指定、也沒安裝官方版時，讓使用者選檔，選到能用或取消為止。
fn choose_source(args: &[String], dict: &Path) -> Res<Vec<String>> {
    let given = args.iter().any(|a| SOURCES.contains(&a.as_str()));
    let pick = args.iter().any(|a| a == "--pick");
    if given || (!pick && official_table()?.exists()) {
        build_tables(args, dict)?;
        return Ok(args.to_vec());
    }
    if !pick {
        println!("找不到已安裝的官方嘸蝦米。");
    }
    println!("請在視窗中選擇字根表檔案（liu-uni.tab 或 .cin）…");
    loop {
        let file = pick::table_file().ok_or("沒有選擇字根表，已取消")?;
        let is_cin = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("cin"));
        let mut chosen = args.to_vec();
        chosen.push(if is_cin { "--cin" } else { "--tab" }.into());
        chosen.push(file.to_string_lossy().into_owned());
        match build_tables(&chosen, dict) {
            Ok(_) => return Ok(chosen),
            Err(e) if pick::ask_retry(&e.to_string()) => {}
            Err(e) => return Err(e),
        }
    }
}

fn read_text(path: &Path) -> Res<String> {
    let data = fs::read(path).map_err(|e| format!("讀不到 {}：{e}", path.display()))?;
    let utf16 = |f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data[2..].chunks_exact(2).map(|b| f([b[0], b[1]])).collect();
        String::from_utf16(&units).ok()
    };
    match data.get(..2) {
        Some([0xff, 0xfe]) => utf16(u16::from_le_bytes),
        Some([0xfe, 0xff]) => utf16(u16::from_be_bytes),
        _ => String::from_utf8(data).ok(),
    }
    .ok_or_else(|| "文字編碼不是 UTF-8 或 UTF-16，請先轉存成 UTF-8".into())
}

fn build_tables(args: &[String], dict: &Path) -> Res<Tables> {
    let user = fs::read_to_string(dict).unwrap_or_default();
    let mut out = vec![];
    let mut finish = |lang: Lang, mut b: Builder| {
        let (n, bad) = import::read_user(&user, &mut b);
        println!("{}：{} 筆（含自訂詞 {n} 筆）", lang.label(), b.len());
        if !bad.is_empty() && lang == Lang::Traditional {
            println!("  user.txt 這些行無法使用，已略過：{bad:?}");
        }
        out.push((lang.file_name(), b.build()));
    };
    if let Some(cin) = option(args, "--cin") {
        let mut b = Builder::default();
        if import::read_cin(&read_text(&cin)?, &mut b) == 0 {
            return Err("這個 .cin 裡沒有可用的字碼".into());
        }
        finish(Lang::Traditional, b);
        add_phonetics(&mut out, &[official_table()?]);
        return Ok(out);
    }
    let main = match (option(args, "--tab"), option(args, "--from")) {
        (Some(file), _) => file,
        (None, Some(dir)) => dir.join("liu-uni.tab"),
        (None, None) => official_table()?,
    };
    let sibling = |name: &str| main.with_file_name(name);
    for (lang, path) in [
        (Lang::Traditional, main.clone()),
        (Lang::Simplified, sibling("liu-uni2.tab")),
        (Lang::TradToSimp, sibling("liu-uni3.tab")),
        (Lang::Japanese, sibling("liu-uni4.tab")),
    ] {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let data = match fs::read(&path) {
            Ok(d) => d,
            Err(_) if lang != Lang::Traditional => {
                println!("{}：沒有 {name}，略過", lang.label());
                continue;
            }
            Err(e) => return Err(format!("讀不到 {}：{e}", path.display()).into()),
        };
        let mut b = Builder::default();
        import::read_tab(&data, &mut b).map_err(|e| format!("{name}：{e}"))?;
        finish(lang, b);
    }
    add_phonetics(&mut out, &[main, official_table()?]);
    Ok(out)
}

/// 從字根表旁邊（或官方版目錄）的 `liuphon.tab` 取得讀音。沒有也能打字，所以不算錯誤。
fn add_phonetics(out: &mut Tables, beside: &[PathBuf]) {
    let found = beside.iter().find_map(|p| fs::read(p.with_file_name("liuphon.tab")).ok());
    match found.map(|data| import::read_phonetics(&data)) {
        Some(Ok(text)) => {
            println!("讀音：{} 組", text.lines().count());
            out.push((PHONETICS_FILE, text.into_bytes()));
        }
        Some(Err(e)) => println!("讀音：liuphon.tab {e}，同音字與注音功能不會啟用"),
        None => println!("讀音：沒有 liuphon.tab，同音字與注音功能不會啟用"),
    }
}

fn write_tables(tables: &Tables) -> Res {
    let dir = root()?.join("tables");
    fs::create_dir_all(&dir)?;
    for (name, data) in tables {
        // 先寫暫存檔再改名，正在載入的程式不會讀到一半
        let tmp = dir.join(format!("{name}.tmp"));
        fs::write(&tmp, data)?;
        fs::rename(&tmp, dir.join(name))?;
    }
    Ok(())
}

/// 每次安裝都放進新的 app-* 目錄：舊 DLL 還被其他程式載入時也能更新。
fn install(tables: &Tables) -> Res {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    write_tables(tables)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let app = root()?.join(format!("app-{stamp}"));
    fs::create_dir_all(&app)?;
    let (x64, x86) = (app.join("ushiamy-x64.dll"), app.join("ushiamy-x86.dll"));
    fs::write(&x64, DLL_X64)?;
    fs::write(&x86, DLL_X86)?;
    register::register(&x64, &x86)?;
    remove_old_apps(&root()?, Some(&app));
    remove_legacy()
}

/// 改名前的安裝目錄。還有程式載入舊 DLL 時不能抽走它的字根表，
/// 否則那些程式會突然打不出字，所以整個留到下次開機才刪。
fn remove_legacy() -> Res {
    let old = program_files()?.join(legacy::DIRECTORY);
    if remove_old_apps(&old, None) {
        remove(&old);
    } else {
        remove_at_reboot(&old);
    }
    Ok(())
}

fn uninstall() -> Res {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    register::unregister()?;
    remove(&root()?);
    remove_legacy()
}

/// 刪除 `keep` 以外的 app-* 目錄；全部刪乾淨時回傳 true。
fn remove_old_apps(root: &Path, keep: Option<&Path>) -> bool {
    let mut clean = true;
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let (name, path): (OsString, _) = (entry.file_name(), entry.path());
        if name.to_string_lossy().starts_with("app-") && Some(path.as_path()) != keep {
            remove(&path);
            clean &= !path.exists();
        }
    }
    clean
}

fn remove_at_reboot(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove_at_reboot(&entry.path());
        } else {
            later(&entry.path());
        }
    }
    later(dir);
}

/// 刪不掉（使用中）的檔案排到下次開機刪除。
fn remove(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove(&path);
        } else if fs::remove_file(&path).is_err() {
            later(&path);
        }
    }
    if fs::remove_dir(dir).is_err() {
        later(dir);
    }
}

fn later(path: &Path) {
    let _ = unsafe { MoveFileExW(&HSTRING::from(path.as_os_str()), None, MOVEFILE_DELAY_UNTIL_REBOOT) };
}
