//! 工作列圖示的右鍵選單。

use crate::service::Service;
use crate::tables;
use ushiamy_engine::Lang;
use ushiamy_shared::{NAME, Switch};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, Result, w};

const FONT_SIZES: [(&str, u32); 4] = [("小", 15), ("中", 18), ("大", 22), ("特大", 28)];

#[derive(Clone, Copy)]
enum Action {
    Lang(Lang),
    Set(Switch, bool),
    FullWidth,
    FontSize(u32),
    /// 以這些參數執行設定程式
    Setup(&'static str),
}

enum Item {
    /// 執行一個動作，沒有勾選狀態
    Command(&'static str, Action),
    /// 可勾選（獨立開關）
    Check(&'static str, bool, Action),
    /// 擇一
    Radio(&'static str, bool, Action),
    /// 沒匯入字根表而不能選
    Disabled(&'static str),
    Sub(&'static str, Vec<Item>),
    Separator,
}

fn items(service: &Service) -> Vec<Item> {
    let s = service.settings();
    let current = service.lang();
    let toggle = |label, sw, on: bool| Item::Check(label, on, Action::Set(sw, !on));
    let mut out: Vec<Item> = Lang::ALL
        .into_iter()
        .map(|lang| {
            if tables::exists(lang) {
                Item::Radio(lang.label(), lang == current, Action::Lang(lang))
            } else {
                Item::Disabled(lang.label())
            }
        })
        .collect();
    out.extend([
        Item::Separator,
        Item::Check("全形\tShift+空白鍵", service.is_full_width(), Action::FullWidth),
        Item::Separator,
        Item::Sub(
            "中英切換熱鍵",
            vec![
                Item::Radio("Caps Lock", s.caps_toggle, Action::Set(Switch::CapsToggle, true)),
                Item::Radio("Shift", !s.caps_toggle, Action::Set(Switch::CapsToggle, false)),
            ],
        ),
        Item::Sub(
            "預設輸入模式",
            vec![
                Item::Radio("中文", s.default_chinese, Action::Set(Switch::DefaultChinese, true)),
                Item::Radio("英文", !s.default_chinese, Action::Set(Switch::DefaultChinese, false)),
            ],
        ),
        Item::Sub(
            "Shift+字母輸出",
            vec![
                Item::Radio("大寫英文 (A)", !s.shift_lowercase, Action::Set(Switch::ShiftLowercase, false)),
                Item::Radio("小寫英文 (a)", s.shift_lowercase, Action::Set(Switch::ShiftLowercase, true)),
            ],
        ),
        Item::Sub(
            "候選字大小",
            FONT_SIZES
                .into_iter()
                .map(|(label, n)| Item::Radio(label, s.font_size == n, Action::FontSize(n)))
                .collect(),
        ),
        Item::Sub(
            "提示字碼",
            vec![
                toggle("簡碼", Switch::ShowHints, service.hints()),
                if tables::has_phonetics() {
                    toggle("注音", Switch::ShowPhonetics, s.show_phonetics)
                } else {
                    Item::Disabled("注音")
                },
            ],
        ),
    ]);
    if tables::setup().is_some() {
        out.extend([
            Item::Separator,
            Item::Command("編輯自訂詞…", Action::Setup("edit")),
            Item::Command("套用自訂詞", Action::Setup("import --last --pause")),
            Item::Command("匯入字根表…", Action::Setup("import --pick --pause")),
        ]);
    }
    out
}

/// 選單項目的編號是 `actions` 的索引 + 1（0 代表使用者取消）。
fn build(items: Vec<Item>, actions: &mut Vec<Action>) -> Result<HMENU> {
    unsafe {
        let menu = CreatePopupMenu()?;
        for item in items {
            match item {
                Item::Command(label, action) => {
                    actions.push(action);
                    AppendMenuW(menu, MF_STRING, actions.len(), &HSTRING::from(label))?;
                }
                Item::Check(label, on, action) => {
                    actions.push(action);
                    let checked = if on { MF_CHECKED } else { MF_UNCHECKED };
                    AppendMenuW(menu, MF_STRING | checked, actions.len(), &HSTRING::from(label))?;
                }
                Item::Radio(label, on, action) => {
                    actions.push(action);
                    let id = actions.len();
                    AppendMenuW(menu, MF_STRING, id, &HSTRING::from(label))?;
                    if on {
                        CheckMenuRadioItem(menu, id as u32, id as u32, id as u32, MF_BYCOMMAND.0)?;
                    }
                }
                Item::Disabled(label) => {
                    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(label))?;
                }
                Item::Sub(label, children) => {
                    let sub = build(children, actions)?;
                    AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(label))?;
                }
                Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
            }
        }
        Ok(menu)
    }
}

pub fn show(service: &Service, at: &POINT) -> Result<()> {
    let mut actions = vec![];
    let menu = build(items(service), &mut actions)?;
    let picked = unsafe {
        // 點工作列時焦點可能已經離開這個程式，選單仍需要一個本執行緒的擁有者視窗
        let focus = GetFocus();
        let own = if focus.is_invalid() { Some(owner()?) } else { None };
        if let Some(hwnd) = own {
            // 選單擁有者在前景，點選單外面才會自動關閉
            let _ = SetForegroundWindow(hwnd);
        }
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let id = TrackPopupMenuEx(menu, flags.0, at.x, at.y, own.unwrap_or(focus), None);
        if let Some(hwnd) = own {
            let _ = DestroyWindow(hwnd);
        }
        let _ = DestroyMenu(menu); // 子選單會一併銷毀
        id.0 as usize
    };
    match picked.checked_sub(1).and_then(|i| actions.get(i)) {
        Some(&Action::Lang(lang)) => service.set_lang(lang),
        Some(&Action::Set(switch, on)) => service.set_switch(switch, on),
        Some(Action::FullWidth) => service.toggle_full_width(),
        Some(&Action::FontSize(size)) => service.set_font_size(size),
        Some(&Action::Setup(args)) => run_setup(args),
        None => {}
    }
    Ok(())
}

/// 字根表在 Program Files，要由設定程式取得管理員權限後寫入。
fn run_setup(args: &str) {
    let Some(exe) = tables::setup() else { return };
    let (exe, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) }.is_err() {
        // 市集 App 等受限制的程式不能執行其他程式
        let text = w!("目前的程式不允許開啟設定程式。\n請切換到其他程式（例如檔案總管）再試一次。");
        unsafe { MessageBoxW(None, text, &HSTRING::from(NAME), MB_ICONWARNING | MB_SETFOREGROUND) };
    }
}

fn owner() -> Result<HWND> {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None,
            Some(crate::module().into()), None,
        )
    }
}
