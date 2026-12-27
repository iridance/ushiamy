//! 輸入控制：接 InputMethodKit 的事件、驅動引擎、把結果寫回應用程式。
//!
//! 呼叫應用程式（client）時可能重入，所以一律先放開 RefCell 借用再呼叫。

use crate::menu::{self, Action};
use crate::panel::{Model, Panel, Row};
use crate::state::{Shared, shared};
use crate::{files, input_source, keys};
use block2::RcBlock;
use objc2::exception;
use objc2::rc::{Allocated, Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, Message, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_input_method_kit::{IMKInputController, IMKServer, kIMKCommandMenuItemName};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};
use ushiamy_engine::{Command, Key, Outcome, PAGE, Session};

/// 超過這個時間才放開的 Shift 不算「單按」
const TAP: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct State {
    session: RefCell<Session>,
    shift_tap: Cell<Option<Instant>>,
    /// 文件裡目前有我們的組字文字
    marked: Cell<bool>,
}

/// panic 不可穿過 Objective-C，Objective-C 例外也不可穿過 `catch_unwind`（會直接當掉）。
/// 出錯時記錄下來並當成沒處理，讓應用程式照常收到按鍵。
fn guard<T: Default>(f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(|| exception::catch(AssertUnwindSafe(f)))) {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => {
            eprintln!("Ushiamy：{e:?}");
            T::default()
        }
        Err(_) => T::default(),
    }
}

define_class!(
    // 名稱與 Info.plist 的 InputMethodServerControllerClass 相同
    #[unsafe(super(IMKInputController))]
    #[name = "UshiamyInputController"]
    #[ivars = State]
    pub struct Controller;

    impl Controller {
        #[unsafe(method_id(initWithServer:delegate:client:))]
        fn init_with_server(
            this: Allocated<Self>,
            server: Option<&IMKServer>,
            delegate: Option<&AnyObject>,
            client: Option<&AnyObject>,
        ) -> Option<Retained<Self>> {
            let this = this.set_ivars(State::default());
            unsafe { msg_send![super(this), initWithServer: server, delegate: delegate, client: client] }
        }

        #[unsafe(method(recognizedEvents:))]
        fn recognized_events(&self, _client: Option<&AnyObject>) -> NSUInteger {
            (NSEventMask::KeyDown | NSEventMask::FlagsChanged).0 as NSUInteger
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, client: Option<&AnyObject>) -> bool {
            guard(|| match (event, client) {
                (Some(event), Some(client)) => self.handle(event, client),
                _ => false,
            })
        }

        #[unsafe(method(activateServer:))]
        fn activate_server(&self, client: Option<&AnyObject>) {
            guard(|| self.activate(client));
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, client: Option<&AnyObject>) {
            guard(|| self.cancel(client));
        }

        /// 使用者點了別處等，應用程式要求結束組字
        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, client: Option<&AnyObject>) {
            guard(|| self.cancel(client));
        }

        #[unsafe(method_id(composedString:))]
        fn composed_string(&self, _client: Option<&AnyObject>) -> Option<Retained<AnyObject>> {
            let text = self.ivars().session.borrow().display();
            Some(Retained::into_super(Retained::into_super(NSString::from_str(&text))))
        }

        #[unsafe(method_id(menu))]
        fn menu(&self) -> Option<Retained<NSMenu>> {
            MainThreadMarker::new().map(|mtm| menu::build(mtm, &shared()))
        }

        #[unsafe(method(menuPicked:))]
        fn menu_picked(&self, sender: Option<&AnyObject>) {
            guard(|| {
                // 系統傳來的是字典，選單項目放在裡面
                let item = sender.and_then(|s| match s.downcast_ref::<NSDictionary>() {
                    Some(info) => unsafe { msg_send![info, objectForKey: kIMKCommandMenuItemName] },
                    None => s.downcast_ref::<NSMenuItem>().map(|i| i.retain()),
                });
                let item: Option<Retained<NSMenuItem>> = item;
                if let Some(action) = item.and_then(|i| menu::action(&shared(), i.tag())) {
                    self.run(action);
                }
            });
        }
    }
);

impl Controller {
    fn handle(&self, event: &NSEvent, client: &AnyObject) -> bool {
        match event.r#type() {
            NSEventType::FlagsChanged => {
                self.flags_changed(event, client);
                false
            }
            NSEventType::KeyDown => self.key_down(event, client),
            _ => false,
        }
    }

    fn flags_changed(&self, event: &NSEvent, client: &AnyObject) {
        let (s, flags) = (shared(), event.modifierFlags());
        let before = s.is_chinese();
        s.caps.set(flags.contains(NSEventModifierFlags::CapsLock));
        let pressed = self.ivars().shift_tap.take();
        if matches!(event.keyCode(), keys::LEFT_SHIFT | keys::RIGHT_SHIFT)
            && !s.settings.get().caps_toggle
            && !keys::has_modifier(flags)
        {
            if flags.contains(NSEventModifierFlags::Shift) {
                self.ivars().shift_tap.set(Some(Instant::now()));
            } else if pressed.is_some_and(|t| t.elapsed() < TAP) {
                s.flip();
            }
        }
        if s.is_chinese() != before {
            self.mode_changed(client);
        }
    }

    /// 切到英文時，已經打的字母當英文送出，不浪費。
    fn mode_changed(&self, client: &AnyObject) {
        let chinese = shared().is_chinese();
        if !chinese && self.ivars().session.borrow().is_composing() {
            let code = self.ivars().session.borrow_mut().take_code();
            self.write(client, Some(&code));
        }
        self.notify(client, if chinese { shared().lang.get().glyph() } else { "英" });
    }

    fn key_down(&self, event: &NSEvent, client: &AnyObject) -> bool {
        self.ivars().shift_tap.set(None);
        let (s, flags) = (shared(), event.modifierFlags());
        let settings = s.settings.get();
        s.caps.set(flags.contains(NSEventModifierFlags::CapsLock));
        if keys::has_modifier(flags) {
            return false;
        }
        if !s.is_chinese() {
            // Caps Lock 燈亮著代表英文模式，不是要打大寫，所以由我們送出正確的大小寫
            if settings.caps_toggle
                && s.caps.get()
                && let Some(c) = keys::character(event).filter(char::is_ascii_alphabetic)
            {
                self.insert(client, &c.to_string());
                return true;
            }
            return false;
        }
        if event.keyCode() == keys::SPACE
            && flags.contains(NSEventModifierFlags::Shift)
            && !self.ivars().session.borrow().is_composing()
        {
            s.full_width.set(!s.full_width.get());
            self.notify(client, if s.full_width.get() { "全" } else { "半" });
            return true;
        }
        let Some(key) = keys::translate(event, settings.shift_lowercase, settings.caps_toggle) else {
            return false;
        };
        // Caps Lock 燈亮著時放行會打出相反的大小寫，要自己送
        let key = match key {
            Key::Letter { c, .. } if settings.caps_toggle && s.caps.get() => Key::Letter { c, native: false },
            key => key,
        };
        let table = s.table.borrow().clone();
        let outcome = {
            let mut session = self.ivars().session.borrow_mut();
            session.full_width = s.full_width.get();
            session.press(&table, key)
        };
        if outcome.handled {
            self.apply(client, outcome);
            return true;
        }
        false
    }

    fn apply(&self, client: &AnyObject, outcome: Outcome) {
        let s = shared();
        match outcome.command {
            Some(Command::Lang(lang)) => s.set_lang(lang),
            Some(Command::ToggleHints) => s.hints.set(!s.hints.get()),
            None => {}
        }
        self.write(client, outcome.commit.as_deref());
        if let Some(Command::Lang(_)) = outcome.command {
            self.notify(client, s.lang.get().glyph());
        }
    }

    fn insert(&self, client: &AnyObject, text: &str) {
        self.ivars().marked.set(false); // 送出的文字會取代組字中的文字
        let none = NSRange::new(NSNotFound as usize, 0);
        let _: () = unsafe { msg_send![client, insertText: &*NSString::from_str(text), replacementRange: none] };
    }

    /// 把「要送出的文字」與「新的組字內容」寫進文件，並更新候選窗。
    fn write(&self, client: &AnyObject, commit: Option<&str>) {
        if let Some(text) = commit {
            self.insert(client, text);
        }
        let code = self.ivars().session.borrow().display();
        if !code.is_empty() || self.ivars().marked.get() {
            self.ivars().marked.set(!code.is_empty());
            let end = NSRange::new(code.encode_utf16().count(), 0);
            let none = NSRange::new(NSNotFound as usize, 0);
            let text = NSString::from_str(&code);
            let _: () = unsafe {
                msg_send![client, setMarkedText: &*text, selectionRange: end, replacementRange: none]
            };
        }
        self.show(client);
    }

    fn model(&self) -> Model {
        let s = shared();
        let table = s.table.borrow().clone();
        let session = self.ivars().session.borrow();
        let phonetics = s.settings.get().show_phonetics;
        let rows = session.page_items().iter().map(|c| Row {
            text: c.text.clone(),
            hint: session.hint(&table, c, s.hints.get(), phonetics),
        });
        Model {
            rows: rows.collect(),
            selected: session.selected() % PAGE,
            page: session.page(),
            pages: session.page_count(),
            font_size: s.settings.get().font_size.into(),
            notice: None,
        }
    }

    fn show(&self, client: &AnyObject) {
        let model = self.model();
        if model.rows.is_empty() {
            hide_panel();
        } else {
            self.present(client, model);
        }
    }

    fn present(&self, client: &AnyObject, model: Model) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let s = shared();
        s.active.replace(Some(Weak::from_retained(&self.retain())));
        let panel = s.panel.borrow_mut().get_or_insert_with(|| Rc::new(Panel::new(mtm, Box::new(clicked)))).clone();
        let mut caret = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let level: i32 = unsafe {
            let _: Option<Retained<AnyObject>> =
                msg_send![client, attributesForCharacterIndex: 0usize, lineHeightRectangle: &mut caret];
            msg_send![client, windowLevel]
        };
        if caret.origin == NSPoint::new(0.0, 0.0) {
            caret.origin = NSEvent::mouseLocation(); // 應用程式沒有提供游標位置
        }
        panel.show(mtm, model, caret, level as NSInteger);
    }

    /// 在游標旁短暫顯示一個字（中、英、全、半）。
    fn notify(&self, client: &AnyObject, text: &'static str) {
        thread_local!(static LATEST: Cell<u32> = const { Cell::new(0) });
        if self.ivars().session.borrow().is_composing() {
            return; // 不可蓋掉候選字
        }
        let font_size = shared().settings.get().font_size.into();
        self.present(client, Model { notice: Some(text), font_size, ..Model::default() });
        let id = LATEST.get().wrapping_add(1);
        LATEST.set(id);
        let hide = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
            let composing = shared().controller().is_some_and(|c| c.ivars().session.borrow().is_composing());
            if LATEST.get() == id && !composing {
                hide_panel();
            }
        });
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.8, false, &hide) };
    }

    /// 放棄組字並清掉畫面上的字根。
    fn cancel(&self, client: Option<&AnyObject>) {
        self.ivars().shift_tap.set(None);
        self.ivars().session.borrow_mut().reset();
        match client {
            Some(client) if self.ivars().marked.get() => self.write(client, None),
            _ => {
                self.ivars().marked.set(false);
                hide_panel();
            }
        }
    }

    fn activate(&self, client: Option<&AnyObject>) {
        let s = shared();
        s.caps.set(NSEvent::modifierFlags_class().contains(NSEventModifierFlags::CapsLock));
        if let Some(client) = client {
            // 字根以美式鍵盤為準，不受使用者其他鍵盤配置影響
            let layout = NSString::from_str("com.apple.keylayout.ABC");
            let _: () = unsafe { msg_send![client, overrideKeyboardWithKeyboardNamed: &*layout] };
        }
        if s.table.borrow().is_empty() && !s.asked_for_table.replace(true) {
            // 等啟用流程結束再問，否則會卡住正要輸入的程式
            let ask = RcBlock::new(|_timer: std::ptr::NonNull<NSTimer>| {
                if alert("還沒有字根表", "請選擇 liu-uni.tab 或 .cin 檔。之後也可以從輸入法選單匯入。", &["選擇檔案…", "稍後"]) {
                    import();
                }
            });
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.5, false, &ask) };
        }
    }

    pub fn run(&self, action: Action) {
        let s = shared();
        match action {
            Action::Toggle => {
                s.flip();
                if let Some(client) = self.client_object() {
                    self.mode_changed(&client);
                }
            }
            Action::Lang(lang) => s.set_lang(lang),
            Action::FullWidth => s.full_width.set(!s.full_width.get()),
            Action::Set(switch, on) => s.set_switch(switch, on),
            Action::FontSize(size) => s.set_font_size(size),
            Action::Import => later(import),
            Action::Reimport => later(|| {
                if let Some(path) = files::last_source() {
                    report(&files::import(&path));
                }
            }),
            Action::UserDict => {
                let path = files::user_dict();
                if !path.exists() {
                    let _ = std::fs::write(&path, "# 每行：字碼 空白 字詞。存檔後從輸入法選單選「重新匯入」。\n");
                }
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }
    }

    fn client_object(&self) -> Option<Retained<AnyObject>> {
        unsafe { msg_send![self, client] }
    }

    fn choose(&self, n: usize) {
        let table = shared().table.borrow().clone();
        let outcome = self.ivars().session.borrow_mut().choose(&table, n);
        if let Some(client) = self.client_object() {
            self.apply(&client, outcome);
        }
    }
}

impl Shared {
    pub fn controller(&self) -> Option<Retained<Controller>> {
        self.active.borrow().as_ref()?.load()
    }
}

fn clicked(n: usize) {
    if let Some(c) = shared().controller() {
        c.choose(n);
    }
}

fn hide_panel() {
    let panel = shared().panel.borrow().clone();
    if let Some(p) = panel {
        p.hide();
    }
}

/// 選單關閉後才開視窗
fn later(f: fn()) {
    let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| f());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, false, &block) };
}

/// 回傳是否按了第一個按鈕。
fn alert(title: &str, text: &str, buttons: &[&str]) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    for b in buttons {
        alert.addButtonWithTitle(&NSString::from_str(b));
    }
    to_front(mtm);
    alert.runModal() == NSAlertFirstButtonReturn
}

#[allow(deprecated)] // 新的 activate() 要 macOS 14，而且背景程式不一定會到前面
fn to_front(mtm: MainThreadMarker) {
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

fn report(result: &Result<Vec<String>, String>) -> bool {
    match result {
        Ok(lines) => {
            shared().reload_table();
            alert("匯入完成", &lines.join("\n"), &["好"]);
            true
        }
        Err(e) => !alert("無法匯入", e, &["重新選擇", "取消"]),
    }
}

/// 選檔匯入，選到能用或取消為止。
fn import() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    loop {
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setMessage(Some(&NSString::from_str("選擇字根表：liu-uni.tab 或 .cin")));
        to_front(mtm);
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let path = panel.URLs().firstObject().and_then(|u| u.path());
        let Some(path) = path else { return };
        if report(&files::import(path.to_string().as_ref())) {
            return;
        }
    }
}

const HELP: &str = "\
用法：
  Ushiamy                    以輸入法身分執行（由系統啟動）
  Ushiamy install [--select] 登錄並啟用輸入法
  Ushiamy import <檔案>      匯入 liu-uni.tab 或 .cin
  Ushiamy status             顯示系統登錄的狀態";

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => return serve(),
        ["install"] => input_source::install(false),
        ["install", "--select"] => input_source::install(true),
        ["import", path] => files::import(path.as_ref()).map(|lines| println!("{}", lines.join("\n"))),
        ["status"] => {
            println!("{}", input_source::describe().join("\n"));
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("失敗：{e}");
        std::process::exit(1);
    }
}

fn serve() {
    let mtm = MainThreadMarker::new().expect("主執行緒");
    let _ = Controller::class(); // 先登錄類別，IMKServer 才能用名稱找到它
    let bundle = NSBundle::mainBundle();
    let name = bundle
        .objectForInfoDictionaryKey(&NSString::from_str("InputMethodConnectionName"))
        .and_then(|v| v.downcast::<NSString>().ok());
    let (Some(name), Some(id)) = (name, bundle.bundleIdentifier()) else {
        println!("{HELP}");
        return;
    };
    let server = unsafe { IMKServer::initWithName_bundleIdentifier(IMKServer::alloc(), Some(&name), Some(&id)) };
    if server.is_none() {
        eprintln!("無法建立輸入法服務");
        std::process::exit(1);
    }
    NSApplication::sharedApplication(mtm).run();
}
