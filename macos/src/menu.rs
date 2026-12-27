//! 選單列輸入法圖示的選單。
//!
//! 選單由系統的另一個程式顯示，子選單不可靠，所以用小標題分組而不用子選單。

use crate::files;
use crate::state::Shared;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSControlStateValueOn, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use ushiamy_engine::Lang;
use ushiamy_shared::Switch;

const FONT_SIZES: [(&str, u32); 4] = [("小", 15), ("中", 18), ("大", 22), ("特大", 28)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Toggle,
    Lang(Lang),
    FullWidth,
    Set(Switch, bool),
    FontSize(u32),
    Import,
    Reimport,
    UserDict,
}

pub enum Item {
    Pick(&'static str, bool, Action),
    Disabled(&'static str),
    Header(&'static str),
    Separator,
}

pub fn items(s: &Shared) -> Vec<Item> {
    use Item::*;
    let set = s.settings.get();
    let (current, chinese) = (s.lang.get(), s.is_chinese());
    // Caps Lock 由系統切換到 ABC，這時本輸入法固定是中文，不需要自己的中英開關
    let mut out = if set.caps_toggle { vec![] } else { vec![Pick("中文輸入", chinese, Action::Toggle), Separator] };
    for lang in Lang::ALL {
        out.push(if files::exists(lang) {
            Pick(lang.label(), lang == current, Action::Lang(lang))
        } else {
            Disabled(lang.label())
        });
    }
    out.extend([
        Separator,
        Pick("全形（Shift+空白鍵）", s.full_width.get(), Action::FullWidth),
        Separator,
        Header("中英切換熱鍵"),
        Pick("Caps Lock（系統功能）", set.caps_toggle, Action::Set(Switch::CapsToggle, true)),
        Pick("Shift", !set.caps_toggle, Action::Set(Switch::CapsToggle, false)),
    ]);
    if !set.caps_toggle {
        out.extend([
            Header("預設輸入模式"),
            Pick("中文", set.default_chinese, Action::Set(Switch::DefaultChinese, true)),
            Pick("英文", !set.default_chinese, Action::Set(Switch::DefaultChinese, false)),
        ]);
    }
    out.extend([
        Header("Shift+字母輸出"),
        Pick("大寫英文 (A)", !set.shift_lowercase, Action::Set(Switch::ShiftLowercase, false)),
        Pick("小寫英文 (a)", set.shift_lowercase, Action::Set(Switch::ShiftLowercase, true)),
        Header("提示字碼"),
        Pick("簡碼", set.show_hints, Action::Set(Switch::ShowHints, !set.show_hints)),
        if files::has_phonetics() {
            Pick("注音", set.show_phonetics, Action::Set(Switch::ShowPhonetics, !set.show_phonetics))
        } else {
            Disabled("注音")
        },
        Header("候選字大小"),
    ]);
    out.extend(FONT_SIZES.map(|(label, n)| Pick(label, set.font_size == n, Action::FontSize(n))));
    out.extend([Separator, Pick("匯入字根表…", false, Action::Import)]);
    if files::last_source().is_some() {
        out.push(Pick("編輯自訂詞", false, Action::UserDict));
        out.push(Pick("重新匯入（套用自訂詞）", false, Action::Reimport));
    }
    out
}

/// 選單項目的 tag 是 `items` 的索引 + 1。
pub fn build(mtm: MainThreadMarker, s: &Shared) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(ushiamy_shared::NAME));
    for (i, item) in items(s).into_iter().enumerate() {
        let make = |label: &str, action| unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm), &NSString::from_str(label), action, &NSString::new(),
            )
        };
        let entry = match item {
            Item::Pick(label, on, _) => {
                let entry = make(label, Some(sel!(menuPicked:)));
                if on {
                    entry.setState(NSControlStateValueOn);
                }
                entry.setTag(i as isize + 1);
                entry
            }
            Item::Disabled(label) | Item::Header(label) => {
                let entry = make(label, None);
                entry.setEnabled(false);
                entry
            }
            Item::Separator => NSMenuItem::separatorItem(mtm),
        };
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
