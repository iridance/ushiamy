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
    use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::*;
    use objc2_foundation::*;
    use std::cell::Cell;
    use ushiamy_mac::bubble::Bubble;
    use ushiamy_mac::controller::Controller;
    use ushiamy_mac::panel::{Model, Panel, Row};
    use ushiamy_mac::{files, state::shared};
    use ushiamy_engine::Lang;
    use ushiamy_shared::Switch;

    /// 用真正的文字元件當文件，取代文字與游標的行為才會和應用程式相同
    /// 第二項為 true 時像瀏覽器：只給游標前 20 個字，不提供錯詞的位置與文件長度。第三項是接下來幾次讀不到文字
    struct Document(Retained<NSTextView>, Cell<bool>, Cell<u32>);

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "UshiamyTestClient"]
        #[ivars = Document]
        struct Client;

        impl Client {
            #[unsafe(method(insertText:replacementRange:))]
            fn insert(&self, text: &NSString, range: NSRange) {
                let _: () = unsafe { msg_send![&*self.ivars().0, insertText: text, replacementRange: range] };
            }

            #[unsafe(method(setMarkedText:selectionRange:replacementRange:))]
            fn mark(&self, text: &NSString, selection: NSRange, range: NSRange) {
                let _: () = unsafe {
                    msg_send![&*self.ivars().0, setMarkedText: text, selectedRange: selection, replacementRange: range]
                };
            }

            #[unsafe(method(selectedRange))]
            fn selected_range(&self) -> NSRange {
                NSTextInputClient::selectedRange(&*self.ivars().0)
            }

            #[unsafe(method(length))]
            fn length(&self) -> isize {
                if self.ivars().1.get() { 0 } else { self.ivars().0.string().length() as isize }
            }

            #[unsafe(method_id(attributedSubstringFromRange:))]
            fn substring(&self, range: NSRange) -> Option<Retained<NSAttributedString>> {
                let Document(view, browser, misses) = self.ivars();
                let text = view.string();
                let missed = misses.get() > 0;
                misses.set(misses.get().saturating_sub(1));
                let far = browser.get() && range.location + 20 < NSTextInputClient::selectedRange(&**view).location;
                (!missed && !far && range.location + range.length <= text.length())
                    .then(|| NSAttributedString::from_nsstring(&text.substringWithRange(range)))
            }

            #[unsafe(method(firstRectForCharacterRange:actualRange:))]
            fn first_rect(&self, range: NSRange, _actual: *mut NSRange) -> NSRect {
                if self.ivars().1.get() {
                    return NSRect::new(NSPoint::new(6.9e-310, 6.9e-310), NSSize::new(2.2e-314, 1.5e-322));
                }
                NSRect::new(NSPoint::new(200.0 + 18.0 * range.location as f64, 400.0), NSSize::new(36.0, 20.0))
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
        fn new(mtm: MainThreadMarker) -> Retained<Client> {
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 200.0));
            let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
            let this: Allocated<Client> = Client::alloc();
            unsafe { msg_send![super(this.set_ivars(Document(view, Cell::new(false), Cell::new(0)))), init] }
        }

        fn set(&self, text: &str) {
            let view = &self.ivars().0;
            view.setString(&NSString::from_str(text));
            self.select(text.encode_utf16().count(), 0);
        }

        fn select(&self, at: usize, length: usize) {
            self.ivars().0.setSelectedRange(NSRange::new(at, length));
        }

        /// 應用程式自己處理的按鍵
        fn native(&self, text: &str) {
            let view = &self.ivars().0;
            match text {
                "\u{7f}" => unsafe { msg_send![&**view, deleteBackward: None::<&AnyObject>] },
                "\r" => unsafe { msg_send![&**view, insertNewline: None::<&AnyObject>] },
                _ => {
                    let none = NSRange::new(NSNotFound as usize, 0);
                    unsafe { msg_send![&**view, insertText: &*NSString::from_str(text), replacementRange: none] }
                }
            }
        }

        /// 文件內容，組字中的文字放在 [] 裡
        fn content(&self) -> String {
            let view = &self.ivars().0;
            let text = view.string().to_string();
            let marked: NSRange = unsafe { msg_send![&**view, markedRange] };
            if marked.location == NSNotFound as usize || marked.length == 0 {
                return text;
            }
            let all: Vec<u16> = text.encode_utf16().collect();
            let (from, to) = (marked.location, marked.location + marked.length);
            let part = |r: &[u16]| String::from_utf16_lossy(r);
            format!("{}[{}]{}", part(&all[..from]), part(&all[from..to]), part(&all[to..]))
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
                self.client.native(&text);
            }
        }

        fn typing(&self, keys: &str) {
            keys.chars().for_each(|c| self.key(c, NONE));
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
            let got = self.client.content();
            self.client.set("");
            self.check(name, got.as_str(), want);
        }

        fn activate(&self) {
            let _: () = unsafe { msg_send![&*self.controller, activateServer: &*self.client] };
        }

        /// 換到新的輸入位置，文件裡已經有 `text`
        fn open(&self, text: &str) {
            self.client.set(text);
            self.activate();
        }

        /// 停頓一下，檢查出現的提示
        fn tip(&self, name: &str, want: Option<&str>) {
            pause();
            self.check(name, shared().proofread.shown().as_deref(), want);
        }

        fn caret(&self, name: &str, want: usize) {
            let range = NSTextInputClient::selectedRange(&*self.client.ivars().0);
            self.check(name, (range.location, range.length), (want, 0));
        }
    }

    fn panel_visible() -> bool {
        shared().panel.borrow().as_ref().is_some_and(|p| p.is_visible())
    }

    /// 比測試用的停頓時間（0.1 秒）與查看游標的間隔（0.2 秒）加起來長
    fn pause() {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.5));
    }

    /// 錯字修正：「己經」應為「已經」
    fn proofread(app: &App) {
        const TIP: Option<&str> = Some("己經 → 已經");
        app.open("");
        app.typing("c d e ");
        app.tip("停頓後提示", TIP);
        app.typing(" ");
        app.check("套用後收起提示", shared().proofread.shown(), None);
        app.caret("套用後游標回到原位", 3);
        app.tip("改好後不再提示", None);
        app.expect("空白鍵套用", "已經了");

        app.open("");
        app.typing("c d ");
        pause();
        app.typing(" e ");
        app.expect("套用後接著打字", "已經了");

        app.open("");
        app.typing("c d ");
        for n in 1..=3 {
            app.tip(&format!("略過後再提示，第 {n} 次"), TIP);
            app.typing("e");
            app.check("打字就收起提示", shared().proofread.shown(), None);
            app.typing(" ");
        }
        app.tip("同一處最多提示三次", None);

        app.open("前面的字");
        app.typing("c d ");
        app.client.select(2, 0);
        app.tip("游標移走後仍檢查", TIP);
        app.client.select(3, 0);
        app.tip("再移動時重新提示", TIP);
        app.typing(" ");
        app.caret("套用別處的錯字，游標不動", 3);
        app.expect("套用別處的錯字", "前面的字已經");

        app.open("");
        app.typing("c d \r");
        app.tip("剛換行時先不提示", None);
        app.typing("e ");
        app.tip("換行後接著打字就提示", TIP);
        app.typing(" ");
        app.caret("換行後套用，游標回到原位", 4);
        app.expect("換行後套用", "已經\n了");

        app.open("");
        app.typing("c d e \u{7f}");
        app.tip("刪字後仍檢查", TIP);
        app.client.select(0, 1);
        app.tip("選取文字時不提示", None);

        app.open("");
        app.typing("c d ");
        pause();
        app.client.set("換掉了");
        app.typing(" ");
        app.expect("文字變了就照常輸入空白", "換掉了 ");

        app.open("");
        app.typing("c d , c d ");
        pause();
        app.typing(" ");
        app.tip("依序提示下一個", TIP);
        let click = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown, NSPoint::new(5.0, 5.0), NONE, 0.0, 0, None, 0, 1, 1.0,
        ).expect("建立事件");
        let bubble = shared().proofread.bubble().expect("氣泡");
        bubble.view().mouseDown(&click);
        app.expect("點氣泡套用", "已經，已經");

        // 瀏覽器：前面已經有很多文字
        let Document(_, browser, misses) = app.client.ivars();
        browser.set(true);
        let long = "這是原本就有的文字。".repeat(30);
        app.open(&long);
        app.typing("c d e ");
        app.tip("瀏覽器也提示", TIP);
        let frame = shared().proofread.bubble().expect("氣泡").frame();
        app.check("沒有錯詞位置時顯示在游標旁", (frame.origin.x - 100.0).abs() < 100.0 && frame.origin.y == 421.0, true);
        for n in 2..=3 {
            app.typing("e ");
            app.tip(&format!("瀏覽器略過後再提示，第 {n} 次"), TIP);
        }
        app.typing(" ");
        app.expect("瀏覽器套用", &format!("{long}已經了了了"));
        app.open("");
        app.typing("c d ");
        misses.set(2);
        app.tip("暫時讀不到時會再試", TIP);
        browser.set(false);
        app.client.set("");

        app.open("");
        app.typing("c d ");
        pause();
        app.typing("\u{1b}");
        app.check("Esc 收起提示", shared().proofread.shown(), None);
        app.typing("e c d ");
        app.tip("Esc 之後不再提示這個詞", None);
        app.expect("Esc 不影響文字", "己經了己經");
    }

    fn user_words(app: &App) {
        let file = files::user_dict();
        std::fs::write(&file, "zz 新詞\n").expect("自訂詞");
        app.open("");
        app.typing("zz ");
        app.expect("自訂詞存檔後切換視窗就生效", "新詞");
        std::fs::write(&file, "zz 另一個詞\n").expect("自訂詞");
        app.activate();
        app.typing("zz ");
        app.expect("刪掉的自訂詞不再出現", "另一個詞");

        // 0.4.0 以前：自訂詞編進字根表，source.txt 只有一行
        let cin = files::root().join("test.cin");
        let old = ushiamy_engine::source::compile_cin(&cin, "zy 舊詞", &[]).expect("舊字根表");
        old.write(&files::tables()).expect("寫入");
        std::fs::write(files::root().join("source.txt"), cin.to_string_lossy().as_bytes()).expect("寫入");
        files::separate_words();
        shared().reload_table();
        app.typing("zy1");
        app.check("升級後清掉編進去的自訂詞", app.client.content().contains("舊詞"), false);
        app.typing("\u{1b}");
        app.client.set("");
    }

    fn shot(view: &NSView, dir: &str, name: &str) {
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
                shot(panel.view(), dir, &format!("{name}-{theme}"));
                panel.hide();
            }
            let bubble = Bubble::new(mtm, Box::new(|| {}));
            bubble.show(mtm, "己經 → 已經".into(), 18.0, at, 0);
            shot(bubble.view(), dir, &format!("bubble-{theme}"));
            bubble.hide();
        }
    }

    pub fn main() {
        let mtm = MainThreadMarker::new().expect("主執行緒");
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        let home = std::env::temp_dir().join(format!("ushiamy-test-{}", std::process::id()));
        std::fs::create_dir_all(&home).expect("暫存目錄");
        unsafe { std::env::set_var("USHIAMY_HOME", &home) }; // 還沒有其他執行緒
        let cin = home.join("test.cin");
        std::fs::write(&cin, "%chardef begin\na 對\na 錯\nna 測\nnab 試\nab 測\nc 己\nd 經\ne 了\n, ，\n,, 「\n%chardef end\n").expect("字根表");
        let report = files::import(&cin).expect("匯入");
        println!("{}", report.join("\n"));

        println!("建立 controller");
        let client = Client::new(mtm);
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
        shared().set_switch(Switch::ShiftLowercase, false);
        shared().set_switch(Switch::Proofread, false);
        app.activate();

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

        // 中英由系統切到 ABC；燈亮代表長按鎖定大寫，照一般鍵盤規則
        app.flags.set(CAPS);
        app.typing("ab");
        app.key('c', SHIFT);
        app.expect("鎖定大寫時直接出英文", "ABc");
        app.flags.set(NONE);

        app.key(' ', SHIFT);
        app.key('1', NONE);
        app.expect("全形", "１");
        app.key(' ', SHIFT);

        app.typing("na");
        let _: () = unsafe { msg_send![&*app.controller, commitComposition: &*app.client] };
        app.expect("中斷組字時清掉字根", "");
        app.check("中斷後收起候選窗", panel_visible(), false);

        let menu = || -> Retained<NSMenu> {
            let menu: Option<Retained<NSMenu>> = unsafe { msg_send![&*app.controller, menu] };
            menu.expect("選單")
        };
        let titles = || menu().itemArray().iter().map(|i| i.title().to_string()).collect::<Vec<_>>().join("|");
        let pick = |title: &str| {
            let item = menu().itemWithTitle(&NSString::from_str(title)).expect("選單項目");
            let _: () = unsafe { msg_send![&*app.controller, menuPicked: &*item] };
        };
        let checked = |title: &str| {
            menu().itemWithTitle(&NSString::from_str(title)).expect("選單項目").state() == NSControlStateValueOn
        };
        // 和 Windows 版的右鍵選單相同，子選單改成小標題
        let all = format!(
            "繁體中文|簡體中文|打繁出簡|日文||全形（Shift+空白鍵）|SHIFT輸出|大寫英文 (A)|小寫英文 (a)||\
             候選字大小|小|中|大|特大|提示字碼|簡碼|注音||\
             錯字修正 (beta)|顯示提示（空白鍵）|停 0.3 秒|停 0.5 秒|停 0.8 秒||編輯自訂詞…|匯入字根表…||版本 {}",
            env!("CARGO_PKG_VERSION"),
        );
        app.check("選單內容", titles(), all.clone());
        // 沒有動作的項目由系統顯示成灰色
        let usable = |title: &str| menu().itemWithTitle(&NSString::from_str(title)).expect("選單項目").action().is_some();
        app.check("沒匯入的呈灰色", ["繁體中文", "日文", "注音"].map(usable), [true, false, false]);
        pick("小寫英文 (a)");
        app.check("選單可改設定", shared().settings.get().shift_lowercase, true);
        app.check("選單顯示勾選", checked("小寫英文 (a)"), true);
        pick("大寫英文 (A)");
        app.check("選單可改回來", shared().settings.get().shift_lowercase, false);
        let hints = shared().hints.get();
        app.typing(",,sp");
        app.expect("簡碼指令不輸出文字", "");
        app.check("指令改變後選單跟著變", (shared().hints.get(), checked("簡碼")), (!hints, !hints));

        app.open("");
        app.typing("c d ");
        app.tip("關閉時不提示", None);
        pick("顯示提示（空白鍵）");
        pick("停 0.3 秒");
        app.check("選單可改停頓時間", (shared().settings.get().proofread_delay, checked("停 0.3 秒")), (300, true));
        shared().set_proofread_delay(100);
        proofread(&app);
        pick("顯示提示（空白鍵）");
        app.open("");
        user_words(&app);

        // 選單開著時多了一種字根表，原本的項目仍要對到同一個動作
        let old = menu().itemWithTitle(&NSString::from_str("特大")).expect("選單項目");
        let tables = files::tables();
        std::fs::copy(tables.join(Lang::Traditional.file_name()), tables.join(Lang::Japanese.file_name())).expect("複製");
        let _: () = unsafe { msg_send![&*app.controller, menuPicked: &*old] };
        app.check("內容改變後項目不會對錯", shared().settings.get().font_size, 28);
        app.check("匯入後就能選", (titles(), usable("日文")), (all, true));
        pick("日文");
        app.check("選單可切換模式", shared().lang.get(), Lang::Japanese);

        if let Ok(dir) = std::env::var("USHIAMY_SHOTS") {
            screenshots(mtm, &dir);
        }
        let _ = std::fs::remove_dir_all(&home); // 剛才自己建立的
        println!("{} 項失敗", app.failures.get());
        std::process::exit((app.failures.get() > 0).into());
    }
}
