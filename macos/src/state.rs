//! 整個輸入法共用的狀態。IMKit 只在主執行緒呼叫，每個輸入欄位各有一個 controller。
//! 中英切換由 macOS 負責（Caps Lock 切到 ABC），所以輪到我們時一定是中文，不記錄中英狀態。

use crate::controller::Controller;
use crate::files::{self, Stamp};
use crate::panel::Panel;
use crate::proofread::Proofread;
use objc2::rc::Weak;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use ushiamy_engine::source::read_user_file;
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
    pub panel: RefCell<Option<Rc<Panel>>>,
    pub active: RefCell<Option<Weak<Controller>>>,
    pub asked_for_table: Cell<bool>,
    pub proofread: Proofread,
    /// 最近一次組字時游標的位置
    pub composed_at: Cell<Option<objc2_foundation::NSRect>>,
    /// 目前載入的自訂詞檔
    words: Cell<Option<Stamp>>,
}

thread_local! {
    static SHARED: Rc<Shared> = {
        let s = Shared::default();
        s.settings.set(Settings::load());
        s.hints.set(s.settings.get().show_hints);
        files::separate_words();
        s.reload_table();
        Rc::new(s)
    };
}

pub fn shared() -> Rc<Shared> {
    SHARED.with(Rc::clone)
}

impl Shared {
    pub fn set_lang(&self, lang: Lang) {
        // 沒匯入該模式的字根表就維持原狀，否則連切回來的 `,,T` 都打不出來
        let table = self.load(lang);
        if !table.is_empty() {
            self.lang.set(lang);
            self.proofread.reset();
            self.table.replace(Rc::new(table));
        }
    }

    /// 載入字根表，並加入自訂詞
    fn load(&self, lang: Lang) -> Table {
        self.words.set(files::words_stamp());
        let mut table = Table::load(&files::tables(), lang);
        table.add_user(&read_user_file(&files::user_dict()));
        table
    }

    /// 自訂詞檔改過才重新載入
    pub fn refresh_words(&self) {
        if self.words.get() != files::words_stamp() {
            self.reload_table();
        }
    }

    /// 重新匯入字根表或改了自訂詞後
    pub fn reload_table(&self) {
        let mut table = self.load(self.lang.get());
        if table.is_empty() {
            self.lang.set(Lang::Traditional);
            table = self.load(Lang::Traditional);
        }
        self.table.replace(Rc::new(table));
    }

    pub fn set_switch(&self, switch: Switch, on: bool) {
        let mut s = self.settings.get();
        s.set(switch, on);
        self.settings.set(s);
        if switch == Switch::ShowHints {
            self.hints.set(on);
        }
        if switch == Switch::Proofread {
            self.proofread.reset();
        }
        ushiamy_shared::write(switch.name(), on.into());
    }

    pub fn set_proofread_delay(&self, ms: u32) {
        self.settings.set(Settings { proofread_delay: ms, ..self.settings.get() });
        ushiamy_shared::write("ProofreadDelay", ms);
    }

    pub fn set_font_size(&self, size: u32) {
        self.settings.set(Settings { font_size: size, ..self.settings.get() });
        ushiamy_shared::write("FontSize", size);
    }
}
