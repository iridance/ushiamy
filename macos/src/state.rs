//! 整個輸入法共用的狀態。IMKit 只在主執行緒呼叫，每個輸入欄位各有一個 controller。

use crate::controller::Controller;
use crate::files;
use crate::panel::Panel;
use objc2::rc::Weak;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use ushiamy_engine::{Lang, Table};
use ushiamy_shared::{Settings, Switch};

#[derive(Default)]
pub struct Shared {
    pub settings: Cell<Settings>,
    /// 是否提示簡碼（`,,SP` 可暫時切換）
    pub hints: Cell<bool>,
    pub lang: Cell<Lang>,
    pub table: RefCell<Rc<Table>>,
    pub full_width: Cell<bool>,
    /// 目前的 Caps Lock 鎖定狀態
    pub caps: Cell<bool>,
    /// 用 Shift 或選單切換過幾次（只看奇偶）
    pub flipped: Cell<bool>,
    pub panel: RefCell<Option<Rc<Panel>>>,
    pub active: RefCell<Option<Weak<Controller>>>,
    pub asked_for_table: Cell<bool>,
}

thread_local! {
    static SHARED: Rc<Shared> = {
        let s = Shared::default();
        s.settings.set(Settings::load());
        s.hints.set(s.settings.get().show_hints);
        s.table.replace(Rc::new(Table::load(&files::tables(), Lang::default())));
        Rc::new(s)
    };
}

pub fn shared() -> Rc<Shared> {
    SHARED.with(Rc::clone)
}

impl Shared {
    /// Caps Lock 切換時，中英由燈號決定：燈亮就是預設模式的相反，不會和燈號不同步。
    pub fn is_chinese(&self) -> bool {
        let s = self.settings.get();
        s.default_chinese ^ self.flipped.get() ^ (s.caps_toggle && self.caps.get())
    }

    pub fn flip(&self) {
        self.flipped.set(!self.flipped.get());
    }

    pub fn set_lang(&self, lang: Lang) {
        // 沒匯入該模式的字根表就維持原狀，否則連切回來的 `,,T` 都打不出來
        let table = Table::load(&files::tables(), lang);
        if !table.is_empty() {
            self.lang.set(lang);
            self.table.replace(Rc::new(table));
        }
        if !self.is_chinese() {
            self.flip();
        }
    }

    /// 重新匯入字根表後
    pub fn reload_table(&self) {
        let mut table = Table::load(&files::tables(), self.lang.get());
        if table.is_empty() {
            self.lang.set(Lang::Traditional);
            table = Table::load(&files::tables(), Lang::Traditional);
        }
        self.table.replace(Rc::new(table));
    }

    pub fn set_switch(&self, switch: Switch, on: bool) {
        // 改熱鍵或預設模式時，不要讓目前的中英狀態突然跳掉
        let chinese = self.is_chinese();
        let mut s = self.settings.get();
        s.set(switch, on);
        self.settings.set(s);
        if self.is_chinese() != chinese {
            self.flip();
        }
        if switch == Switch::ShowHints {
            self.hints.set(on);
        }
        ushiamy_shared::write(switch.name(), on.into());
    }

    pub fn set_font_size(&self, size: u32) {
        self.settings.set(Settings { font_size: size, ..self.settings.get() });
        ushiamy_shared::write("FontSize", size);
    }
}
