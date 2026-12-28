use crate::args::{self, Choice, Command, Job, Plan, Request, Source};
use crate::{pick, register, running, ui};
use ushiamy_engine::learn::{self, Learned};
use ushiamy_engine::source::{self, Compiled};
use ushiamy_engine::{Builder, import};
use ushiamy_shared::{NAME, SETUP, Settings, Switch, Words, learn_dir, prepare_words};
use std::path::{Path, PathBuf};
use std::{env, fs};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Console::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

type Res<T = ()> = Result<T, Box<dyn std::error::Error>>;

static DLL_X64: &[u8] = include_bytes!(env!("USHIAMY_DLL_X64"));
static DLL_X86: &[u8] = include_bytes!(env!("USHIAMY_DLL_X86"));

const HELP: &str = "\
用法：
  ushiamy-setup install [字根表]                     安裝或更新
  ushiamy-setup import  [字根表]                     只重新匯入字根表
  ushiamy-setup edit                                 編輯自訂詞
  ushiamy-setup learned                              檢視自動完成學到的詞（加上 --silent 直接印出）
  ushiamy-setup exclude                              編輯不要建議的詞
  ushiamy-setup forget                               清除學到的詞（加上 --silent 不再確認）
  ushiamy-setup check   [字根表]                     只檢查字根表能不能用，不安裝
  ushiamy-setup uninstall                            移除
  ushiamy-setup set <設定> <on|off>                  變更設定
  ushiamy-setup set FontSize <12-48>                 候選字大小
  ushiamy-setup status                               顯示目前設定

install、import、uninstall 會顯示視窗；加上 --silent（或 /S）則不顯示視窗也不發問，
成功時結束代碼為 0。未以系統管理員身分執行時，Windows 仍會詢問授權。

[字根表] 可以是下列其中一種；安裝時不寫，會沿用上次的檔案或
讀取已安裝的官方嘸蝦米，都沒有時先裝好，之後再匯入：
  --from 目錄    內含 liu-uni.tab 的目錄
  --tab 檔案     官方 .tab（同目錄的簡體、日文字根表會一併匯入）
  --cin 檔案     .cin（UTF-8 或 UTF-16）
  --pick         一律跳出視窗選檔
  --last         和上次匯入時相同的檔案

自訂詞：%USERPROFILE%\\.ushiamy\\words\\user.txt，每行「字碼 空白 字詞」，存檔後切換視窗就會生效。
每個使用者各自一份；用 check 可以檢查有沒有寫錯的行。";

const IMPORT_LATER: &str = "還沒有字根表，匯入後才能打字。也可以之後在右下角的「中／英」圖示按右鍵，選「匯入字根表」。";
const CANCELLED: &str = "沒有選擇字根表，已取消";
const NOT_LISTED: &str = "輸入法已經安裝，但無法自動加入語言清單。請到「設定 → 時間與語言 → 語言與地區」，\
在「中文（繁體，台灣）」的「語言選項」按「新增鍵盤」，選擇「有蝦米」。";

pub fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let (result, window) = match args::parse(&args) {
        Ok(request) => {
            let (window, child) = match &request {
                Request::User { command, silent } => (!silent && command.has_window(), false),
                Request::Elevated(_) => (false, true),
            };
            if window || child {
                close_own_console();
            } else {
                use_utf8_console();
            }
            (run(request, window), window)
        }
        Err(e) => {
            use_utf8_console();
            // 不是從終端機執行的話，只印出文字會看不到
            (Err(e.into()), !shares_console() && !args.iter().any(|a| args::is_silent(a)))
        }
    };
    let code = match result {
        Ok(true) => 0,
        Ok(false) => 1, // 使用者取消
        Err(e) => {
            eprintln!("失敗：{e}");
            if window {
                ui::error("沒有完成", &e.to_string());
            }
            1
        }
    };
    std::process::exit(code);
}

fn use_utf8_console() {
    unsafe {
        let _ = SetConsoleOutputCP(65001);
        let _ = SetConsoleCP(65001);
    }
}

/// 主控台是否和終端機等其他程式共用
fn shares_console() -> bool {
    unsafe { GetConsoleProcessList(&mut [0; 2]) > 1 }
}

/// Windows 11 24H2 之前不支援 setup.manifest 的 detached，雙擊時仍會有主控台視窗，在這裡關掉。
/// 從終端機執行時，主控台是和終端機共用的，不能動。
fn close_own_console() {
    unsafe {
        if GetConsoleProcessList(&mut [0; 2]) == 1 {
            for handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                let _ = SetStdHandle(handle, HANDLE::default());
            }
            let _ = FreeConsole();
        }
    }
}

/// 使用者取消時回傳 false。
fn run(request: Request, window: bool) -> Res<bool> {
    let (command, quiet) = match request {
        Request::Elevated(_) if !is_elevated() => {
            return Err("沒有取得系統管理員權限".into()); // 避免無限重新啟動自己
        }
        Request::Elevated(plan) => return privileged(&plan).map(|()| true),
        Request::User { command, silent } => (command, silent),
    };
    match command {
        Command::Run(job) if window => return windowed(&job),
        Command::Run(job) => silent(&job)?,
        Command::Check(choice) => match choose_source(choice.as_ref(), quiet)? {
            Some((_, report)) => println!("{}\n字根表可以使用。", with_words(report)),
            None => return Err(CANCELLED.into()),
        },
        Command::Edit => edit()?,
        Command::Learned => show_learned(window)?,
        Command::Exclude => open_or_create(&learned_dir()?.join(learn::EXCLUDE), "# 不要建議的詞，每行一個。存檔後切換視窗就會生效。\r\n")?,
        Command::Forget => return forget(window),
        Command::Set { name, value } => set(&name, &value)?,
        Command::Status => {
            let s = Settings::load();
            for sw in Switch::ALL {
                println!("{:<15} {:<4} {}", sw.name(), if s.get(sw) { "on" } else { "off" }, sw.label());
            }
            println!("{:<15} {:<4} 候選字大小", "FontSize", s.font_size);
            println!("{:<15} {:<4} 已加入語言清單", "", if register::in_language_list() { "yes" } else { "no" });
            println!("{}", outdated());
        }
        Command::Help => println!("{HELP}"),
    }
    Ok(true)
}

fn set(name: &str, value: &str) -> Res {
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
        let on = match value {
            "on" => 1,
            "off" => 0,
            _ => return Err("值必須是 on 或 off".into()),
        };
        ushiamy_shared::write(sw.name(), on)?;
    }
    println!("已更新，切換到其他視窗後生效。");
    Ok(())
}

/// 用預設的文字編輯器打開自訂詞，還沒有檔案時先建立。
fn edit() -> Res {
    open_or_create(&prepare_words()?, "# 每行：字碼 空白 字詞。存檔後切換視窗就會生效。\r\n")
}

/// 在匯入摘要後面加上自訂詞的筆數與寫錯的行；沒有自訂詞檔時不加。
fn with_words(mut report: String) -> String {
    if let Some(words) = Words::find() {
        let (n, bad) = import::read_user(&source::read_user_file(&words.path), &mut Builder::default());
        report += &format!("\n自訂詞：{n} 筆");
        if !bad.is_empty() {
            report += &format!("\n  user.txt 這些行無法使用，已略過：{bad:?}");
        }
    }
    report.trim_start().to_string()
}

fn open_or_create(path: &Path, header: &str) -> Res {
    if !path.exists() {
        fs::create_dir_all(path.parent().ok_or("檔案的路徑不正確")?)?;
        fs::write(path, header)?;
    }
    open(path)
}

fn learned_dir() -> Res<PathBuf> {
    Ok(learn_dir().ok_or("找不到 USERPROFILE")?)
}

/// 給使用者看的清單，每次重新產生
const VIEW: &str = "view.txt";

fn show_learned(window: bool) -> Res {
    let dir = learned_dir()?;
    let learned = Learned::load(&dir);
    if !window {
        for (word, n) in learned.words() {
            println!("{word}\t{n}");
        }
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    let mut text = String::from("# 自動完成學到的詞與出現次數。這份清單只供檢視，修改不會生效。\r\n\
        # 不想要的詞，請加到選單的「編輯排除的詞」。\r\n\r\n");
    let words = learned.words();
    if words.is_empty() {
        text += "（還沒有學到詞：同一個詞要打三次以上才會出現）\r\n";
    }
    for (word, n) in words {
        text += &format!("{word}\t{n}\r\n");
    }
    let path = dir.join(VIEW);
    fs::write(&path, text)?;
    open(&path)
}

/// 使用者取消時回傳 false。
fn forget(window: bool) -> Res<bool> {
    if window {
        let answer = ui::show(&ui::Page {
            heading: "要清除學到的詞嗎？",
            text: "會刪除自動完成從打字內容累計的所有資料，無法復原。你自己編輯的排除清單會保留。",
            buttons: &["清除", "取消"],
            ..Default::default()
        })?;
        if answer.button != 0 {
            return Ok(false);
        }
    }
    let dir = learned_dir()?;
    learn::forget(&dir)?;
    let _ = fs::remove_file(dir.join(VIEW));
    if !window {
        println!("已清除。");
    }
    Ok(true)
}

fn open(path: &Path) -> Res {
    let opened = unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_os_str()), None, None, SW_SHOWNORMAL)
    };
    // 依文件，大於 32 才是成功
    if opened.0 as usize > 32 { Ok(()) } else { Err(format!("無法打開 {}", path.display()).into()) }
}

/// 記錄這次匯入來源的檔案，供 `--last` 使用。
fn source_note() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("Ushiamy\\source.txt"))
}

/// 記不住不影響這次匯入，只是下次要重選，所以忽略錯誤。
fn remember_source(source: &Source) {
    let Some(note) = source_note() else { return };
    if let Some((option, path)) = source.option()
        && let Ok(path) = std::path::absolute(path)
    {
        let _ = note.parent().map(fs::create_dir_all);
        let _ = fs::write(note, format!("{option}\n{}\n", path.display()));
    } else {
        let _ = fs::remove_file(note); // 用的是已安裝的官方版
    }
}

/// 上次的來源；檔案已經不在時回傳 None，照沒有指定處理。
fn last_source() -> Option<Source> {
    let note = fs::read_to_string(source_note()?).ok()?;
    let (option, path) = note.trim_end().split_once('\n')?;
    let source = Source::from_option(option, Path::new(path))?;
    source.option().is_some_and(|(_, file)| file.exists()).then_some(source)
}

/// 可以執行的工作（字根表已驗證），以及匯入摘要
struct Prepared {
    plan: Plan,
    report: String,
}

/// 在提權前就選好並驗證字根表，有錯誤時使用者才看得到訊息。使用者取消時回傳 None。
fn prepare(job: &Job, quiet: bool) -> Res<Option<Prepared>> {
    let (choice, plan): (_, fn(Source) -> Plan) = match job {
        Job::Uninstall => return Ok(Some(Prepared { plan: Plan::Uninstall, report: String::new() })),
        Job::Install(None) => return Ok(Some(automatic())),
        Job::Install(choice) => (choice, |source| Plan::Install(Some(source))),
        Job::Import(choice) => (choice, Plan::Import),
    };
    let chosen = choose_source(choice.as_ref(), quiet)?;
    Ok(chosen.map(|(source, report)| Prepared { plan: plan(source), report }))
}

/// 安裝時不問字根表：沿用上次的檔案，或讀取已安裝的官方版；都沒有時照樣安裝，之後再由使用者匯入。
fn automatic() -> Prepared {
    let last = last_source();
    // 上次匯入的檔案已經不在時，保留現有的字根表，不要換成官方版
    let keep = last.is_none() && source_note().is_some_and(|n| n.exists()) && has_tables();
    let source = if keep { None } else { last.or_else(installed_official) };
    let mut report = String::new();
    if let Some(source) = source {
        match build_tables(&source) {
            Ok(tables) => return Prepared { plan: Plan::Install(Some(source)), report: tables.report.join("\n") },
            Err(e) => report = format!("沒有匯入字根表：{e}"),
        }
    }
    Prepared { plan: Plan::Install(None), report }
}

fn has_tables() -> bool {
    tables_dir().is_ok_and(|dir| dir.join(ushiamy_engine::Lang::Traditional.file_name()).exists())
}

/// 只做需要系統管理員的部分。
fn privileged(plan: &Plan) -> Res {
    match plan {
        Plan::Uninstall => uninstall(),
        Plan::Install(None) => install(None),
        Plan::Install(Some(source)) => install(Some(&build_tables(source)?)),
        Plan::Import(source) => Ok(build_tables(source)?.write(&tables_dir()?)?),
    }
}

/// 執行準備好的動作；未提權時重新啟動一份提權的，「目前使用者」的部分則留在這裡做。
/// 回傳語言清單是否已經正確。
fn perform(plan: &Plan) -> Res<bool> {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let uninstalling = *plan == Plan::Uninstall;
    let was_listed = register::in_language_list();
    // 登錄刪掉之後就無法再從清單移除，所以要先做
    let mut listed_ok = !uninstalling || register::set_user_profile(false);
    let done = if is_elevated() { privileged(plan) } else { elevate(plan) };
    if let Err(e) = done {
        if uninstalling && was_listed {
            register::set_user_profile(true); // 沒有移除成功，還原
        }
        return Err(e);
    }
    if uninstalling && let Some(dir) = learn_dir() {
        // 從打字內容累計的資料不留下來；先關閉學習，還開著的程式才不會又寫回去
        ushiamy_shared::write(Switch::Learn.name(), 0)?;
        let _ = fs::remove_dir_all(dir);
    }
    if matches!(plan, Plan::Install(_)) {
        listed_ok = register::set_user_profile(true);
        // 沒搬成也會繼續讀舊位置的檔案，不影響安裝
        if let Err(e) = prepare_words() {
            eprintln!("無法準備自訂詞的資料夾：{e}");
        }
    }
    if let Some(source) = plan.source() {
        remember_source(source);
    }
    Ok(listed_ok)
}

/// 無聲執行：不顯示視窗也不發問，只印出文字並以結束代碼回報。
fn silent(job: &Job) -> Res {
    let prepared = prepare(job, true)?.ok_or(CANCELLED)?;
    if !prepared.report.is_empty() {
        println!("{}", with_words(prepared.report));
    }
    let listed = perform(&prepared.plan)?;
    match job {
        Job::Install(_) => {
            println!("安裝完成。");
            if !has_tables() {
                println!("{IMPORT_LATER}");
            }
            if !listed {
                return Err(NOT_LISTED.into());
            }
            let outdated = outdated();
            if !outdated.is_empty() {
                println!("\n{outdated}");
            }
        }
        Job::Import(_) => println!("匯入完成，重新切換輸入法後生效。"),
        Job::Uninstall => println!("已移除，學到的詞也已刪除。你的自訂詞與設定仍保留。"),
    }
    Ok(())
}

/// 以視窗執行。使用者取消時回傳 false。
fn windowed(job: &Job) -> Res<bool> {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let updating = register::current_dll().is_some();
    let version = env!("CARGO_PKG_VERSION");
    match job {
        Job::Install(_) => {
            let answer = ui::show(&ui::Page {
                heading: &format!("{}{NAME}輸入法 {version}", if updating { "更新" } else { "安裝" }),
                text: "你的自訂詞與設定會保留。",
                buttons: &[if updating { "更新" } else { "安裝" }, "取消"],
                shield: !is_elevated(),
                ..Default::default()
            })?;
            if answer.button != 0 {
                return Ok(false);
            }
        }
        Job::Uninstall => {
            let answer = ui::show(&ui::Page {
                heading: &format!("要移除{NAME}輸入法嗎？"),
                text: "會移除輸入法與匯入的字根表，學到的詞也會刪除；你的自訂詞與設定會保留。",
                buttons: &["移除", "取消"],
                shield: !is_elevated(),
                ..Default::default()
            })?;
            if answer.button != 0 {
                return Ok(false);
            }
        }
        Job::Import(_) => {}
    }
    let Some(prepared) = prepare(job, false)? else { return Ok(false) };
    let heading = match job {
        Job::Install(_) => "正在安裝…",
        Job::Import(_) => "正在匯入…",
        Job::Uninstall => "正在移除…",
    };
    let listed = {
        let plan = prepared.plan;
        // 錯誤型別不能跨執行緒，先轉成文字
        ui::progress(heading, "請在系統詢問時允許變更。", move || perform(&plan).map_err(|e| e.to_string()))??
    };
    match job {
        Job::Install(_) => installed(updating, listed, &with_words(prepared.report))?,
        Job::Import(_) => {
            ui::show(&ui::Page {
                heading: "匯入完成",
                text: "重新切換輸入法後生效。",
                details: &with_words(prepared.report),
                ..Default::default()
            })?;
        }
        Job::Uninstall => {
            ui::show(&ui::Page {
                heading: "已移除",
                text: "還有程式在使用的檔案，會在下次開機時刪除。",
                ..Default::default()
            })?;
        }
    }
    Ok(true)
}

/// 安裝的完成頁。
fn installed(updating: bool, listed: bool, report: &str) -> Res {
    if !listed {
        let answer = ui::show(&ui::Page {
            icon: ui::Icon::Warning,
            heading: "還差一步",
            text: NOT_LISTED,
            details: report,
            buttons: &["開啟語言設定", "關閉"],
            ..Default::default()
        })?;
        if answer.button == 0 {
            unsafe { ShellExecuteW(None, w!("open"), w!("ms-settings:regionlanguage"), None, None, SW_SHOWNORMAL) };
        }
        return Ok(());
    }
    let mut text = format!("按 Win + 空白鍵可以切換到「{NAME}」。");
    let mut details = report.to_string();
    let outdated = outdated();
    if !outdated.is_empty() {
        text += "\n\n有些程式還在用舊版，重開程式或重新登入 Windows 後才會更新。";
        details += &format!("\n\n{outdated}");
    }
    let ready = has_tables();
    if !ready {
        text += &format!("\n\n{IMPORT_LATER}");
    }
    let answer = ui::show(&ui::Page {
        heading: if updating { "更新完成" } else { "安裝完成" },
        text: &text,
        details: details.trim(),
        buttons: if ready { &["完成"] } else { &["匯入字根表…", "稍後"] },
        checkbox: Some((&format!("立即切換到「{NAME}」"), !updating)),
        ..Default::default()
    })?;
    if answer.checked {
        register::activate().map_err(|e| format!("已安裝，但無法自動切換，請按 Win + 空白鍵切換。（{}）", e.message()))?;
    }
    if !ready && answer.button == 0 {
        windowed(&Job::Import(Some(Choice::Pick)))?;
    }
    Ok(())
}

/// 還在用舊版的程式；沒有時是空字串。
fn outdated() -> String {
    let names: Vec<String> = running::outdated().into_iter().map(|n| format!("  {n}")).collect();
    if names.is_empty() {
        return String::new();
    }
    format!("這些程式還在用舊版，要完全結束再重開（或登出 Windows 再登入）才會更新：\n{}", names.join("\n"))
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

fn elevate(plan: &Plan) -> Res {
    let mut exe = env::current_exe()?;
    let mut copied = None;
    if exe.to_string_lossy().starts_with("\\\\") {
        // 從網路或 WSL 路徑執行時，提權後可能讀不到，先複製到本機
        let local = env::temp_dir().join(format!("ushiamy-setup-{}.exe", std::process::id()));
        fs::copy(&exe, &local)?;
        copied = Some(local.clone());
        exe = local;
    }
    // 提權後看不到網路磁碟機代號，換成完整的實際路徑
    let mut plan = plan.clone();
    if let Plan::Install(Some(Source::Tab(path) | Source::Cin(path))) | Plan::Import(Source::Tab(path) | Source::Cin(path)) =
        &mut plan
    {
        *path = fs::canonicalize(&*path)?;
    }
    let (file, line) = (HSTRING::from(exe.as_os_str()), HSTRING::from(plan.command_line()));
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
    if code == 0 { Ok(()) } else { Err("需要系統管理員權限的步驟沒有完成".into()) }
}

fn program_files() -> Res<PathBuf> {
    Ok(PathBuf::from(env::var_os("ProgramFiles").ok_or("找不到 ProgramFiles")?))
}

fn root() -> Res<PathBuf> {
    Ok(program_files()?.join("Ushiamy"))
}

fn official_table() -> Res<PathBuf> {
    Ok(program_files()?.join("BoshiamyTIP\\liu-uni.tab"))
}

/// 有安裝官方版時的來源
fn installed_official() -> Option<Source> {
    official_table().is_ok_and(|t| t.exists()).then_some(Source::Official)
}

/// 決定字根表來源並確認能用，一併回傳匯入摘要。
/// 沒指定、也沒安裝官方版時，讓使用者選檔，選到能用或取消（None）為止。
fn choose_source(choice: Option<&Choice>, quiet: bool) -> Res<Option<(Source, String)>> {
    let known = match choice {
        Some(Choice::Given(source)) => Some(source.clone()),
        Some(Choice::Last) => last_source().or_else(installed_official),
        Some(Choice::Pick) => None,
        None => installed_official(),
    };
    if let Some(source) = known {
        let report = build_tables(&source)?.report.join("\n");
        return Ok(Some((source, report)));
    }
    if quiet {
        return Err("找不到已安裝的官方嘸蝦米，請用 --tab、--cin 或 --from 指定字根表".into());
    }
    loop {
        let Some(file) = pick::table_file() else { return Ok(None) };
        let source = if source::is_cin(&file) { Source::Cin(file) } else { Source::Tab(file) };
        match build_tables(&source) {
            Ok(tables) => return Ok(Some((source, tables.report.join("\n")))),
            Err(e) if pick::ask_retry(&e.to_string()) => {}
            Err(_) => return Ok(None),
        }
    }
}

/// 所有使用者共用，所以不含自訂詞；輸入法載入時才加入各人自己的。
fn build_tables(source: &Source) -> Res<Compiled> {
    let official = official_table()?;
    Ok(match source {
        Source::Official => source::compile_tab(&official, "", std::slice::from_ref(&official))?,
        Source::Tab(file) => source::compile_tab(file, "", &[file.clone(), official])?,
        Source::Cin(file) => source::compile_cin(file, "", &[official])?,
    })
}

fn tables_dir() -> Res<PathBuf> {
    Ok(root()?.join("tables"))
}

/// 每次安裝都放進新的 app-* 目錄：舊 DLL 還被其他程式載入時也能更新。
fn install(tables: Option<&Compiled>) -> Res {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    if let Some(tables) = tables {
        tables.write(&tables_dir()?)?;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let app = root()?.join(format!("app-{stamp}"));
    fs::create_dir_all(&app)?;
    let (x64, x86) = (app.join("ushiamy-x64.dll"), app.join("ushiamy-x86.dll"));
    fs::write(&x64, DLL_X64)?;
    fs::write(&x86, DLL_X86)?;
    // 自動完成的詞庫採 MIT 授權，散布時要附上聲明
    fs::write(app.join("LICENSE-McBopomofo.txt"), include_bytes!("../../../engine/data/LICENSE-McBopomofo.txt"))?;
    // 輸入法選單的匯入與編輯自訂詞要用。只複製內容，不帶「從網路下載」的標記，否則每次執行都會跳警告
    let (setup, program) = (app.join(SETUP), fs::read(env::current_exe()?)?);
    fs::write(&setup, &program)?;
    register::register(&x64, &x86)?;
    let size = DLL_X64.len() + DLL_X86.len() + program.len();
    register::add_app(&root()?, &setup, (size / 1024) as u32)?;
    remove_old_apps(&root()?, &app);
    Ok(())
}

fn uninstall() -> Res {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    register::unregister()?;
    register::remove_app()?;
    remove(&root()?);
    Ok(())
}

/// 刪除 `keep` 以外的 app-* 目錄。
fn remove_old_apps(root: &Path, keep: &Path) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with("app-") && path != keep {
            remove(&path);
        }
    }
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
