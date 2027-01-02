//! 錯字修正（beta）：停頓一下才在錯詞旁邊跳出，按空白鍵套用、Esc 關閉，繼續打字就消失。
//!
//! 只讀游標前的一小段文字，不儲存。應用程式不提供前後文時（例如終端機）不會出現。

use crate::ai::Question;
use crate::bubble::Bubble;
use crate::guard;
use crate::service::{Service, Service_Impl, caret, is_disabled, move_caret_to_end};
use crate::window::wide;
use crate::keys;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use ushiamy_engine::Lang;
use ushiamy_engine::typo::{self, Typo};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
use windows_core::{ComObject, IUnknown, IUnknownImpl, Interface, Ref, Result};

/// 多久看一次 AI 有沒有答案（毫秒）
const POLL: u32 = 50;
/// 最多記住幾處提示過的地方
const REMEMBER: usize = 64;
/// 最多記住幾處還沒檢查完的地方
const PLACES: usize = 8;
/// 沒理會提示、繼續打字時，同一處最多提示幾次
const TIMES: u32 = 3;

#[derive(Default)]
pub struct Proofread {
    /// 上次檢查之後打了幾個 UTF-16 單位；0 代表沒有要檢查的
    fresh: Cell<usize>,
    /// 剛打完時游標的位置，會跟著文件變動；游標移走後靠它找回剛打的文字
    end: RefCell<Option<ITfRange>>,
    /// 記下 `end` 之後又打了幾個空白或換行
    passed: Cell<usize>,
    /// 移到別處打字後，先前還沒檢查完的地方與字數
    older: RefCell<Vec<(ITfRange, usize)>>,
    tip: RefCell<Option<Tip>>,
    bubble: RefCell<Option<Rc<Bubble>>>,
    /// 提示過的地方與次數。記的是從取到的文字開頭到那個詞為止，別處的同一個詞才不會被擋住
    seen: RefCell<Vec<(String, u32)>>,
    /// 按 Esc 關掉的錯詞，之後不再提示
    dismissed: RefCell<HashSet<String>>,
    /// 最近一次問 AI 的文字與答案
    question: RefCell<Option<Question>>,
}

struct Tip {
    context: ITfContext,
    typo: Typo,
    /// 檢查的文字到哪裡為止，`typo` 的位置從這裡往回算
    end: ITfRange,
    /// 提示的地方，改好前與改好後
    place: (String, String),
    /// 文字或游標變動時要收起提示
    sink: Option<(ITfSource, u32)>,
}

thread_local! {
    /// 等待中的計時器與它的主人；沒有自己的視窗可以收 WM_TIMER，只能用回呼
    static TIMER: RefCell<Option<(usize, ComObject<Service>)>> = const { RefCell::new(None) };
}

fn stop_timer() {
    // 先取出再處理，釋放 Service 時可能重入
    let old = TIMER.take();
    if let Some((id, _)) = &old {
        let _ = unsafe { KillTimer(None, *id) };
    }
}

unsafe extern "system" fn on_timer(_: HWND, _: u32, id: usize, _: u32) {
    let _ = guard(|| {
        let ours = TIMER.with_borrow(|t| t.as_ref().is_some_and(|(n, _)| *n == id));
        if !ours {
            let _ = unsafe { KillTimer(None, id) };
            return Ok(());
        }
        let service = TIMER.with_borrow(|t| t.as_ref().map(|(_, s)| s.clone()));
        stop_timer();
        service.map_or(Ok(()), |s| s.proofread_check())
    });
}

/// 游標的位置。有選取文字時回傳 None。
fn caret_of(context: &ITfContext, ec: u32) -> Result<Option<ITfRange>> {
    unsafe {
        let mut selection = [TF_SELECTION::default()];
        let mut count = 0;
        context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selection, &mut count)?;
        let [selection] = selection;
        let Some(caret) = ManuallyDrop::into_inner(selection.range).filter(|_| count == 1) else {
            return Ok(None);
        };
        Ok(caret.IsEmpty(ec)?.as_bool().then_some(caret))
    }
}

/// 游標前的文字與游標的位置
fn before_caret(context: &ITfContext, ec: u32) -> Result<Option<(String, ITfRange)>> {
    let Some(caret) = caret_of(context, ec)? else { return Ok(None) };
    Ok(text_before(ec, &caret)?.map(|text| (text, caret)))
}

/// `end` 之前最多 `LOOK_BACK` 個 UTF-16 單位的文字
fn text_before(ec: u32, end: &ITfRange) -> Result<Option<String>> {
    unsafe {
        let range = end.Clone()?;
        range.Collapse(ec, TF_ANCHOR_END)?;
        let mut moved = 0;
        range.ShiftStart(ec, -(typo::LOOK_BACK as i32), &mut moved, std::ptr::null())?;
        let (mut buf, mut len) = ([0u16; typo::LOOK_BACK], 0);
        range.GetText(ec, 0, &mut buf, &mut len)?;
        // 有隱藏內容時，字數和位置對不起來，不能拿來替換
        if len as i32 != -moved {
            return Ok(None);
        }
        Ok(Some(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// 錯詞在文件裡的範圍，`text` 是 `end` 之前的文字；已經不是原來那樣時回傳 None。
fn locate(ec: u32, text: &str, end: &ITfRange, typo: &Typo) -> Result<Option<ITfRange>> {
    let units = wide(text);
    let wrong = wide(&typo.wrong);
    let same = units.len().checked_sub(typo.back).is_some_and(|at| units[at..].starts_with(&wrong));
    if !same {
        return Ok(None);
    }
    unsafe {
        let range = end.Clone()?;
        range.Collapse(ec, TF_ANCHOR_END)?;
        let mut moved = 0;
        range.ShiftStart(ec, -(typo.back as i32), &mut moved, std::ptr::null())?;
        range.Collapse(ec, TF_ANCHOR_START)?;
        range.ShiftEnd(ec, wrong.len() as i32, &mut moved, std::ptr::null())?;
        let (mut buf, mut len) = ([0u16; 16], 0);
        range.GetText(ec, 0, &mut buf, &mut len)?;
        Ok((buf[..len as usize] == wrong[..]).then_some(range))
    }
}

/// 從 `text` 開頭到錯詞為止，以 `word` 取代錯詞
fn up_to(text: &str, typo: &Typo, word: &str) -> Option<String> {
    let units = wide(text);
    let at = units.len().checked_sub(typo.back)?;
    Some(String::from_utf16_lossy(&units[..at]) + word)
}

/// 記下的 `seen` 是不是現在 `text` 裡的 `place`。文字夠長時，繼續打字會讓開頭往後移。
fn is_same(seen: &str, place: &str, text: &str) -> bool {
    seen == place || wide(text).len() >= typo::LOOK_BACK && seen.ends_with(place)
}

/// `caret` 是不是在 `old` 之後 `most` 個單位以內。換行可能算兩個，所以多留一點。
fn follows(ec: u32, old: &ITfRange, caret: &ITfRange, most: usize) -> Result<bool> {
    unsafe {
        if old.CompareEnd(ec, caret, TF_ANCHOR_START)? > 0 {
            return Ok(false);
        }
        let between = old.Clone()?;
        between.Collapse(ec, TF_ANCHOR_END)?;
        between.ShiftEndToRange(ec, caret, TF_ANCHOR_START)?;
        let (mut buf, mut len) = ([0u16; 2 * typo::LOOK_BACK], 0);
        between.GetText(ec, 0, &mut buf, &mut len)?;
        Ok(len as usize <= most + 2)
    }
}

impl Proofread {
    /// 這個詞關掉過，或這一處提示超過 `times` 次
    fn skips(&self, text: &str, typo: &Typo, times: u32) -> bool {
        if self.dismissed.borrow().contains(&typo.wrong) {
            return true;
        }
        let Some(place) = up_to(text, typo, &typo.wrong) else { return true };
        self.seen.borrow().iter().any(|(s, n)| *n > times && is_same(s, &place, text))
    }

    /// 記下這一處又提示了一次
    fn count(&self, place: String, text: &str) {
        let mut seen = self.seen.borrow_mut();
        if let Some((_, n)) = seen.iter_mut().find(|(s, _)| is_same(s, &place, text)) {
            *n += 1;
            return;
        }
        if seen.len() >= REMEMBER {
            seen.remove(0);
        }
        seen.push((place, 1));
    }

    /// 改好之後：後面各處的開頭跟著變，改好的詞也不要再建議改回去
    fn replaced(&self, old: &str, new: String) {
        let mut seen = self.seen.borrow_mut();
        seen.retain(|(s, _)| s != old);
        for (s, _) in seen.iter_mut() {
            if let Some(rest) = s.strip_prefix(old) {
                *s = format!("{new}{rest}");
            }
        }
        seen.push((new, TIMES));
    }

    /// 已經改掉或送出的地方不用再記，重打時才會從頭提示。文字太長時看不到開頭，無法判斷。
    fn prune(&self, text: &str, erasing: bool) {
        if wide(text).len() < typo::LOOK_BACK {
            // 在後面的地方：正在刪就不算了，否則可能只是游標在前面
            let after = |s: &str| !erasing && !text.is_empty() && s.starts_with(text);
            self.seen.borrow_mut().retain(|(s, _)| after(s) || text.starts_with(s.as_str()) && !(erasing && s == text));
        }
    }

    fn is_pending(&self) -> bool {
        self.fresh.get() > 0 || !self.older.borrow().is_empty()
    }

    /// 打了 `typed` 個單位，游標現在在 `caret`。不是接著上次的地方打時，上次的另外留著。
    fn moved_to(&self, ec: u32, caret: &ITfRange, typed: usize) -> Result<()> {
        let passed = self.passed.replace(0);
        let old = self.end.replace(Some(unsafe { caret.Clone()? }));
        let before = self.fresh.get().saturating_sub(typed + passed);
        if let Some(old) = old
            && before > 0
            && !follows(ec, &old, caret, typed + passed)?
        {
            self.fresh.set(typed);
            let mut older = self.older.borrow_mut();
            if older.len() >= PLACES {
                older.remove(0);
            }
            older.push((old, before));
        }
        Ok(())
    }

    /// 接下來要檢查的地方與字數，`caret` 是游標的位置。
    fn next_place(&self, ec: u32, caret: &ITfRange) -> Result<Option<(ITfRange, usize)>> {
        let fresh = self.fresh.get();
        if fresh == 0 {
            return Ok(self.older.borrow().last().cloned());
        }
        let passed = self.passed.get();
        let end = self.end.borrow().clone();
        Ok(Some(match end {
            Some(end) if !follows(ec, &end, caret, passed)? => (end, fresh.saturating_sub(passed).max(1)),
            _ => (caret.clone(), fresh),
        }))
    }

    /// 目前這一處檢查完了
    fn place_done(&self) {
        if self.fresh.replace(0) == 0 {
            self.older.borrow_mut().pop();
        }
    }
}

impl Service_Impl {
    fn proofread_enabled(&self) -> bool {
        self.settings().proofread && self.lang() == Lang::Traditional
    }

    /// 每次處理完按鍵後呼叫；`typed` 是剛送出的文字。
    pub(crate) fn proofread_typed(&self, context: &ITfContext, typed: &str) {
        if !self.proofread_enabled() {
            return;
        }
        let state = &self.proofread;
        state.fresh.set((state.fresh.get() + wide(typed).len()).min(typo::LOOK_BACK));
        if state.is_pending() && !self.is_composing() && !is_disabled(context) {
            let count = wide(typed).len();
            if count > 0 {
                // 打完一段就先問 AI，停頓時多半已經有答案
                let ask = self.settings().proofread_ai && typed.ends_with(typo::is_boundary);
                let (this, ctx) = (self.to_object(), context.clone());
                let note = move |ec| {
                    let Some(caret) = caret_of(&ctx, ec)? else { return Ok(()) };
                    this.proofread.moved_to(ec, &caret, count)?;
                    if ask
                        && !is_private(&ctx, ec, &caret)
                        && let Some(text) = text_before(ec, &caret)?
                    {
                        this.proofread.question.replace(Some(Question::new(text, 0)));
                    }
                    Ok(())
                };
                let _ = self.edit(context, TF_ES_ASYNCDONTCARE | TF_ES_READ, Box::new(note));
            }
            self.proofread_wait(self.settings().proofread_delay);
        }
    }

    fn proofread_wait(&self, ms: u32) {
        stop_timer();
        let id = unsafe { SetTimer(None, 0, ms, Some(on_timer)) };
        if id != 0 {
            TIMER.set(Some((id, self.to_object())));
        }
    }

    /// 停頓時間到了
    fn proofread_check(&self) -> Result<()> {
        if !self.proofread_enabled() || self.is_composing() || !self.is_open() {
            return Ok(());
        }
        let Some(context) = self.focused().filter(|c| !is_disabled(c)) else { return Ok(()) };
        let (this, ctx) = (self.to_object(), context.clone());
        self.edit(&context, TF_ES_ASYNCDONTCARE | TF_ES_READ, Box::new(move |ec| this.proofread_show(&ctx, ec)))
    }

    fn proofread_show(&self, context: &ITfContext, ec: u32) -> Result<()> {
        // 等文件准許讀取的期間可能又開始打字
        if !self.proofread.is_pending() || self.is_composing() || TIMER.with_borrow(Option::is_some) {
            return Ok(());
        }
        self.proofread_hide();
        // 正在選取文字時先不打擾
        let Some(caret_at) = caret_of(context, ec)? else { return Ok(()) };
        // 一處檢查完就換下一處
        while let Some((at, fresh)) = self.proofread.next_place(ec, &caret_at)? {
            if self.proofread_look(context, ec, at, fresh)? {
                break;
            }
            self.proofread.place_done();
        }
        Ok(())
    }

    /// 檢查 `at` 之前剛打的 `fresh` 個單位。回傳 false 代表這一處沒有要提示的了。
    fn proofread_look(&self, context: &ITfContext, ec: u32, at: ITfRange, fresh: usize) -> Result<bool> {
        let Some(text) = text_before(ec, &at)?.filter(|_| !is_private(context, ec, &at)) else { return Ok(false) };
        self.proofread.prune(&text, false);
        let mut found = None;
        // 先提示還沒看過的，都看過了再回頭提示略過的
        for times in 0..TIMES {
            found = typo::find(&text, fresh, |t| self.proofread.skips(&text, t, times));
            if found.is_none() && self.settings().proofread_ai {
                let Some(answer) = self.proofread_ask(&text, fresh, times) else {
                    self.proofread_wait(POLL);
                    return Ok(true);
                };
                found = answer;
            }
            if found.is_some() {
                break;
            }
        }
        let Some(typo) = found else { return Ok(false) };
        let Some(range) = locate(ec, &text, &at, &typo)? else { return Ok(false) };
        let end = unsafe { at.Clone()? };
        let label = format!("{} → {}", typo.wrong, typo.right);
        unsafe {
            let view = context.GetActiveView()?;
            let owner = view.GetWnd().unwrap_or_else(|_| GetFocus());
            self.bubble_for(owner)?.show(label, self.settings().font_size as f32, caret(&view, ec, Some(range)))?;
        }
        let sink = context.cast::<ITfSource>().ok().and_then(|source| {
            let me: IUnknown = self.to_interface();
            let cookie = unsafe { source.AdviseSink(&ITfTextEditSink::IID, &me) }.ok()?;
            Some((source, cookie))
        });
        let place = |word| up_to(&text, &typo, word).unwrap_or_default();
        let place = (place(&typo.wrong), place(&typo.right));
        self.proofread.count(place.0.clone(), &text);
        self.proofread.tip.replace(Some(Tip { context: context.clone(), typo, end, place, sink }));
        Ok(true)
    }

    /// 問 AI 還有沒有要改的；還沒有答案時回傳 None。
    fn proofread_ask(&self, text: &str, fresh: usize, times: u32) -> Option<Option<Typo>> {
        let old = self.proofread.question.take().filter(|q| q.covers(text, fresh));
        let mut question = old.unwrap_or_else(|| Question::new(text.to_string(), fresh));
        let found = question.poll().map(|typos| typos.iter().find(|t| !self.proofread.skips(text, t, times)).cloned());
        self.proofread.question.replace(Some(question));
        found
    }

    fn bubble_for(&self, owner: HWND) -> Result<Rc<Bubble>> {
        let current = self.proofread.bubble.borrow().clone();
        if let Some(b) = current.filter(|b| b.usable_for(owner)) {
            return Ok(b);
        }
        let this = self.to_object();
        let bubble = Rc::new(Bubble::new(owner, Box::new(move || this.proofread_accept()))?);
        let old = self.proofread.bubble.replace(Some(bubble.clone()));
        drop(old);
        Ok(bubble)
    }

    /// 停用時銷毀氣泡；它持有 Service，不放掉就會互相參照。
    pub(crate) fn proofread_close(&self) {
        self.proofread_reset();
        let bubble = self.proofread.bubble.take();
        drop(bubble);
    }

    /// 收起提示；回傳原本顯示的內容。
    fn proofread_hide(&self) -> Option<Tip> {
        let mut tip = self.proofread.tip.take()?;
        if let Some((source, cookie)) = tip.sink.take() {
            let _ = unsafe { source.UnadviseSink(cookie) };
        }
        let bubble = self.proofread.bubble.borrow().clone();
        if let Some(b) = bubble {
            b.hide();
        }
        Some(tip)
    }

    /// 換了輸入位置或停用：先前打的不再檢查。
    pub(crate) fn proofread_reset(&self) {
        // 計時器屬於整個執行緒，但同時只會有一個啟用中的 Service
        stop_timer();
        self.proofread.fresh.set(0);
        self.proofread.passed.set(0);
        drop((self.proofread.end.take(), self.proofread.older.take()));
        self.proofread.seen.borrow_mut().clear();
        let question = self.proofread.question.take();
        drop(question);
        self.proofread_hide();
    }

    /// 這個鍵是不是在回應提示。不是的話收起提示，讓按鍵照常處理。
    pub(crate) fn proofread_wants(&self, context: &ITfContext, wp: WPARAM) -> bool {
        let vk = VIRTUAL_KEY(wp.0 as u16);
        let answers = !keys::has_modifier()
            && !keys::is_down(VK_SHIFT)
            && self.proofread.tip.borrow().as_ref().is_some_and(|tip| {
                tip.context == *context && [VK_ESCAPE, VK_SPACE].contains(&vk)
            });
        if answers {
            return true;
        }
        self.proofread_hide();
        stop_timer();
        if self.is_composing() {
            return false;
        }
        let state = &self.proofread;
        let fresh = state.fresh.get();
        if fresh > 0 && [VK_SPACE, VK_RETURN].contains(&vk) && !keys::has_modifier() {
            // 應用程式還沒處理這個鍵，游標的位置之後再記
            state.passed.set(state.passed.get() + 1);
            state.fresh.set((fresh + 1).min(typo::LOOK_BACK));
        } else if vk == VK_BACK {
            if fresh > 1 {
                state.fresh.set(fresh - 1);
            }
            let (this, ctx) = (self.to_object(), context.clone());
            let prune = move |ec| {
                match before_caret(&ctx, ec)? {
                    Some((text, _)) => this.proofread.prune(&text, true),
                    None => this.proofread.seen.borrow_mut().clear(),
                }
                Ok(())
            };
            let _ = self.edit(context, TF_ES_ASYNCDONTCARE | TF_ES_READ, Box::new(prune));
        }
        // 移動游標、刪字、換行之後，還沒檢查完的停頓時繼續
        self.proofread_next();
        false
    }

    /// 處理回應提示的按鍵；回傳是否已處理。
    pub(crate) fn proofread_key(&self, context: &ITfContext, wp: WPARAM) -> bool {
        if self.proofread.tip.borrow().is_none() || !self.proofread_wants(context, wp) {
            return false;
        }
        if wp.0 as u16 == VK_ESCAPE.0 {
            if let Some(tip) = self.proofread_hide() {
                self.proofread.dismissed.borrow_mut().insert(tip.typo.wrong);
            }
            self.proofread_next();
        } else {
            self.proofread_accept();
        }
        true
    }

    /// 套用目前的提示（空白鍵或點氣泡）
    fn proofread_accept(&self) {
        let Some(Tip { context, typo, end, place, .. }) = self.proofread_hide() else { return };
        self.proofread.replaced(&place.0, place.1);
        let (this, ctx) = (self.to_object(), context.clone());
        let _ = self.edit(
            &context,
            TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
            Box::new(move |ec| this.proofread_apply(&ctx, ec, &typo, &end)),
        );
        self.proofread_next();
    }

    /// 剛打的各段可能還有別的錯詞
    fn proofread_next(&self) {
        if self.proofread.is_pending() {
            self.proofread_wait(self.settings().proofread_delay);
        }
    }

    fn proofread_apply(&self, context: &ITfContext, ec: u32, typo: &Typo, end: &ITfRange) -> Result<()> {
        let found = match (caret_of(context, ec)?, text_before(ec, end)?) {
            (Some(at), Some(text)) => locate(ec, &text, end, typo)?.map(|range| (range, at)),
            _ => None,
        };
        let Some((range, at)) = found else {
            // 文字已經變了：空白鍵照原本的意思輸入
            return self.write_commit(context, ec, " ");
        };
        unsafe {
            // 和一般輸入一樣透過組字寫入，應用程式才會當成使用者的修改
            let sink: ITfCompositionSink = self.to_interface();
            let composition = context
                .cast::<ITfContextComposition>()
                .and_then(|c| c.StartComposition(ec, &range, &sink))
                .ok();
            let touches = range.CompareEnd(ec, &at, TF_ANCHOR_START)? == 0;
            let written = range.SetText(ec, 0, &wide(&typo.right));
            // 游標回到原本的位置；緊鄰錯詞時要用改好的詞算，才不會跑到前面
            let caret = move_caret_to_end(context, ec, if touches { &range } else { &at });
            if let Some(c) = composition {
                c.EndComposition(ec)?;
            }
            written.and(caret)
        }
    }
}

/// 應用程式是否把這個欄位標成密碼或無痕瀏覽。沒有標示時視為一般欄位。
fn is_private(context: &ITfContext, ec: u32, range: &ITfRange) -> bool {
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

impl ITfTextEditSink_Impl for Service_Impl {
    /// 文字或游標變了（例如滑鼠點了別處、應用程式自己改字）
    fn OnEndEdit(&self, _: Ref<ITfContext>, _: u32, record: Ref<ITfEditRecord>) -> Result<()> {
        guard(|| {
            if unsafe { record.ok()?.GetSelectionStatus()? }.as_bool() {
                self.proofread_hide();
                self.proofread_next();
            }
            Ok(())
        })
    }
}
