//! 工作列圖示的右鍵選單。

use crate::menu_style::{Look, Mark, Painter};
use crate::service::Service;
use crate::tables;
use ushiamy_engine::Lang;
use ushiamy_shared::{NAME, Switch};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, Result, w};

const VERSION: &str = concat!("版本 ", env!("CARGO_PKG_VERSION"));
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
    /// 只顯示、不能選：沒匯入字根表的項目，以及版本
    Disabled(&'static str),
    Sub(&'static str, Vec<Item>),
    Separator,
}

/// 依功能分組：輸入模式、輸入方式、顯示、字詞、版本。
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
        Item::Sub(
            "中英文切換鍵",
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
            "SHIFT輸出",
            vec![
                Item::Radio("大寫英文 (A)", !s.shift_lowercase, Action::Set(Switch::ShiftLowercase, false)),
                Item::Radio("小寫英文 (a)", s.shift_lowercase, Action::Set(Switch::ShiftLowercase, true)),
            ],
        ),
        Item::Separator,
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
        Item::Separator,
        Item::Sub("自動完成 (beta)", {
            let mut sub = vec![
                toggle("顯示建議\tTab", Switch::Suggest, s.suggest),
                toggle("從打字內容學習", Switch::Learn, s.learn),
            ];
            if tables::setup().is_some() {
                sub.extend([
                    Item::Separator,
                    Item::Command("檢視學到的詞…", Action::Setup("learned")),
                    Item::Command("編輯排除的詞…", Action::Setup("exclude")),
                    Item::Command("全部清除…", Action::Setup("forget")),
                ]);
            }
            sub
        }),
    ]);
    if tables::setup().is_some() {
        out.extend([
            Item::Command("編輯自訂詞…", Action::Setup("edit")),
            Item::Command("匯入字根表…", Action::Setup("import --pick")),
        ]);
    }
    out.extend([Item::Separator, Item::Disabled(VERSION)]);
    out
}

/// 選單項目的編號是 `actions` 的索引 + 1（0 代表使用者取消）。
fn build(items: Vec<Item>, actions: &mut Vec<Action>, painter: &mut Painter) -> Result<HMENU> {
    let menu = unsafe { CreatePopupMenu()? };
    for item in items {
        let mut pick = |label, mark, action| {
            actions.push(action);
            (actions.len(), Look { label, mark, enabled: true, sub: None })
        };
        let (id, look) = match item {
            Item::Command(label, action) => pick(label, Mark::None, action),
            Item::Check(label, on, action) => pick(label, if on { Mark::Check } else { Mark::None }, action),
            Item::Radio(label, on, action) => pick(label, if on { Mark::Radio } else { Mark::None }, action),
            Item::Disabled(label) => (0, Look { label, ..Look::default() }),
            Item::Sub(label, children) => {
                let sub = Some(build(children, actions, painter)?);
                (0, Look { label, enabled: true, sub, ..Look::default() })
            }
            Item::Separator => (0, Look::default()),
        };
        painter.append(menu, id, look)?;
    }
    painter.paint_edges(menu)?;
    Ok(menu)
}

pub fn show(service: &Service, at: &POINT) -> Result<()> {
    let mut actions = vec![];
    let mut painter = Painter::new(at)?;
    let menu = build(items(service), &mut actions, &mut painter)?;
    let picked = unsafe {
        if GetFocus().is_invalid() {
            // 點工作列時焦點可能已經離開這個程式。擁有者在前景，點選單外面才會自動關閉
            let _ = SetForegroundWindow(painter.hwnd());
        }
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let id = TrackPopupMenuEx(menu, flags.0, at.x, at.y, painter.hwnd(), None);
        let _ = DestroyMenu(menu); // 子選單會一併銷毀
        id.0 as usize
    };
    drop(painter);
    match picked.checked_sub(1).and_then(|i| actions.get(i)) {
        Some(&Action::Lang(lang)) => service.set_lang(lang),
        Some(&Action::Set(switch, on)) => service.set_switch(switch, on),
        Some(Action::FullWidth) => service.toggle_full_width(),
        Some(&Action::FontSize(size)) => service.set_font_size(size),
        Some(&Action::Setup(args)) => {
            // 剛打的字還沒寫入，不先存檔的話清單上看不到
            if args == "learned" {
                service.save_learned();
            }
            run_setup(args);
        }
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
