//! 背景學習：決定什麼時候記、什麼時候寫檔。累計與整理在引擎的 `learn`。

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ushiamy_engine::learn::{Book, EXCLUDE, LEARNED, Learned, Learner};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::TextServices::*;
use windows_core::{IUnknown, Interface, Result};

/// 停這麼久之後打的字，不和前面的連成詞
const PAUSE: Duration = Duration::from_secs(30);
/// 打字中最多隔這麼久寫一次檔
const BUSY: Duration = Duration::from_secs(300);
/// 換視窗時，距離上次寫檔要超過這麼久
const IDLE: Duration = Duration::from_secs(60);

type Stamp = [Option<SystemTime>; 2];

pub struct Learning {
    /// None 表示這個程式不能用（市集 App 等受限制的程式）
    dir: Option<PathBuf>,
    learner: RefCell<Learner>,
    learned: RefCell<Rc<Learned>>,
    /// 已載入的檔案的修改時間
    stamp: Cell<Stamp>,
    /// 目前的欄位要求不要記錄（無痕視窗、密碼）
    private: Cell<bool>,
    typed: Cell<Instant>,
    saved: Cell<Instant>,
}

impl Learning {
    pub fn new() -> Self {
        Learning {
            dir: (!is_app_container()).then(ushiamy_shared::learn_dir).flatten(),
            learner: RefCell::default(),
            learned: RefCell::default(),
            stamp: Cell::default(),
            private: Cell::new(false),
            typed: Cell::new(Instant::now()),
            saved: Cell::new(Instant::now()),
        }
    }

    /// 檔案有變時重新載入，回傳目前可用的詞。
    pub fn learned(&self) -> Rc<Learned> {
        if let Some(dir) = &self.dir {
            let stamp = [LEARNED, EXCLUDE].map(|name| modified(&dir.join(name)));
            if stamp != self.stamp.replace(stamp) {
                let new = Rc::new(Learned::load(dir));
                let old = self.learned.replace(new.clone());
                if old.id.is_some() && old.id != new.id {
                    self.learner.borrow_mut().clear(); // 使用者已經清除，還沒寫入的也不要了
                }
            }
        }
        self.learned.borrow().clone()
    }

    pub fn set_private(&self, private: bool) {
        self.private.set(private);
    }

    /// 送出文字之後呼叫。回傳是否剛寫過檔，可用的詞可能變了。
    pub fn record(&self, text: &str) -> bool {
        if self.dir.is_none() {
            return false;
        }
        let mut learner = self.learner.borrow_mut();
        if self.typed.replace(Instant::now()).elapsed() > PAUSE || self.private.get() {
            learner.cut();
        }
        if !self.private.get() {
            learner.push(text);
        }
        drop(learner);
        let due = self.saved.get().elapsed() > BUSY;
        if due {
            self.save();
        }
        due
    }

    /// 游標可能已經移到別處
    pub fn cut(&self) {
        self.learner.borrow_mut().cut();
    }

    pub fn backspace(&self) {
        self.learner.borrow_mut().backspace();
    }

    pub fn discard(&self) {
        self.learner.borrow_mut().clear();
    }

    pub fn focus_changed(&self) {
        self.cut();
        if self.saved.get().elapsed() > IDLE {
            self.save();
        }
    }

    pub fn save(&self) {
        let Some(dir) = &self.dir else { return };
        let mut learner = self.learner.borrow_mut();
        if learner.is_empty() {
            return;
        }
        self.saved.set(Instant::now());
        let day = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
        let known = self.learned.borrow().id;
        match Book::update(dir, &mut learner, known, day as u32) {
            // 別的程式正在寫，下次再試
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            // 寫不進去就放棄，不要一直留在記憶體裡
            Err(_) => learner.clear(),
            Ok(()) => {
                drop(learner);
                self.learned();
            }
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// 市集 App 讀不到共用的設定，無從得知使用者是否已經關閉學習。
fn is_app_container() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let (mut value, mut size) = (0u32, 0);
        let out = Some((&raw mut value).cast::<c_void>());
        let ok = GetTokenInformation(token, TokenIsAppContainer, out, 4, &mut size).is_ok();
        let _ = CloseHandle(token);
        !ok || value != 0
    }
}

/// 應用程式是否把這個欄位標成密碼或無痕瀏覽。沒有標示時視為一般欄位。
pub fn is_private(context: &ITfContext, ec: u32, range: &ITfRange) -> bool {
    let scopes = || -> Result<bool> {
        unsafe {
            let value = context.GetAppProperty(&GUID_PROP_INPUTSCOPE)?.GetValue(ec, range)?;
            let scope: ITfInputScope = IUnknown::try_from(&value)?.cast()?;
            let (mut list, mut count) = (std::ptr::null_mut(), 0);
            scope.GetInputScopes(&mut list, &mut count)?;
            if list.is_null() {
                return Ok(false);
            }
            let found = std::slice::from_raw_parts(list, count as usize)
                .iter()
                .any(|s| [IS_PRIVATE, IS_PASSWORD, IS_NUMERIC_PASSWORD, IS_NUMERIC_PIN].contains(s));
            CoTaskMemFree(Some(list.cast()));
            Ok(found)
        }
    };
    scopes().unwrap_or(false)
}
