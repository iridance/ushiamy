//! 用假的應用程式接收輸入法的結果，送入按鍵事件並檢查文件內容。
//! 設定 `USHIAMY_SHOTS=<目錄>` 時另存候選窗截圖。

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // 顯示 Objective-C 例外的內容，否則只會看到「aborting」
    if let Err(e) = objc2::exception::catch(std::panic::AssertUnwindSafe(mac::main)) {
        println!("FAIL 例外：{e:?}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
    use objc2_app_kit::*;
    use objc2_foundation::*;
    use std::cell::{Cell, RefCell};
    use ushiamy_mac::controller::Controller;
    use ushiamy_mac::panel::{Model, Panel, Row};
    use ushiamy_mac::{files, state::shared};
    use ushiamy_shared::Switch;

    #[derive(Default)]
    struct Document {
        text: RefCell<String>,
        marked: RefCell<String>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "UshiamyTestClient"]
        #[ivars = Document]
        struct Client;

        impl Client {
            #[unsafe(method(insertText:replacementRange:))]
            fn insert(&self, text: &NSString, _range: NSRange) {
                self.ivars().marked.borrow_mut().clear();
                self.ivars().text.borrow_mut().push_str(&text.to_string());
            }

            #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
            fn mark(&self, text: &NSString, _selection: NSRange, _range: NSRange) {
                self.ivars().marked.replace(text.to_string());
            }

            #[unsafe(method_id(attributesForCharacterIndex:lineHeightRectangle:))]
            fn attributes(&self, _index: usize, rect: *mut NSRect) -> Option<Retained<AnyObject>> {
                unsafe { *rect = NSRect::new(NSPoint::new(200.0, 400.0), NSSize::new(1.0, 20.0)) };
                None
            }

            #[unsafe(method(windowLevel))]
            fn window_level(&self) -> i32 {
                0
            }

            #[unsafe(method(overrideKeyboardWithKeyboardNamed:))]
            fn keyboard(&self, _name: &NSString) {}
        }
    );

    impl Client {
        fn new() -> Retained<Client> {
            let this: Allocated<Client> = Client::alloc();
            unsafe { msg_send![super(this.set_ivars(Document::default())), init] }
        }
    }

    const SHIFT: NSEventModifierFlags = NSEventModifierFlags::Shift;
    const CAPS: NSEventModifierFlags = NSEventModifierFlags::CapsLock;
    const NONE: NSEventModifierFlags = NSEventModifierFlags(0);

    struct App {
        client: Retained<Client>,
        controller: Retained<Controller>,
        flags: Cell<NSEventModifierFlags>,
        failures: Cell<u32>,
    }

    impl App {
        fn event(&self, kind: NSEventType, flags: NSEventModifierFlags, text: &str, plain: &str, code: u16) -> bool {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, NSPoint::new(0.0, 0.0), flags, 0.0, 0, None,
                &NSString::from_str(text), &NSString::from_str(plain), false, code,
            ).expect("建立事件");
            unsafe { msg_send![&*self.controller, handleEvent: &*event, client: &*self.client] }
        }

        /// 輸入法不處理時，像真正的應用程式一樣自己插入文字。
        fn key(&self, c: char, extra: NSEventModifierFlags) {
            let flags = self.flags.get() | extra;
            let code = match c {
                ' ' => 49,
                '\r' => 36,
                '\u{7f}' => 51,
                '\u{1b}' => 53,
                _ => 0, // 其他鍵只看字元
            };
            let plain = if extra.contains(SHIFT) { c.to_ascii_uppercase() } else { c };
            // Shift 反轉 Caps Lock 的大小寫
            let text = match (flags.contains(CAPS), extra.contains(SHIFT)) {
                (true, false) => plain.to_ascii_uppercase(),
                (true, true) => plain.to_ascii_lowercase(),
                _ => plain,
            };
            let (text, plain) = (text.to_string(), plain.to_string());
            if !self.event(NSEventType::KeyDown, flags, &text, &plain, code) && !extra.contains(NSEventModifierFlags::Command) {
                self.client.ivars().text.borrow_mut().push_str(&text);
            }
        }

        fn typing(&self, keys: &str) {
            keys.chars().for_each(|c| self.key(c, NONE));
        }

        fn flags_changed(&self, flags: NSEventModifierFlags, code: u16) {
            self.flags.set(flags);
            let handled = self.event(NSEventType::FlagsChanged, flags, "", "", code);
            self.check("修飾鍵不攔截", handled, false);
        }

        fn check<T: PartialEq + std::fmt::Debug>(&self, name: &str, got: T, want: T) {
            if got == want {
                println!("ok   {name}");
            } else {
                println!("FAIL {name}：得到 {got:?}，應為 {want:?}");
                self.failures.set(self.failures.get() + 1);
            }
        }

        /// 比對文件內容（組字中的文字放在 [] 裡），然後清空。
        fn expect(&self, name: &str, want: &str) {
            let doc = self.client.ivars();
            let marked = doc.marked.borrow().clone();
            let mut got = doc.text.take();
            if !marked.is_empty() {
                got += &format!("[{marked}]");
            }
            self.check(name, got.as_str(), want);
        }
    }

    fn panel_visible() -> bool {
        shared().panel.borrow().as_ref().is_some_and(|p| p.is_visible())
    }

    fn shot(panel: &Panel, dir: &str, name: &str) {
        let view = panel.view();
        let rep = view.bitmapImageRepForCachingDisplayInRect(view.bounds()).expect("點陣圖");
        view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &rep);
        let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
        std::fs::write(format!("{dir}/{name}.png"), png.expect("PNG").to_vec()).expect("寫入截圖");
    }

    fn screenshots(mtm: MainThreadMarker, dir: &str) {
        std::fs::create_dir_all(dir).expect("截圖目錄");
        let row = |text: &str, hint: &str| Row { text: text.into(), hint: hint.into() };
        let rows = vec![row("測", ""), row("試", "NA"), row("蝦米", "NAB"), row("字", "ㄗˋ")];
        let list = Model { rows, selected: 1, pages: 3, font_size: 18.0, ..Model::default() };
        let notice = Model { notice: Some("中"), font_size: 18.0, ..Model::default() };
        let at = NSRect::new(NSPoint::new(200.0, 400.0), NSSize::new(1.0, 20.0));
        for (theme, id) in unsafe { [("light", NSAppearanceNameAqua), ("dark", NSAppearanceNameDarkAqua)] } {
            NSApplication::sharedApplication(mtm).setAppearance(NSAppearance::appearanceNamed(id).as_deref());
            for (name, model) in [("list", &list), ("notice", &notice)] {
                let panel = Panel::new(mtm, Box::new(|_| {}));
                panel.show(mtm, model.clone(), at, 0);
                shot(&panel, dir, &format!("{name}-{theme}"));
                panel.hide();
            }
        }
    }

    pub fn main() {
        let mtm = MainThreadMarker::new().expect("主執行緒");
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        let home = std::env::temp_dir().join(format!("ushiamy-test-{}", std::process::id()));
        std::fs::create_dir_all(&home).expect("暫存目錄");
        unsafe { std::env::set_var("USHIAMY_HOME", &home) }; // 還沒有其他執行緒
        let cin = home.join("test.cin");
        std::fs::write(&cin, "%chardef begin\na 對\na 錯\nna 測\nnab 試\nab 測\n%chardef end\n").expect("字根表");
        let report = files::import(&cin).expect("匯入");
        println!("{}", report.join("\n"));

        println!("建立 controller");
        let client = Client::new();
        let controller: Option<Retained<Controller>> = unsafe {
            msg_send![Controller::alloc(), initWithServer: None::<&AnyObject>, delegate: None::<&AnyObject>, client: None::<&AnyObject>] // IMKit 只收自己的代理物件
        };
        let app = App {
            client,
            controller: controller.expect("建立 controller"),
            flags: Cell::new(NONE),
            failures: Cell::new(0),
        };
        println!("設定");
        // 不受這台電腦目前設定影響
        for (switch, on) in [(Switch::CapsToggle, true), (Switch::DefaultChinese, true), (Switch::ShiftLowercase, false)] {
            shared().set_switch(switch, on);
        }
        let _: () = unsafe { msg_send![&*app.controller, activateServer: &*app.client] };

        app.typing("na");
        app.check("顯示候選窗", panel_visible(), true);
        app.expect("組字中", "[na]");
        app.typing(" ");
        app.expect("空白鍵送出首選", "測");
        app.check("送出後收起候選窗", panel_visible(), false);
        app.typing("a1");
        app.expect("數字選字", "錯");
        app.typing("nab\u{7f}\u{7f}\u{7f}");
        app.expect("退格清空組字", "");
        app.typing("na\u{1b}");
        app.expect("Esc 取消", "");
        app.typing("keyboard\r");
        app.expect("Enter 送出英文", "keyboard");
        app.key('a', SHIFT);
        app.expect("Shift+字母輸出大寫", "A");
        shared().set_switch(Switch::ShiftLowercase, true);
        app.key('a', SHIFT);
        app.expect("Shift+字母輸出小寫", "a");
        shared().set_switch(Switch::ShiftLowercase, false);
        app.key('c', NSEventModifierFlags::Command);
        app.expect("Command 快速鍵不攔截", "");

        // 平常由系統切到 ABC；燈亮代表長按鎖定大寫，照一般鍵盤規則
        app.flags_changed(CAPS, 57);
        app.typing("ab");
        app.key('c', SHIFT);
        app.expect("鎖定大寫時直接出英文", "ABc");
        app.flags_changed(NONE, 57);
        app.flags_changed(SHIFT, 56);
        app.flags_changed(NONE, 56);
        app.typing("na ");
        app.expect("選 Caps Lock 時單按 Shift 不切換", "測");

        shared().set_switch(Switch::CapsToggle, false);
        app.flags_changed(SHIFT, 56);
        app.flags_changed(NONE, 56);
        app.typing("na ");
        app.expect("單按 Shift 切到英文", "na ");
        app.flags_changed(SHIFT, 60);
        app.flags_changed(NONE, 60);
        app.typing("na ");
        app.expect("右 Shift 切回中文", "測");
        app.flags_changed(SHIFT, 56);
        app.key('b', SHIFT);
        app.flags_changed(NONE, 56);
        app.typing("na ");
        app.expect("Shift+字母不算單按", "B測");
        app.key(' ', SHIFT);
        app.key('1', NONE);
        app.expect("全形", "１");
        app.key(' ', SHIFT);

        app.typing("na");
        let _: () = unsafe { msg_send![&*app.controller, commitComposition: &*app.client] };
        app.expect("中斷組字時清掉字根", "");
        app.check("中斷後收起候選窗", panel_visible(), false);

        let menu: Option<Retained<NSMenu>> = unsafe { msg_send![&*app.controller, menu] };
        let menu = menu.expect("選單");
        let item = menu.itemWithTitle(&NSString::from_str("英文")).expect("選單項目");
        let _: () = unsafe { msg_send![&*app.controller, menuPicked: &*item] };
        app.check("選單可改設定", shared().settings.get().default_chinese, false);
        app.check("改預設模式不影響目前狀態", shared().is_chinese(), true);
        shared().flip();
        shared().set_switch(Switch::CapsToggle, true);
        app.check("改回 Caps Lock 一定是中文", shared().is_chinese(), true);

        if let Ok(dir) = std::env::var("USHIAMY_SHOTS") {
            screenshots(mtm, &dir);
        }
        let _ = std::fs::remove_dir_all(&home); // 剛才自己建立的
        println!("{} 項失敗", app.failures.get());
        std::process::exit((app.failures.get() > 0).into());
    }
}
