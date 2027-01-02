//! 錯字修正（beta）：停頓一下才在錯詞旁邊跳出，按空白鍵套用、Esc 關閉，繼續打字就消失。
//!
//! 只讀游標前的一小段文字，不儲存。應用程式不提供前後文時（例如終端機）不會出現。
//! 文件改變時系統不會通知，所以位置只是估計，每次都用剛打的字（`tail`）核對。

use crate::bubble::Bubble;
use crate::controller::{Controller, guard};
use crate::keys;
use crate::panel::{caret_rect, on_screen};
use crate::state::shared;
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, Message, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_foundation::*;
use std::cell::RefCell;
use std::ptr::null_mut;
use std::rc::Rc;
use ushiamy_engine::Lang;
use ushiamy_engine::typo::{self, CUT, LOOK_BACK, Memory, TIMES, Typo, up_to};

/// 最多記住幾處還沒檢查完的地方
const PLACES: usize = 8;
/// 用最後幾個字核對位置
const TAIL: usize = 8;
/// 差幾個單位以內仍算接著打；中間可能有應用程式自己處理的空白或換行
const SLACK: usize = 8;
/// 位置對不上時，往前後找多遠
const DRIFT: usize = 64;
/// 提示出現後，多久看一次游標有沒有移走（秒）
const WATCH: f64 = 0.2;
/// 瀏覽器有時暫時讀不到文字，最多再試幾次
const RETRY: u32 = 4;

/// 剛打完、還沒檢查的地方，以 UTF-16 單位計
#[derive(Clone, Debug, PartialEq)]
struct Place {
    end: usize,
    fresh: usize,
    /// 最後打的幾個字；空的代表不核對
    tail: String,
    /// 連續幾次讀不到文字
    missed: u32,
}

struct Tip {
    typo: Typo,
    /// 錯詞開頭的位置
    at: usize,
    /// 提示時游標的位置
    caret: usize,
    /// 提示的地方，改好前與改好後
    place: (String, String),
}

#[derive(Default)]
pub struct Proofread {
    client: RefCell<Option<Retained<AnyObject>>>,
    places: RefCell<Vec<Place>>,
    memory: RefCell<Memory>,
    tip: RefCell<Option<Tip>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    bubble: RefCell<Option<Rc<Bubble>>>,
}

enum Look {
    Shown,
    /// 有錯詞，但現在改了游標會跑掉
    Later,
    /// 暫時讀不到文字
    Missed,
    Nothing,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    /// 正在輸入密碼
    fn IsSecureEventInputEnabled() -> u8;
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 選取的範圍；應用程式不提供時是 None
fn selection(client: &AnyObject) -> Option<NSRange> {
    let range: NSRange = unsafe { msg_send![client, selectedRange] };
    (range.location != NSNotFound as usize).then_some(range)
}

/// 游標的位置。有選取文字時是 None
fn caret(client: &AnyObject) -> Option<usize> {
    selection(client).filter(|r| r.length == 0).map(|r| r.location)
}

/// 文件裡 `start..end` 的文字；字數對不起來時不能拿來替換，視為沒有
fn text(client: &AnyObject, start: usize, end: usize) -> Option<String> {
    if start >= end {
        return Some(String::new());
    }
    let range = NSRange::new(start, end - start);
    let found: Option<Retained<NSAttributedString>> = unsafe { msg_send![client, attributedSubstringFromRange: range] };
    let found = found?.string();
    // 開頭可能切在一個字的中間，不能直接轉成 UTF-8
    let all: Vec<u16> = (0..found.length()).map(|i| found.characterAtIndex(i)).collect();
    (all.len() == range.length).then(|| String::from_utf16_lossy(&all))
}

/// `end` 前面的文字。瀏覽器只提供游標附近的一小段，要太多就整個不給，所以逐次減少。
fn before(client: &AnyObject, end: usize) -> Option<String> {
    if end <= LOOK_BACK && let Some(all) = text(client, 0, end) {
        return Some(all);
    }
    [LOOK_BACK, 96, 64, 32, 16, 8, 4].into_iter().filter(|&n| n < end).find_map(|n| {
        let part = text(client, end - n, end)?;
        Some(if n < LOOK_BACK { format!("{CUT}{part}") } else { part })
    })
}

/// 這個地方現在的位置；找不到剛打的字時是 None
fn settle(client: &AnyObject, place: &Place) -> Option<usize> {
    if before(client, place.end).is_some_and(|t| t.ends_with(&place.tail)) {
        return Some(place.end);
    }
    if place.tail.is_empty() {
        return None;
    }
    let length: isize = unsafe { msg_send![client, length] };
    let most = usize::try_from(length).ok().filter(|&n| n > 0 && n != NSNotFound as usize)?;
    let (from, to) = (place.end.saturating_sub(DRIFT), (place.end + DRIFT).min(most));
    let around = text(client, from, to)?;
    let ends = around.match_indices(&place.tail).map(|(i, t)| from + units(&around[..i + t.len()]));
    ends.min_by_key(|end| end.abs_diff(place.end))
}

/// 游標前的那個字，可以原樣重打一次讓游標回來。換行不行：聊天程式可能會送出訊息。
fn repeatable(client: &AnyObject, caret: usize) -> Option<String> {
    let c = text(client, caret.saturating_sub(2), caret)?.chars().next_back()?;
    let plain = c.is_alphanumeric() || typo::is_boundary(c) && !c.is_control() && c != '\u{fffc}';
    plain.then(|| c.to_string())
}

fn replace(client: &AnyObject, start: usize, len: usize, text: &str) {
    let range = NSRange::new(start, len);
    let _: () = unsafe { msg_send![client, insertText: &*NSString::from_str(text), replacementRange: range] };
}

/// 錯詞在螢幕上的位置。瀏覽器不提供，回傳的是沒有意義的數值，這時改用游標的位置；都沒有時是 None
fn rect_of(mtm: MainThreadMarker, client: &AnyObject, start: usize, len: usize) -> Option<NSRect> {
    let range = NSRange::new(start, len);
    let word: NSRect = unsafe { msg_send![client, firstRectForCharacterRange: range, actualRange: null_mut::<NSRange>()] };
    let caret = || caret_rect(client);
    let sane = |r: &NSRect| (4.0..1000.0).contains(&r.size.height) && on_screen(mtm, r.origin);
    Some(word).filter(sane).or_else(|| Some(caret()).filter(sane)).or_else(|| shared().composed_at.get().filter(sane))
}

/// 暫時：記錄應用程式回報的座標
fn debug(client: &AnyObject, at: usize, len: usize, caret: usize) {
    use std::io::Write;
    let mut out = format!("座標 at={at} len={len} caret={caret} composed={:?}\n", shared().composed_at.get());
    for (start, n) in [(at, len), (at, 1), (caret, 0), (caret.saturating_sub(1), 1)] {
        let mut actual = NSRange::new(0, 0);
        let rect: NSRect = unsafe { msg_send![client, firstRectForCharacterRange: NSRange::new(start, n), actualRange: &mut actual as *mut NSRange] };
        let bare: NSRect = unsafe { msg_send![client, firstRectForCharacterRange: NSRange::new(start, n), actualRange: null_mut::<NSRange>()] };
        out += &format!("first {start}+{n}: {rect:?} actual={actual:?} null={bare:?}\n");
    }
    for index in [0, at, caret] {
        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let _: Option<Retained<AnyObject>> = unsafe { msg_send![client, attributesForCharacterIndex: index, lineHeightRectangle: &mut rect] };
        out += &format!("attributes {index}: {rect:?}\n");
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::files::root().join("debug.txt")) {
        let _ = f.write_all(out.as_bytes());
    }
}

/// 暫時：診斷用，不記錄文字內容
pub(crate) fn log(line: std::fmt::Arguments) {
    use std::io::Write;
    let path = crate::files::root().join("debug.txt");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() % 1_000_000);
        let _ = writeln!(f, "{now:06} {line}");
    }
}
macro_rules! log { ($($t:tt)*) => { log(format_args!($($t)*)) } }

impl Proofread {
    fn is_pending(&self) -> bool {
        !self.places.borrow().is_empty()
    }

    fn stop(&self) {
        let old = self.timer.take();
        if let Some(timer) = old {
            timer.invalidate();
        }
    }

    /// 收起提示；回傳原本顯示的內容
    fn hide(&self) -> Option<Tip> {
        let tip = self.tip.take()?;
        self.stop();
        let bubble = self.bubble.borrow().clone();
        if let Some(b) = bubble {
            b.hide();
        }
        Some(tip)
    }

    /// 目前顯示的提示
    pub fn shown(&self) -> Option<String> {
        self.bubble.borrow().as_ref().filter(|b| b.is_visible()).map(|b| b.text())
    }

    pub fn bubble(&self) -> Option<Rc<Bubble>> {
        self.bubble.borrow().clone()
    }

    /// 換了輸入位置、換模式或關掉功能：先前打的不再檢查
    pub fn reset(&self) {
        log!("重設 待查={}", self.places.borrow().len());
        self.stop();
        self.hide();
        self.places.borrow_mut().clear();
        self.memory.borrow_mut().forget_places();
        drop(self.client.take());
    }

    /// 剛打了 `typed`，游標現在在 `at`
    fn typed(&self, typed: &str, at: usize) {
        let count = units(typed);
        let last_chars = |t: String| t.chars().skip(t.chars().count().saturating_sub(TAIL)).collect::<String>();
        let mut places = self.places.borrow_mut();
        if let Some(last) = places.last_mut() {
            let gap = at.abs_diff(last.end + count);
            if at >= last.end && gap <= SLACK {
                last.end = at;
                last.missed = 0;
                last.fresh = (last.fresh + count + gap).min(LOOK_BACK);
                let joined = if gap == 0 { format!("{}{typed}", last.tail) } else { typed.into() };
                last.tail = last_chars(joined);
                return;
            }
        }
        // 在別處打字，後面的地方跟著往後移
        for p in places.iter_mut().filter(|p| p.end + count > at) {
            if p.end + count < at + units(&p.tail) {
                p.tail.clear(); // 打在那幾個字中間，不能再用來核對
            }
            p.end += count;
        }
        if places.len() >= PLACES {
            places.remove(0);
        }
        places.push(Place { end: at, fresh: count.min(LOOK_BACK), tail: last_chars(typed.into()), missed: 0 });
    }

    /// 即將刪掉游標 `at` 前的一個字，`text` 是游標前的文字
    fn erasing(&self, at: usize, text: Option<&str>) {
        match text {
            Some(text) => self.memory.borrow_mut().prune(text, true),
            None => self.memory.borrow_mut().forget_places(),
        }
        let size = text.and_then(|t| t.chars().next_back()).map_or(1, char::len_utf16);
        for p in self.places.borrow_mut().iter_mut().filter(|p| p.end >= at) {
            if p.end == at {
                p.tail.pop();
                p.fresh = p.fresh.saturating_sub(size).max(1);
            }
            p.end = p.end.saturating_sub(size);
        }
    }
}

impl Controller {
    fn proofread_enabled(&self) -> bool {
        let s = shared();
        s.settings.get().proofread && s.lang.get() == Lang::Traditional
    }

    /// 每個按鍵先經過這裡；回傳是否在回應提示
    pub(crate) fn proofread_key(&self, client: &AnyObject, event: &NSEvent) -> bool {
        let s = shared();
        let p = &s.proofread;
        if !self.proofread_enabled() {
            return false;
        }
        let flags = event.modifierFlags();
        let plain = !keys::has_modifier(flags) && !flags.contains(NSEventModifierFlags::Shift);
        if p.tip.borrow().is_some() {
            match event.keyCode() {
                // 文字已經變了就不套用，空白鍵照原本的意思輸入
                keys::SPACE if plain => {
                    if self.proofread_accept() {
                        return true;
                    }
                }
                keys::ESCAPE if plain => {
                    if let Some(tip) = p.hide() {
                        p.memory.borrow_mut().dismiss(tip.typo.wrong);
                    }
                    self.proofread_wait();
                    return true;
                }
                _ => drop(p.hide()),
            }
        }
        p.stop();
        if event.keyCode() == keys::BACKSPACE
            && !self.is_composing()
            && let Some(at) = caret(client)
        {
            p.erasing(at, before(client, at).as_deref());
        }
        false
    }

    /// 文字已經送進文件
    pub(crate) fn proofread_typed(&self, client: &AnyObject, typed: &str) {
        let set = shared().settings.get();
        let app: Option<Retained<NSString>> = unsafe { msg_send![client, bundleIdentifier] };
        log!("送出 {} 單位 程式={app:?} 開啟={} 模式={:?} 選取={:?}", units(typed), set.proofread, shared().lang.get(), selection(client));
        if typed.is_empty() || !self.proofread_enabled() {
            return;
        }
        let Some(at) = selection(client) else { return };
        // 後面可能已經接著新的組字文字
        let at = (at.location + at.length).saturating_sub(units(&self.composing_text()));
        let s = shared();
        drop(s.proofread.client.replace(Some(client.retain())));
        s.proofread.typed(typed, at);
        self.proofread_wait();
    }

    /// 還有沒檢查的，就等停頓再檢查
    pub(crate) fn proofread_wait(&self) {
        let s = shared();
        if self.proofread_enabled() && s.proofread.is_pending() && !self.is_composing() {
            let delay = f64::from(s.settings.get().proofread_delay) / 1000.0;
            self.proofread_timer(delay, false, Controller::proofread_check);
        }
    }

    fn proofread_timer(&self, seconds: f64, repeats: bool, then: fn(&Controller)) {
        let s = shared();
        s.proofread.stop();
        let me = Weak::from_retained(&self.retain());
        s.active.replace(Some(me.clone()));
        let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
            guard(|| {
                if let Some(c) = me.load() {
                    then(&c);
                }
            });
        });
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, repeats, &block) };
        s.proofread.timer.replace(Some(timer));
    }

    /// 停頓時間到了
    fn proofread_check(&self) {
        let s = shared();
        let p = &s.proofread;
        log!("停頓 組字中={} 待查={} 有程式={} 安全輸入={}", self.is_composing(), p.places.borrow().len(),
            p.client.borrow().is_some(), unsafe { IsSecureEventInputEnabled() });
        if !self.proofread_enabled() || self.is_composing() {
            return;
        }
        let Some(client) = p.client.borrow().clone() else { return };
        let selected = selection(&client).filter(|_| unsafe { IsSecureEventInputEnabled() } == 0);
        let Some(selected) = selected else { return p.reset() };
        if selected.length > 0 {
            return self.proofread_wait(); // 正在選取文字時先不打擾
        }
        // 先看最近打的；一處檢查完就換下一處
        let places = p.places.borrow().clone();
        let mut again = false;
        for place in places.iter().rev() {
            match self.proofread_look(&client, place, selected.location) {
                Look::Shown => return,
                Look::Later => {}
                Look::Missed if place.missed < RETRY => {
                    again = true;
                    p.places.borrow_mut().iter_mut().filter(|other| *other == place).for_each(|p| p.missed += 1);
                }
                Look::Missed | Look::Nothing => p.places.borrow_mut().retain(|other| other != place),
            }
        }
        if again {
            self.proofread_wait();
        }
    }

    fn proofread_look(&self, client: &AnyObject, place: &Place, caret: usize) -> Look {
        let s = shared();
        let p = &s.proofread;
        let length: isize = unsafe { msg_send![client, length] };
        let end = settle(client, place);
        log!("檢查 估計={} 實際={end:?} 游標={caret} 剛打={} 全長={length} 讀到={:?}", place.end, place.fresh, before(client, place.end).map(|t| units(&t)));
        let Some(end) = end else { return Look::Missed };
        let Some(text) = before(client, end) else { return Look::Missed };
        p.memory.borrow_mut().prune(&text, false);
        // 先提示還沒看過的，都看過了再回頭提示略過的
        let found = (0..TIMES).find_map(|times| typo::find(&text, place.fresh, |t| p.memory.borrow().skips(&text, t, times)));
        log!("錯詞={}", found.is_some());
        let Some(typo) = found else { return Look::Nothing };
        let (at, len) = (end - typo.back, units(&typo.wrong));
        let inside = caret > at && caret < at + len;
        if inside || caret != at + len && repeatable(client, caret).is_none() {
            return Look::Later;
        }
        debug(client, at, len, caret);
        let Some(mtm) = MainThreadMarker::new() else { return Look::Nothing };
        let Some(rect) = rect_of(mtm, client, at, len) else { return Look::Nothing };
        let level: i32 = unsafe { msg_send![client, windowLevel] };
        let bubble = p.bubble.borrow_mut().get_or_insert_with(|| Rc::new(Bubble::new(mtm, Box::new(clicked)))).clone();
        let size = s.settings.get().font_size.into();
        bubble.show(mtm, format!("{} → {}", typo.wrong, typo.right), size, rect, level as NSInteger);

        let up = |word| up_to(&text, &typo, word).unwrap_or_default();
        let place = (up(&typo.wrong), up(&typo.right));
        p.memory.borrow_mut().count(place.0.clone(), &text);
        log!("已顯示 框={rect:?} 層級={level}");
        p.tip.replace(Some(Tip { typo, at, caret, place }));
        self.proofread_timer(WATCH, true, Controller::proofread_watch);
        Look::Shown
    }

    /// 游標移走就收起提示，停頓後再檢查
    fn proofread_watch(&self) {
        let s = shared();
        let p = &s.proofread;
        let Some(client) = p.client.borrow().clone() else { return p.reset() };
        let shown_at = p.tip.borrow().as_ref().map(|t| t.caret);
        if shown_at != caret(&client) {
            log!("收起 原本={shown_at:?} 現在={:?}", caret(&client));
            p.hide();
            self.proofread_wait();
        }
    }

    /// 套用目前的提示（空白鍵或點氣泡）；文字已經變了就不改，回傳 false
    fn proofread_accept(&self) -> bool {
        let s = shared();
        let p = &s.proofread;
        let Some(Tip { typo, at, place, .. }) = p.hide() else { return false };
        let Some(client) = p.client.borrow().clone() else { return false };
        let (old, new) = (units(&typo.wrong), units(&typo.right));
        let Some(caret) = caret(&client) else { return false };
        if text(&client, at, at + old).as_ref() != Some(&typo.wrong) {
            return false;
        }
        // 取代後游標會停在改好的詞後面，不在那裡時要帶回原本的位置
        let back = if caret == at + old { None } else { repeatable(&client, caret) };
        if caret != at + old && back.is_none() {
            return false;
        }
        replace(&client, at, old, &typo.right);
        if let Some(c) = back {
            let caret = if caret > at { caret + new - old } else { caret };
            replace(&client, caret - units(&c), units(&c), &c);
        }
        p.memory.borrow_mut().replaced(&place.0, place.1);
        for other in p.places.borrow_mut().iter_mut().filter(|o| o.end > at) {
            other.end = (other.end + new).saturating_sub(old);
            other.tail.clear(); // 可能包含剛改掉的字
        }
        // 剛打的各段可能還有別的錯詞
        self.proofread_wait();
        true
    }

    fn is_composing(&self) -> bool {
        self.ivars().session.borrow().is_composing()
    }

    fn composing_text(&self) -> String {
        self.ivars().session.borrow().display()
    }
}

fn clicked() {
    guard(|| {
        if let Some(c) = shared().controller() {
            c.proofread_accept();
        }
    });
}
