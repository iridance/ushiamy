//! 文字服務本體：接 TSF 事件、驅動引擎、把結果寫回應用程式。
//!
//! 所有呼叫都在同一個 STA 執行緒，但 TSF 會重入：呼叫任何 COM 方法前，
//! 一律先把需要的東西 clone 出來，不可跨呼叫持有 RefCell 借用。

use crate::candidate_ui::{CandidateUi, Snapshot};
use crate::langbar::Button;
use crate::learning::{Learning, is_private};
use crate::window::{CandidateWindow, Model, Row, wide};
use crate::{attribute, guard, keys, tables};
use ushiamy_engine::{Command, Key, Lang, Outcome, Session, Table};
use ushiamy_shared::{GUID_DISPLAY_ATTRIBUTE, Settings, Switch, Words};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo};
use windows_core::{BOOL, ComObject, GUID, IUnknown, IUnknownImpl, Interface, Ref, Result, implement};

const NO_CLIENT: u32 = 0;
/// 測試用 ActivateEx 旗標：呼叫端直接送按鍵，不向 TSF 訂閱（未登錄的輸入法無法訂閱）
const FLAG_DIRECT_KEYS: u32 = 1 << 31;
/// 超過這個時間才放開的 Shift 不算「單按」
const TAP: Duration = Duration::from_millis(500);

#[implement(
    ITfTextInputProcessorEx,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfThreadMgrEventSink,
    ITfTextLayoutSink,
    ITfCompartmentEventSink,
    ITfDisplayAttributeProvider
)]
pub struct Service {
    thread: RefCell<Option<ITfThreadMgr>>,
    client: Cell<u32>,
    settings: Cell<Settings>,
    hints: Cell<bool>,
    lang: Cell<Lang>,
    table: RefCell<Rc<Table>>,
    /// 載入時用的自訂詞檔，用來判斷有沒有改過
    words: RefCell<Option<Words>>,
    session: RefCell<Session>,
    learning: Learning,
    /// 目前組字所在的 context 與 composition
    context: RefCell<Option<ITfContext>>,
    composition: RefCell<Option<ITfComposition>>,
    /// Deactivate 時要解除的訂閱
    sinks: RefCell<Vec<(ITfSource, u32)>>,
    layout_sink: RefCell<Option<(ITfSource, u32)>>,
    attribute: Cell<u32>,
    button: RefCell<Option<ComObject<Button>>>,
    window: RefCell<Option<Rc<CandidateWindow>>>,
    snapshot: Rc<RefCell<Snapshot>>,
    /// (UI element id, 是否由我們自己畫)
    element: Cell<Option<(u32, bool)>>,
    shift_tap: Cell<Option<Instant>>,
    caps_restored: Cell<Option<Instant>>,
}

type Edit = Box<dyn Fn(u32) -> Result<()>>;

#[implement(ITfEditSession)]
struct EditSession(Edit);

impl ITfEditSession_Impl for EditSession_Impl {
    fn DoEditSession(&self, cookie: u32) -> Result<()> {
        guard(|| (self.0)(cookie))
    }
}

fn compartment(owner: &impl Interface, id: &GUID) -> Result<ITfCompartment> {
    unsafe { owner.cast::<ITfCompartmentMgr>()?.GetCompartment(id) }
}

fn compartment_value(owner: &impl Interface, id: &GUID) -> i32 {
    compartment(owner, id)
        .and_then(|c| unsafe { c.GetValue() })
        .and_then(|v| i32::try_from(&v))
        .unwrap_or(0)
}

/// 密碼欄位等不允許輸入法的地方
fn is_disabled(context: &ITfContext) -> bool {
    compartment_value(context, &GUID_COMPARTMENT_KEYBOARD_DISABLED) != 0
        || compartment_value(context, &GUID_COMPARTMENT_EMPTYCONTEXT) != 0
}

impl Service {
    pub fn new() -> Self {
        Service {
            thread: RefCell::default(),
            client: Cell::new(NO_CLIENT),
            settings: Cell::default(),
            hints: Cell::new(true),
            lang: Cell::default(),
            table: RefCell::default(),
            words: RefCell::default(),
            session: RefCell::default(),
            learning: Learning::new(),
            context: RefCell::default(),
            composition: RefCell::default(),
            sinks: RefCell::default(),
            layout_sink: RefCell::default(),
            attribute: Cell::new(0),
            button: RefCell::default(),
            window: RefCell::default(),
            snapshot: Rc::default(),
            element: Cell::default(),
            shift_tap: Cell::default(),
            caps_restored: Cell::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.get()
    }

    pub fn lang(&self) -> Lang {
        self.lang.get()
    }

    pub fn is_open(&self) -> bool {
        let thread = self.thread.borrow().clone();
        thread.is_some_and(|t| compartment_value(&t, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE) != 0)
    }

    pub fn set_open(&self, open: bool) {
        let thread = self.thread.borrow().clone();
        if let Some(c) =
            thread.and_then(|t| compartment(&t, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE).ok())
        {
            let _ = unsafe { c.SetValue(self.client.get(), &VARIANT::from(i32::from(open))) };
        }
    }

    /// 狀態列、組字清理都在 compartment 的 OnChange 統一處理。
    pub fn toggle_open(&self) {
        self.set_open(!self.is_open());
    }

    pub fn set_lang(&self, lang: Lang) {
        // 沒匯入該模式的字根表就維持原狀，否則連切回來的 `,,T` 都打不出來
        self.load_table(lang);
        self.set_open(true);
        self.refresh_button();
    }

    /// 載入字根表與自訂詞；沒有這個模式的字根表時維持原狀。
    fn load_table(&self, lang: Lang) {
        // 先記下版本再讀：讀的時候剛好存檔，下次會再載入
        let words = Words::find();
        let table = tables::load(lang, words.as_ref());
        self.words.replace(words);
        if !table.is_empty() {
            self.lang.set(lang);
            self.table.replace(table);
        }
    }

    /// 改設定並存檔。市集 App 內寫不進登錄檔，這時只在該程式內生效。
    pub fn set_switch(&self, switch: Switch, on: bool) {
        let mut s = self.settings.get();
        s.set(switch, on);
        self.settings.set(s);
        if switch == Switch::ShowHints {
            self.hints.set(on);
        }
        if switch == Switch::Learn && !on {
            self.learning.discard();
        }
        let _ = ushiamy_shared::write(switch.name(), on.into());
    }

    pub fn set_font_size(&self, size: u32) {
        self.settings.set(Settings { font_size: size, ..self.settings.get() });
        let _ = ushiamy_shared::write("FontSize", size);
    }

    /// 目前是否提示簡碼；`,,SP` 可暫時切換，所以不一定和設定相同
    pub fn hints(&self) -> bool {
        self.hints.get()
    }

    pub fn is_full_width(&self) -> bool {
        self.session.borrow().full_width
    }

    pub fn toggle_full_width(&self) {
        let mut session = self.session.borrow_mut();
        session.full_width = !session.full_width;
    }

    fn reload_settings(&self) {
        let new = Settings::load();
        if new.show_hints != self.settings.get().show_hints {
            self.hints.set(new.show_hints);
        }
        self.settings.set(new);
        if !new.learn {
            self.learning.discard();
        }
        // 自訂詞改過就重新載入，不必由使用者套用
        if *self.words.borrow() != Words::find() {
            self.load_table(self.lang.get());
        }
        self.load_learned();
    }

    fn load_learned(&self) {
        if self.settings.get().suggest {
            self.session.borrow_mut().learned = self.learning.learned();
        }
    }

    /// 開始打一個字時重新確認，使用者可能已經在別的程式關掉。
    fn check_learning(&self) {
        let mut s = self.settings.get();
        if s.learn && !Settings::load().learn {
            s.learn = false;
            self.settings.set(s);
            self.learning.discard();
        }
    }

    pub fn save_learned(&self) {
        self.check_learning();
        self.learning.save();
    }

    fn is_learning(&self) -> bool {
        self.settings.get().learn && self.lang.get() == Lang::Traditional
    }

    fn refresh_button(&self) {
        let button = self.button.borrow().clone();
        if let Some(b) = button {
            b.refresh();
        }
    }

    /// 這個鍵是否該由輸入法處理；是的話回傳引擎按鍵。
    fn wanted(&self, context: &ITfContext, wparam: WPARAM, lparam: LPARAM) -> Option<Key> {
        if keys::has_modifier() || !self.is_open() || is_disabled(context) {
            return None;
        }
        let key = keys::translate(wparam, lparam, self.settings.get().shift_lowercase)?;
        let table = self.table.borrow().clone();
        // 詞庫是繁體的，其他模式不建議
        self.session.borrow_mut().suggest = self.settings.get().suggest && self.lang.get() == Lang::Traditional;
        self.session.borrow().would_handle(&table, key).then_some(key)
    }

    /// 沒吃掉的鍵可能移動游標或改動文字，自動完成不可再拿先前的字當前文。
    fn forget_unless_eaten(&self, eaten: bool, wparam: WPARAM) {
        let vk = VIRTUAL_KEY(wparam.0 as u16);
        if eaten || [VK_SHIFT, VK_CAPITAL].contains(&vk) {
            return;
        }
        if vk == VK_BACK && !keys::has_modifier() {
            self.session.borrow_mut().backspace();
            self.learning.backspace();
        } else {
            self.session.borrow_mut().forget();
            self.learning.cut();
        }
    }

    fn is_full_width_toggle(&self, context: &ITfContext, wparam: WPARAM) -> bool {
        wparam.0 as u16 == VK_SPACE.0
            && keys::is_down(VK_SHIFT)
            && !keys::has_modifier()
            && !self.session.borrow().is_composing()
            && self.is_open()
            && !is_disabled(context)
    }

    fn is_caps_toggle(&self, context: &ITfContext, wparam: WPARAM) -> bool {
        wparam.0 as u16 == VK_CAPITAL.0
            && self.settings.get().caps_toggle
            && !keys::is_down(VK_SHIFT)
            && !keys::has_modifier()
            && !is_disabled(context)
    }

    /// 是不是我們自己補送、用來還原大寫鎖定的那一次按鍵
    fn is_own_caps(&self) -> bool {
        keys::is_injected()
            || self.caps_restored.get().is_some_and(|t| t.elapsed() < Duration::from_millis(50))
    }

    fn track_shift(&self, wparam: WPARAM, lparam: LPARAM) {
        if wparam.0 as u16 != VK_SHIFT.0 {
            self.shift_tap.set(None);
        } else if !keys::is_repeat(lparam) && !keys::has_modifier() {
            self.shift_tap.set(Some(Instant::now()));
        }
    }

    fn finish_shift(&self, context: &ITfContext, wparam: WPARAM) {
        if wparam.0 as u16 != VK_SHIFT.0 {
            return;
        }
        let tapped = self.shift_tap.take().is_some_and(|t| t.elapsed() < TAP);
        if tapped && !self.settings.get().caps_toggle && !is_disabled(context) {
            self.toggle_open();
        }
    }

    fn close_element(&self) {
        self.snapshot.replace(Snapshot::default());
        let window = self.window.borrow().clone();
        if let Some(w) = window {
            w.hide();
        }
        let thread = self.thread.borrow().clone();
        if let (Some((id, _)), Some(thread)) = (self.element.take(), thread)
            && let Ok(ui) = thread.cast::<ITfUIElementMgr>()
        {
            let _ = unsafe { ui.EndUIElement(id) };
        }
    }

    fn unwatch_layout(&self) {
        let sink = self.layout_sink.take();
        if let Some((source, cookie)) = sink {
            let _ = unsafe { source.UnadviseSink(cookie) };
        }
    }

    fn model(&self) -> Model {
        let table = self.table.borrow().clone();
        let session = self.session.borrow();
        let phonetics = self.settings.get().show_phonetics;
        let hint = |c| session.hint(&table, c, self.hints.get(), phonetics);
        Model {
            rows: session
                .page_items()
                .iter()
                .map(|c| Row { text: c.text.clone(), hint: hint(c) })
                .collect(),
            selected: session.selected() % ushiamy_engine::PAGE,
            page: session.page(),
            pages: session.page_count(),
            suggestion: session.suggestion().map(String::from),
            font_size: self.settings.get().font_size as f32,
        }
    }
}

impl Service_Impl {
    fn edit(&self, context: &ITfContext, flags: TF_CONTEXT_EDIT_CONTEXT_FLAGS, f: Edit) -> Result<()> {
        let session: ITfEditSession = EditSession(f).into();
        unsafe { context.RequestEditSession(self.client.get(), &session, flags)?.ok() }
    }

    fn apply(&self, context: &ITfContext, outcome: Outcome) -> Result<()> {
        match outcome.command {
            Some(Command::Lang(lang)) => self.set_lang(lang),
            Some(Command::ToggleHints) => self.hints.set(!self.hints.get()),
            None => {}
        }
        if let Some(text) = outcome.commit.as_ref().filter(|_| self.is_learning())
            && self.learning.record(text)
        {
            self.load_learned();
        }
        let code = self.session.borrow().display();
        self.sync(context, outcome.commit, code)
    }

    /// 把「要送出的文字」與「新的組字內容」寫進文件。
    fn sync(&self, context: &ITfContext, commit: Option<String>, code: String) -> Result<()> {
        let (this, ctx) = (self.to_object(), context.clone());
        self.edit(
            context,
            TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
            Box::new(move |ec| {
                if let Some(text) = &commit {
                    this.write_commit(&ctx, ec, text)?;
                }
                this.write_code(&ctx, ec, &code)
            }),
        )
    }

    fn start(&self, context: &ITfContext, ec: u32) -> Result<ITfComposition> {
        unsafe {
            let range = context
                .cast::<ITfInsertAtSelection>()?
                .InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[])?;
            let sink: ITfCompositionSink = self.to_interface();
            context.cast::<ITfContextComposition>()?.StartComposition(ec, &range, &sink)
        }
    }

    fn write_commit(&self, context: &ITfContext, ec: u32, text: &str) -> Result<()> {
        // 先取出再結束，OnCompositionTerminated 才分得出是不是我們自己結束的
        let current = self.composition.take();
        let composition = match current {
            Some(c) => c,
            None => self.start(context, ec)?,
        };
        unsafe {
            let range = composition.GetRange()?;
            let written = range.SetText(ec, 0, &wide(text));
            if let Ok(p) = context.GetProperty(&GUID_PROP_ATTRIBUTE) {
                let _ = p.Clear(ec, &range);
            }
            let _ = move_caret_to_end(context, ec, &range);
            composition.EndComposition(ec)?;
            written
        }
    }

    fn write_code(&self, context: &ITfContext, ec: u32, code: &str) -> Result<()> {
        if code.is_empty() {
            self.unwatch_layout();
            self.close_element();
            self.context.replace(None);
            let old = self.composition.take();
            if let Some(c) = old {
                unsafe {
                    if let Ok(range) = c.GetRange() {
                        let _ = range.SetText(ec, 0, &[]);
                    }
                    c.EndComposition(ec)?;
                }
            }
            return Ok(());
        }
        let current = self.composition.borrow().clone();
        let composition = match current {
            Some(c) => c,
            None => {
                let c = self.start(context, ec)?;
                self.check_learning();
                if self.is_learning()
                    && let Ok(range) = unsafe { c.GetRange() }
                {
                    self.learning.set_private(is_private(context, ec, &range));
                }
                self.composition.replace(Some(c.clone()));
                self.context.replace(Some(context.clone()));
                self.watch_layout(context);
                c
            }
        };
        unsafe {
            let range = composition.GetRange()?;
            let code = wide(code);
            // 只移動選取時字根不變：重寫會讓應用程式重新排版，候選窗可能暫時跳到別處
            let (mut now, mut len) = (vec![0u16; code.len() + 1], 0);
            let same = range.GetText(ec, 0, &mut now, &mut len).is_ok() && now[..len as usize] == code[..];
            if !same {
                range.SetText(ec, 0, &code)?;
                if let Ok(p) = context.GetProperty(&GUID_PROP_ATTRIBUTE) {
                    let _ = p.SetValue(ec, &range, &VARIANT::from(self.attribute.get() as i32));
                }
                move_caret_to_end(context, ec, &range)?;
            }
        }
        self.show_candidates(context, ec)
    }

    fn watch_layout(&self, context: &ITfContext) {
        self.unwatch_layout();
        let Ok(source) = context.cast::<ITfSource>() else { return };
        let me: IUnknown = self.to_interface();
        if let Ok(cookie) = unsafe { source.AdviseSink(&ITfTextLayoutSink::IID, &me) } {
            self.layout_sink.replace(Some((source, cookie)));
        }
    }

    fn show_candidates(&self, context: &ITfContext, ec: u32) -> Result<()> {
        let model = self.model();
        if model.rows.is_empty() && model.suggestion.is_none() {
            self.close_element();
            return Ok(());
        }
        {
            let session = self.session.borrow();
            let document = unsafe { context.GetDocumentMgr().ok() };
            self.snapshot.replace(Snapshot {
                items: session.candidates().iter().map(|c| c.text.clone()).collect(),
                selected: session.selected(),
                document,
            });
        }
        let thread = self.thread.borrow().clone();
        let manager = thread.and_then(|t| t.cast::<ITfUIElementMgr>().ok());
        let draw = match (self.element.get(), manager) {
            (Some((id, draw)), Some(m)) => {
                let _ = unsafe { m.UpdateUIElement(id) };
                draw
            }
            (None, Some(m)) => {
                let element: ITfCandidateListUIElement = CandidateUi(self.snapshot.clone()).into();
                let (mut show, mut id) = (TRUE, 0);
                if unsafe { m.BeginUIElement(&element, &mut show, &mut id) }.is_ok() {
                    self.element.set(Some((id, show.as_bool())));
                }
                show.as_bool()
            }
            (_, None) => true,
        };
        if !draw {
            return Ok(());
        }
        unsafe {
            let view = context.GetActiveView()?;
            let owner = view.GetWnd().unwrap_or_else(|_| GetFocus());
            let caret = self.caret(&view, ec);
            self.window_for(owner)?.show(model, caret)
        }
    }

    fn caret(&self, view: &ITfContextView, ec: u32) -> RECT {
        let composition = self.composition.borrow().clone();
        let mut rect = RECT::default();
        let mut clipped = BOOL(0);
        unsafe {
            if let Some(range) = composition.and_then(|c| c.GetRange().ok())
                && view.GetTextExt(ec, &range, &mut rect, &mut clipped).is_ok()
                && rect != RECT::default()
            {
                return rect;
            }
            // 應用程式還沒排版好，先用系統游標位置，之後 OnLayoutChange 會修正
            let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(0, &mut info).is_ok() && !info.hwndCaret.is_invalid() {
                let r = info.rcCaret;
                let (mut a, mut b) = (POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom });
                let _ = ClientToScreen(info.hwndCaret, &mut a);
                let _ = ClientToScreen(info.hwndCaret, &mut b);
                return RECT { left: a.x, top: a.y, right: b.x, bottom: b.y };
            }
            view.GetScreenExt().unwrap_or_default()
        }
    }

    fn window_for(&self, owner: HWND) -> Result<Rc<CandidateWindow>> {
        let current = self.window.borrow().clone();
        if let Some(w) = current.filter(|w| w.usable_for(owner)) {
            return Ok(w);
        }
        let this = self.to_object();
        let click = move |n| {
            let context = this.context.borrow().clone();
            let table = this.table.borrow().clone();
            let outcome = this.session.borrow_mut().choose(&table, n);
            if let Some(ctx) = context {
                let _ = this.apply(&ctx, outcome);
            }
        };
        let window = Rc::new(CandidateWindow::new(owner, Box::new(click))?);
        let old = self.window.replace(Some(window.clone()));
        drop(old);
        Ok(window)
    }

    /// 放棄組字並清掉畫面上的字根（焦點離開、停用時）。
    fn cancel(&self) {
        self.session.borrow_mut().reset();
        let context = self.context.borrow().clone();
        match context {
            Some(ctx) if self.sync(&ctx, None, String::new()).is_ok() => {}
            _ => {
                self.composition.replace(None);
                self.unwatch_layout();
            }
        }
        self.close_element();
    }

    fn advise(&self, source: ITfSource, iid: &GUID) -> Result<()> {
        let me: IUnknown = self.to_interface();
        let cookie = unsafe { source.AdviseSink(iid, &me)? };
        self.sinks.borrow_mut().push((source, cookie));
        Ok(())
    }

    fn activate(&self, thread: &ITfThreadMgr, client: u32, flags: u32) -> Result<()> {
        self.thread.replace(Some(thread.clone()));
        self.client.set(client);
        let settings = Settings::load();
        self.settings.set(settings);
        self.hints.set(settings.show_hints);
        self.load_learned();
        self.load_table(self.lang.get());
        unsafe {
            let me: ITfKeyEventSink = self.to_interface();
            if flags & FLAG_DIRECT_KEYS == 0 {
                thread.cast::<ITfKeystrokeMgr>()?.AdviseKeyEventSink(client, &me, true)?;
            }
            self.advise(thread.cast()?, &ITfThreadMgrEventSink::IID)?;
            self.advise(
                compartment(thread, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)?.cast()?,
                &ITfCompartmentEventSink::IID,
            )?;
            // 以下缺了仍可打字，失敗不擋啟用
            if let Ok(m) = CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER) {
                self.attribute.set(m.RegisterGUID(&GUID_DISPLAY_ATTRIBUTE).unwrap_or(0));
            }
            if let Ok(bar) = thread.cast::<ITfLangBarItemMgr>() {
                let button = ComObject::new(Button::new(self.to_object()));
                if bar.AddItem(&button.to_interface::<ITfLangBarItemButton>()).is_ok() {
                    self.button.replace(Some(button));
                }
            }
        }
        self.set_open(settings.default_chinese);
        Ok(())
    }

    fn deactivate(&self) {
        self.cancel();
        self.save_learned();
        let window = self.window.take();
        drop(window);
        let sinks = self.sinks.take();
        for (source, cookie) in sinks {
            let _ = unsafe { source.UnadviseSink(cookie) };
        }
        let (thread, button) = (self.thread.take(), self.button.take());
        if let Some(thread) = thread {
            unsafe {
                if let Ok(keys) = thread.cast::<ITfKeystrokeMgr>() {
                    let _ = keys.UnadviseKeyEventSink(self.client.get());
                }
                if let (Some(b), Ok(bar)) = (button, thread.cast::<ITfLangBarItemMgr>()) {
                    let _ = bar.RemoveItem(&b.to_interface::<ITfLangBarItemButton>());
                }
            }
        }
        self.context.replace(None);
        self.composition.replace(None);
        self.client.set(NO_CLIENT);
    }
}

fn move_caret_to_end(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<()> {
    unsafe {
        let end = range.Clone()?;
        end.Collapse(ec, TF_ANCHOR_END)?;
        let mut selection = TF_SELECTION {
            range: ManuallyDrop::new(Some(end)),
            style: TF_SELECTIONSTYLE { ase: TF_AE_NONE, fInterimChar: FALSE },
        };
        let result = context.SetSelection(ec, std::slice::from_ref(&selection));
        ManuallyDrop::drop(&mut selection.range);
        result
    }
}

impl ITfTextInputProcessor_Impl for Service_Impl {
    fn Activate(&self, thread: Ref<ITfThreadMgr>, client: u32) -> Result<()> {
        self.ActivateEx(thread, client, 0)
    }
    fn Deactivate(&self) -> Result<()> {
        guard(|| {
            self.deactivate();
            Ok(())
        })
    }
}

impl ITfTextInputProcessorEx_Impl for Service_Impl {
    fn ActivateEx(&self, thread: Ref<ITfThreadMgr>, client: u32, flags: u32) -> Result<()> {
        guard(|| {
            let result = self.activate(thread.ok()?, client, flags);
            if result.is_err() {
                self.deactivate();
            }
            result
        })
    }
}

impl ITfKeyEventSink_Impl for Service_Impl {
    fn OnSetFocus(&self, _foreground: BOOL) -> Result<()> {
        guard(|| {
            self.shift_tap.set(None);
            self.reload_settings();
            Ok(())
        })
    }

    fn OnTestKeyDown(&self, context: Ref<ITfContext>, wp: WPARAM, lp: LPARAM) -> Result<BOOL> {
        guard(|| {
            let context = context.ok()?;
            self.track_shift(wp, lp);
            let eat = self.is_caps_toggle(context, wp)
                || self.is_full_width_toggle(context, wp)
                || self.wanted(context, wp, lp).is_some();
            self.forget_unless_eaten(eat, wp);
            Ok(eat.into())
        })
    }

    fn OnKeyDown(&self, context: Ref<ITfContext>, wp: WPARAM, lp: LPARAM) -> Result<BOOL> {
        guard(|| {
            let context = context.ok()?;
            self.track_shift(wp, lp);
            if self.is_caps_toggle(context, wp) {
                if !keys::is_repeat(lp) && !self.is_own_caps() {
                    self.toggle_open();
                }
                return Ok(TRUE);
            }
            if self.is_full_width_toggle(context, wp) {
                self.toggle_full_width();
                return Ok(TRUE);
            }
            let Some(key) = self.wanted(context, wp, lp) else {
                self.forget_unless_eaten(false, wp);
                return Ok(FALSE);
            };
            let table = self.table.borrow().clone();
            let outcome = self.session.borrow_mut().press(&table, key);
            if self.apply(context, outcome).is_err() {
                // 文件拒絕寫入：不要留下卡住的組字狀態
                self.session.borrow_mut().reset();
                self.close_element();
            }
            Ok(TRUE)
        })
    }

    fn OnTestKeyUp(&self, context: Ref<ITfContext>, wp: WPARAM, _: LPARAM) -> Result<BOOL> {
        guard(|| {
            let context = context.ok()?;
            // Shift 放開不能吃掉，否則程式會以為 Shift 一直按著
            self.finish_shift(context, wp);
            Ok(self.is_caps_toggle(context, wp).into())
        })
    }

    fn OnKeyUp(&self, context: Ref<ITfContext>, wp: WPARAM, _: LPARAM) -> Result<BOOL> {
        guard(|| {
            let context = context.ok()?;
            self.finish_shift(context, wp);
            let caps = self.is_caps_toggle(context, wp);
            if caps && !self.is_own_caps() {
                // 補送的按鍵會排在這個事件之後才送達，所以先送再記時間也來得及
                let sent = keys::release_caps_lock();
                self.caps_restored.set(sent.then(Instant::now));
            }
            Ok(caps.into())
        })
    }

    fn OnPreservedKey(&self, _: Ref<ITfContext>, _: *const GUID) -> Result<BOOL> {
        Ok(FALSE)
    }
}

impl ITfCompositionSink_Impl for Service_Impl {
    /// 應用程式主動結束組字（例如使用者點了別處）
    fn OnCompositionTerminated(&self, ec: u32, composition: Ref<ITfComposition>) -> Result<()> {
        guard(|| {
            let ours = self.composition.take();
            if ours.is_none() {
                return Ok(());
            }
            self.session.borrow_mut().reset();
            if let Some(range) = composition.as_ref().and_then(|c| unsafe { c.GetRange().ok() }) {
                let _ = unsafe { range.SetText(ec, 0, &[]) };
            }
            self.context.replace(None);
            self.unwatch_layout();
            self.close_element();
            Ok(())
        })
    }
}

impl ITfThreadMgrEventSink_Impl for Service_Impl {
    fn OnInitDocumentMgr(&self, _: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }
    fn OnUninitDocumentMgr(&self, _: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }
    fn OnSetFocus(&self, focus: Ref<ITfDocumentMgr>, _: Ref<ITfDocumentMgr>) -> Result<()> {
        guard(|| {
            self.reload_settings();
            self.session.borrow_mut().forget();
            self.learning.focus_changed();
            let context = self.context.borrow().clone();
            if let Some(ctx) = context {
                let document = unsafe { ctx.GetDocumentMgr().ok() };
                if document.as_ref() != focus.as_ref() {
                    self.cancel();
                }
            }
            Ok(())
        })
    }
    fn OnPushContext(&self, _: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }
    fn OnPopContext(&self, _: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }
}

impl ITfTextLayoutSink_Impl for Service_Impl {
    fn OnLayoutChange(
        &self,
        context: Ref<ITfContext>,
        code: TfLayoutCode,
        _: Ref<ITfContextView>,
    ) -> Result<()> {
        guard(|| {
            if code != TF_LC_CHANGE || self.composition.borrow().is_none() {
                return Ok(());
            }
            let ctx = context.ok()?.clone();
            let this = self.to_object();
            self.edit(
                context.ok()?,
                TF_ES_ASYNCDONTCARE | TF_ES_READ,
                Box::new(move |ec| {
                    if this.composition.borrow().is_none() {
                        return Ok(());
                    }
                    this.show_candidates(&ctx, ec)
                }),
            )
        })
    }
}

impl ITfCompartmentEventSink_Impl for Service_Impl {
    fn OnChange(&self, _: *const GUID) -> Result<()> {
        guard(|| {
            self.refresh_button();
            if !self.is_open() && self.session.borrow().is_composing() {
                // 切到英文：已經打的字母當英文送出，不浪費
                let code = self.session.borrow_mut().take_code();
                let context = self.context.borrow().clone();
                if let Some(ctx) = context {
                    self.sync(&ctx, Some(code), String::new())?;
                }
            }
            Ok(())
        })
    }
}

impl ITfDisplayAttributeProvider_Impl for Service_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(attribute::Infos::default().into())
    }
    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        attribute::by_guid(guid)
    }
}

