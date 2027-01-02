//! 選單列輸入法圖示的選單。
//!
//! 選單由系統的另一個程式顯示，子選單不可靠，所以只用一層，以小標題代替。

use crate::files;
use crate::state::Shared;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSControlStateValueOn, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use ushiamy_engine::Lang;
use ushiamy_shared::Switch;

const VERSION: &str = concat!("版本 ", env!("CARGO_PKG_VERSION"));
/// 錯字修正要停多久才出現
const DELAYS: [(&str, u32); 3] = [("停 0.3 秒", 300), ("停 0.5 秒", 500), ("停 0.8 秒", 800)];
const FONT_SIZES: [(&str, u32); 4] = [("小", 15), ("中", 18), ("大", 22), ("特大", 28)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Lang(Lang),
    FullWidth,
    Set(Switch, bool),
    FontSize(u32),
    /// 錯字修正的停頓時間（毫秒）
    Delay(u32),
    Import,
    UserDict,
}

pub enum Item {
    Pick(&'static str, bool, Action),
    /// 小標題，底下到分隔線為止的項目會縮排
    Header(&'static str),
    /// 只顯示、不能選：沒匯入字根表的項目，以及版本
    Disabled(&'static str),
    Separator,
}

/// 項目、順序與名稱和 Windows 版的右鍵選單相同，只少了由系統負責的中英切換，以及 AI 檢查。
/// 不論狀態，項目的數量都固定，tag 才不會因為選單內容改變而對錯項目。
pub fn items(s: &Shared) -> Vec<Item> {
    use Item::*;
    let set = s.settings.get();
    let toggle = |label, sw, on: bool| Pick(label, on, Action::Set(sw, !on));

    let mut out: Vec<Item> = Lang::ALL
        .into_iter()
        .map(|lang| match files::exists(lang) {
            true => Pick(lang.label(), lang == s.lang.get(), Action::Lang(lang)),
            false => Disabled(lang.label()),
        })
        .collect();
    out.extend([
        Separator,
        Pick("全形（Shift+空白鍵）", s.full_width.get(), Action::FullWidth),
        Header("SHIFT輸出"),
        Pick("大寫英文 (A)", !set.shift_lowercase, Action::Set(Switch::ShiftLowercase, false)),
        Pick("小寫英文 (a)", set.shift_lowercase, Action::Set(Switch::ShiftLowercase, true)),
        Separator,
        Header("候選字大小"),
    ]);
    out.extend(FONT_SIZES.map(|(label, n)| Pick(label, set.font_size == n, Action::FontSize(n))));
    out.extend([
        Header("提示字碼"),
        // `,,SP` 只改 hints，勾選要反映目前實際的狀態
        toggle("簡碼", Switch::ShowHints, s.hints.get()),
        match files::has_phonetics() {
            true => toggle("注音", Switch::ShowPhonetics, set.show_phonetics),
            false => Disabled("注音"),
        },
        Separator,
        Header("錯字修正 (beta)"),
        toggle("顯示提示（空白鍵）", Switch::Proofread, set.proofread),
    ]);
    out.extend(DELAYS.map(|(label, n)| Pick(label, set.proofread_delay == n, Action::Delay(n))));
    out.extend([
        Separator,
        Pick("編輯自訂詞…", false, Action::UserDict),
        Pick("匯入字根表…", false, Action::Import),
        Separator,
        Disabled(VERSION),
    ]);
    out
}

/// 選單項目的 tag 是 `items` 的索引 + 1。
pub fn build(mtm: MainThreadMarker, s: &Shared) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(ushiamy_shared::NAME));
    let mut under = false;
    for (i, item) in items(s).into_iter().enumerate() {
        let make = |label: &str, action| unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm), &NSString::from_str(label), action, &NSString::new(),
            )
        };
        under = match item {
            Item::Header(_) => true,
            Item::Separator => false,
            _ => under,
        };
        let indent = under && !matches!(item, Item::Header(_));
        let entry = match item {
            Item::Pick(label, on, _) => {
                let entry = make(label, Some(sel!(menuPicked:)));
                if on {
                    entry.setState(NSControlStateValueOn);
                }
                entry.setTag(i as isize + 1);
                entry
            }
            Item::Header(label) | Item::Disabled(label) => {
                let entry = make(label, None);
                entry.setEnabled(false);
                entry
            }
            Item::Separator => NSMenuItem::separatorItem(mtm),
        };
        entry.setIndentationLevel(indent.into());
        menu.addItem(&entry);
    }
    menu
}

pub fn action(s: &Shared, tag: isize) -> Option<Action> {
    match items(s).get(usize::try_from(tag).ok()?.checked_sub(1)?)? {
        Item::Pick(_, _, action) => Some(*action),
        _ => None,
    }
}
