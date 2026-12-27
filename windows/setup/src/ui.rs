//! 安裝視窗，使用 Windows 內建的 TaskDialog（需要 setup.manifest 指定的 comctl32 第 6 版）。

use std::cell::Cell;
use std::thread::JoinHandle;
use ushiamy_shared::NAME;
use windows::Win32::Foundation::{HWND, LPARAM, S_FALSE, S_OK, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, HRESULT, HSTRING, PCWSTR};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    App,
    Warning,
    Error,
}

pub struct Page<'a> {
    pub icon: Icon,
    pub heading: &'a str,
    pub text: &'a str,
    /// 收合起來的詳細資訊，空字串代表沒有
    pub details: &'a str,
    /// 第一個是主要按鈕，最後一個是取消或關閉（Esc 與右上角的 X 也算這個）
    pub buttons: &'a [&'a str],
    /// 主要按鈕加上盾牌，表示按下後會要求系統管理員權限
    pub shield: bool,
    pub checkbox: Option<(&'a str, bool)>,
}

impl Default for Page<'_> {
    fn default() -> Self {
        Page {
            icon: Icon::App,
            heading: "",
            text: "",
            details: "",
            buttons: &["關閉"],
            shield: false,
            checkbox: None,
        }
    }
}

pub struct Answer {
    pub button: usize,
    pub checked: bool,
}

// 避開 IDOK、IDCANCEL 等內建編號
const FIRST_BUTTON: i32 = 100;

fn send(dialog: HWND, message: TASKDIALOG_MESSAGES, w: usize, l: isize) {
    unsafe { SendMessageW(dialog, message.0 as u32, Some(WPARAM(w)), Some(LPARAM(l))) };
}

fn pointer(text: &HSTRING) -> PCWSTR {
    if text.is_empty() { PCWSTR::null() } else { PCWSTR(text.as_ptr()) }
}

fn config(icon: Icon, title: &HSTRING, heading: &HSTRING, text: &HSTRING) -> TASKDIALOGCONFIG {
    let mut config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        pszWindowTitle: pointer(title),
        pszMainInstruction: pointer(heading),
        pszContent: pointer(text),
        cxWidth: 260,
        ..Default::default()
    };
    config.Anonymous1.pszMainIcon = match icon {
        Icon::App => {
            config.hInstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default().into();
            PCWSTR(1 as _) // build.rs 編入的第一個圖示
        }
        Icon::Warning => TD_WARNING_ICON,
        Icon::Error => TD_ERROR_ICON,
    };
    config
}

unsafe extern "system" fn on_page(
    dialog: HWND, event: TASKDIALOG_NOTIFICATIONS, _: WPARAM, _: LPARAM, shield: isize,
) -> HRESULT {
    if event == TDN_CREATED && shield != 0 {
        send(dialog, TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE, FIRST_BUTTON as usize, 1);
    }
    S_OK
}

pub fn show(page: &Page) -> windows_core::Result<Answer> {
    let title = HSTRING::from(NAME);
    let (heading, text) = (HSTRING::from(page.heading), HSTRING::from(page.text));
    let details = HSTRING::from(page.details);
    let check = HSTRING::from(page.checkbox.map_or("", |c| c.0));
    let labels: Vec<HSTRING> = page.buttons.iter().map(|&b| b.into()).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = (FIRST_BUTTON..)
        .zip(&labels)
        .map(|(id, s)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: PCWSTR(s.as_ptr()) })
        .collect();

    let mut config = config(page.icon, &title, &heading, &text);
    config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    if page.checkbox.is_some_and(|c| c.1) {
        config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_VERIFICATION_FLAG_CHECKED;
    }
    config.cButtons = buttons.len() as u32;
    config.pButtons = buttons.as_ptr();
    config.nDefaultButton = FIRST_BUTTON;
    config.pszExpandedInformation = pointer(&details);
    config.pszVerificationText = pointer(&check);
    config.pfCallback = Some(on_page);
    config.lpCallbackData = page.shield.into();

    let (mut button, mut checked) = (0, BOOL(0));
    unsafe { TaskDialogIndirect(&config, Some(&mut button), None, Some(&mut checked))? };
    Ok(Answer {
        // IDCANCEL（Esc、X）不在範圍內，視同最後一個按鈕
        button: usize::try_from(button - FIRST_BUTTON).unwrap_or(page.buttons.len() - 1),
        checked: checked.as_bool(),
    })
}

struct Job<T> {
    work: Cell<Option<Box<dyn FnOnce() -> T + Send>>>,
    thread: Cell<Option<JoinHandle<T>>>,
    finished: Cell<bool>,
}

unsafe extern "system" fn on_progress<T: Send + 'static>(
    dialog: HWND, event: TASKDIALOG_NOTIFICATIONS, _: WPARAM, _: LPARAM, job: isize,
) -> HRESULT {
    // progress() 在視窗關閉前都保留著 job
    let job = unsafe { &*(job as *const Job<T>) };
    match event {
        TDN_CREATED => {
            send(dialog, TDM_SET_PROGRESS_BAR_MARQUEE, 1, 0);
            send(dialog, TDM_ENABLE_BUTTON, FIRST_BUTTON as usize, 0);
            job.thread.set(job.work.take().map(std::thread::spawn));
        }
        TDN_TIMER if !job.finished.get() => {
            let thread = job.thread.take();
            job.finished.set(thread.as_ref().is_none_or(|t| t.is_finished()));
            job.thread.set(thread);
            if job.finished.get() {
                send(dialog, TDM_ENABLE_BUTTON, FIRST_BUTTON as usize, 1);
                send(dialog, TDM_CLICK_BUTTON, FIRST_BUTTON as usize, 0);
            }
        }
        // 做到一半不能關閉
        TDN_BUTTON_CLICKED if !job.finished.get() => return S_FALSE,
        _ => {}
    }
    S_OK
}

/// 在背景執行 `work`，做完自動關閉視窗。
pub fn progress<T: Send + 'static>(
    heading: &str, text: &str, work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let job = Job { work: Cell::new(Some(Box::new(work))), thread: Cell::new(None), finished: Cell::new(false) };
    let (title, heading, text) = (HSTRING::from(NAME), HSTRING::from(heading), HSTRING::from(text));
    let label = HSTRING::from("請稍候");
    let button = TASKDIALOG_BUTTON { nButtonID: FIRST_BUTTON, pszButtonText: PCWSTR(label.as_ptr()) };
    let mut config = config(Icon::App, &title, &heading, &text);
    config.dwFlags = TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER;
    config.cButtons = 1;
    config.pButtons = &button;
    config.pfCallback = Some(on_progress::<T>);
    config.lpCallbackData = &raw const job as isize;
    let shown = unsafe { TaskDialogIndirect(&config, None, None, None) };
    match job.thread.take() {
        Some(thread) => thread.join().map_err(|_| "程式發生未預期的錯誤".into()),
        None => Err(shown.err().map_or("無法顯示視窗".into(), |e| e.message())),
    }
}

pub fn error(heading: &str, reason: &str) {
    let page = Page { icon: Icon::Error, heading, text: reason, ..Default::default() };
    if show(&page).is_err() {
        let (text, title) = (HSTRING::from(format!("{heading}\n{reason}")), HSTRING::from(NAME));
        unsafe { MessageBoxW(None, &text, &title, MB_ICONERROR | MB_SETFOREGROUND) };
    }
}
