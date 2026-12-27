//! 按鍵狀態機：吃按鍵，吐出要送出的文字與目前組字狀態。

use crate::table::{Table, is_primary_root, is_root};
use crate::learn::{Learned, is_han};
use crate::{Lang, MAX_CODE, PAGE, phonetics, suggest};
use std::rc::Rc;

/// 加Ｖ輔助選字：分別代表第 1-8 選字。
const SUFFIX: &str = "vrsfwlcb";
const WILDCARD_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// 直接輸出的英文字母（Shift+字母，或大寫鎖定時），不當成字根。
    /// `native` 表示應用程式自己收到這個鍵也會打出同樣的字，閒置時可以放行。
    Letter { c: char, native: bool },
    Space,
    Enter,
    Backspace,
    Escape,
    Prev,
    Next,
    PageUp,
    PageDown,
    /// 有自動完成的建議時採用，否則同 `Inert`
    Tab,
    /// 組字中應吞掉、否則放行的鍵（Home、Delete…）
    Inert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Lang(Lang),
    ToggleHints,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// false 表示按鍵應原樣交給應用程式
    pub handled: bool,
    pub commit: Option<String>,
    pub command: Option<Command>,
}

impl Outcome {
    fn pass() -> Self {
        Self::default()
    }
    fn eat() -> Self {
        Outcome { handled: true, ..Self::default() }
    }
    fn commit(text: String) -> Self {
        Outcome { commit: Some(text), ..Self::eat() }
    }
    fn command(cmd: Command) -> Self {
        Outcome { command: Some(cmd), ..Self::eat() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    /// 萬用字元查到的完整字碼
    pub code: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Normal,
    /// `'` + 字碼：先選一個字，再列出它的同音字
    Homophone,
    /// `';` + 注音
    Phonetic,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    mode: Mode,
    /// 已經在列出同音字（而不是還在打字碼或注音）
    listing: bool,
    /// 字碼；注音查詢時是注音按鍵。都不含開頭的 `'`、`';`
    code: String,
    candidates: Vec<Candidate>,
    selected: usize,
    pub full_width: bool,
    /// 是否啟用自動完成
    pub suggest: bool,
    /// 自動完成優先參考的個人用詞
    pub learned: Rc<Learned>,
    /// 剛送出的連續漢字，只留最後幾個，給自動完成當前文
    recent: String,
    suggestion: Option<String>,
}

fn command_for(code: &str) -> Option<Command> {
    Some(match code {
        ",,t" => Command::Lang(Lang::Traditional),
        ",,c" => Command::Lang(Lang::Simplified),
        ",,ct" => Command::Lang(Lang::TradToSimp),
        ",,j" => Command::Lang(Lang::Japanese),
        ",,sp" => Command::ToggleHints,
        _ => return None,
    })
}

fn to_full_width(c: char) -> Option<char> {
    match c {
        '!'..='~' => char::from_u32(c as u32 + 0xfee0),
        _ => None,
    }
}

impl Session {
    pub fn code(&self) -> &str {
        &self.code
    }

    /// 顯示在文件裡的組字內容
    pub fn display(&self) -> String {
        match self.mode {
            Mode::Normal => self.code.clone(),
            Mode::Homophone => format!("'{}", self.code),
            Mode::Phonetic if self.code.is_empty() => "';".into(),
            Mode::Phonetic => phonetics::spell(&self.code),
        }
    }

    pub fn is_composing(&self) -> bool {
        !self.code.is_empty() || self.mode != Mode::Normal
    }

    /// 候選字旁要顯示的字碼與注音。
    pub fn hint(&self, table: &Table, c: &Candidate, codes: bool, phonetics: bool) -> String {
        let code = match &c.code {
            Some(code) => Some(code.clone()),
            // 列出同音字時顯示每個字的字碼，下次就知道怎麼打
            None if self.listing => table.shortest_code(&c.text),
            None if codes => table.shortest_code(&c.text).filter(|s| s.len() < self.code.len()),
            None => None,
        };
        let mut parts: Vec<String> = code.map(|s| s.to_uppercase()).into_iter().collect();
        let mut chars = c.text.chars();
        if let (true, Some(one), None) = (phonetics, chars.next(), chars.next()) {
            // 破音字太多時只列前三個，候選窗才不會太寬
            parts.extend(table.phonetics.readings(one).into_iter().take(3));
        }
        parts.join("  ")
    }

    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// 按 Tab 會送出的詞
    pub fn suggestion(&self) -> Option<&str> {
        self.suggestion.as_deref()
    }

    /// 游標可能已經移動，或打了輸入法看不到的字：不再拿先前的字當前文。
    pub fn forget(&mut self) {
        self.recent.clear();
    }

    /// 應用程式會刪掉前一個字
    pub fn backspace(&mut self) {
        self.recent.pop();
    }

    /// 送出文字並記為前文；遇到漢字以外的字就從頭算。
    fn commit(&mut self, text: String) -> Outcome {
        for c in text.chars() {
            if is_han(c) { self.recent.push(c) } else { self.recent.clear() }
        }
        while self.recent.chars().count() > suggest::CONTEXT {
            self.recent.remove(0);
        }
        Outcome::commit(text)
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn page(&self) -> usize {
        self.selected / PAGE
    }

    pub fn page_count(&self) -> usize {
        self.candidates.len().div_ceil(PAGE)
    }

    pub fn page_items(&self) -> &[Candidate] {
        let from = self.page() * PAGE;
        let to = (from + PAGE).min(self.candidates.len());
        &self.candidates[from..to]
    }

    pub fn reset(&mut self) {
        self.mode = Mode::Normal;
        self.set_code(&Table::default(), String::new());
    }

    /// 取出尚未送出的字根並結束組字（切換到英文時用）。
    pub fn take_code(&mut self) -> String {
        let code = self.display();
        self.reset();
        self.forget();
        code
    }

    /// 不改變狀態，只問這個鍵會不會被處理。
    pub fn would_handle(&self, table: &Table, key: Key) -> bool {
        // 組字中一律不放行；clone 整份候選字只為了問一聲太浪費
        self.is_composing() || self.clone().press(table, key).handled
    }

    /// 送出目前頁面的第 n 個候選字（滑鼠點選用）。
    pub fn choose(&mut self, table: &Table, n: usize) -> Outcome {
        let at = self.page() * PAGE + n;
        let Some(c) = self.candidates.get(at).filter(|_| n < PAGE) else { return Outcome::eat() };
        let text = c.text.clone();
        if self.mode == Mode::Homophone && !self.listing {
            let mut chars = text.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                self.list(table, table.phonetics.homophones(c));
            }
            return Outcome::eat();
        }
        self.reset();
        self.commit(text)
    }

    /// 列出查到的同音字；查無時維持原狀，讓使用者修改。
    fn list(&mut self, table: &Table, chars: Vec<char>) {
        if chars.is_empty() {
            return;
        }
        self.candidates = table
            .typeable_first(chars)
            .into_iter()
            .map(|c| Candidate { text: c.to_string(), code: None })
            .collect();
        self.selected = 0;
        self.listing = true;
    }

    fn press_phonetic(&mut self, table: &Table, key: Key) -> Outcome {
        if let Key::Char(c) = key
            && let Some(code) = phonetics::put(&self.code, c)
        {
            self.code = code;
        }
        if key == Key::Space || matches!(key, Key::Char(c) if phonetics::is_tone(c)) {
            self.list(table, table.phonetics.exact(&self.code));
        }
        Outcome::eat()
    }

    pub fn press(&mut self, table: &Table, key: Key) -> Outcome {
        if !self.is_composing() {
            return match key {
                Key::Char(c) if is_primary_root(c) && !table.is_empty() => {
                    self.set_code(table, c.to_string());
                    Outcome::eat()
                }
                Key::Letter { c, native } if self.full_width || !native => {
                    self.commit(self.literal(c).to_string())
                }
                Key::Char(c) if self.full_width => match to_full_width(c) {
                    Some(c) => self.commit(c.to_string()),
                    None => Outcome::pass(),
                },
                Key::Backspace => {
                    self.backspace();
                    Outcome::pass()
                }
                _ => {
                    self.forget();
                    Outcome::pass()
                }
            };
        }
        if self.mode == Mode::Phonetic
            && !self.listing
            && matches!(key, Key::Char(_) | Key::Letter { .. } | Key::Space)
        {
            return self.press_phonetic(table, key);
        }
        match key {
            Key::Char(c) => return self.press_char(table, c),
            Key::Letter { c, .. } if self.is_english() => {
                self.code.push(c);
                return Outcome::eat();
            }
            Key::Letter { c, .. } => return self.commit_with(c),
            Key::Space => {
                if let Some(cmd) = command_for(&self.code) {
                    self.reset();
                    return Outcome::command(cmd);
                }
                if self.candidates.is_empty() {
                    self.reset(); // 沒有這個字：清掉重打
                } else {
                    return self.choose(table, self.selected % PAGE);
                }
            }
            Key::Enter if self.listing => return self.choose(table, self.selected % PAGE),
            Key::Enter => return Outcome::commit(self.take_code()),
            Key::Escape => self.reset(),
            Key::Backspace => {
                let mut code = self.code.clone();
                // 列出同音字時，先退回剛才打的字碼或注音
                let removed = self.listing || code.pop().is_some();
                match self.mode {
                    Mode::Homophone if code.is_empty() => {
                        self.mode = Mode::Normal;
                        code.push('\'');
                    }
                    Mode::Phonetic if !removed => {
                        self.mode = Mode::Normal;
                        code.push('\'');
                    }
                    _ => {}
                }
                self.set_code(table, code);
            }
            Key::Prev => self.selected = self.selected.saturating_sub(1),
            Key::Next => self.select(self.selected + 1),
            Key::PageUp => self.selected = self.page().saturating_sub(1) * PAGE,
            Key::PageDown => {
                if self.page() + 1 < self.page_count() {
                    self.select((self.page() + 1) * PAGE);
                }
            }
            Key::Tab => {
                if let Some(text) = self.suggestion.take() {
                    self.reset();
                    return self.commit(text);
                }
            }
            Key::Inert => {}
        }
        Outcome::eat()
    }

    fn select(&mut self, at: usize) {
        self.selected = at.min(self.candidates.len().saturating_sub(1));
    }

    fn press_char(&mut self, table: &Table, c: char) -> Outcome {
        if self.listing {
            return match c {
                '0'..='9' => self.choose(table, c as usize - '0' as usize),
                '<' => self.press(table, Key::PageUp),
                '>' => self.press(table, Key::PageDown),
                'a'..='z' | '*' => Outcome::eat(),
                _ => self.commit_then(table, c),
            };
        }
        let longer = format!("{}{c}", self.code);
        let fits = longer.chars().count() <= MAX_CODE;

        if self.code == "'"
            && self.mode == Mode::Normal
            && !table.phonetics.is_empty()
            && !table.has_prefix(&longer)
        {
            if c == ';' {
                self.mode = Mode::Phonetic;
                self.set_code(table, String::new());
                return Outcome::eat();
            }
            if c.is_ascii_lowercase() {
                self.mode = Mode::Homophone;
                self.set_code(table, c.to_string());
                return Outcome::eat();
            }
        }

        if longer.starts_with(",,") && longer.len() > 2 {
            match command_for(&longer) {
                // `,,c` 還可能接成 `,,ct`，等空白鍵才確定
                Some(cmd) if longer != ",,c" => {
                    self.reset();
                    return Outcome::command(cmd);
                }
                Some(_) => {
                    self.set_code(table, longer);
                    return Outcome::eat();
                }
                None => {}
            }
        }
        if c == '*' {
            if fits {
                self.set_code(table, longer);
            }
            return Outcome::eat();
        }
        if is_root(c) && fits && (table.has_prefix(&longer) || self.code.contains('*')) {
            // 萬用字元模式下數字鍵仍用來選字
            if !(c.is_ascii_digit() && self.code.contains('*')) {
                self.set_code(table, longer);
                return Outcome::eat();
            }
        }
        match c {
            '0'..='9' | '-' | '\'' if self.is_english() => {
                self.set_code(table, longer);
                Outcome::eat()
            }
            'a'..='z' => {
                // 超過五碼不可能是中文字，但可以繼續打長英文單字，再用 Enter 送出
                if fits || self.mode == Mode::Normal {
                    self.set_code(table, longer);
                }
                Outcome::eat()
            }
            '0'..='9' => self.choose(table, c as usize - '0' as usize),
            '<' => self.press(table, Key::PageUp),
            '>' => self.press(table, Key::PageDown),
            _ => self.commit_then(table, c),
        }
    }

    /// 組字中打了接不上的標點：先送出首選，再處理這個標點，不必多按空白鍵。
    fn commit_then(&mut self, table: &Table, c: char) -> Outcome {
        if !is_primary_root(c) {
            return self.commit_with(c);
        }
        let Some(chosen) = self.candidates.get(self.selected) else {
            return Outcome::eat();
        };
        if self.is_picking_source() {
            return Outcome::eat();
        }
        let text = chosen.text.clone();
        self.reset();
        let out = self.commit(text);
        self.set_code(table, c.to_string());
        out
    }

    /// 送出首選，後面直接接上這個字元。
    fn commit_with(&mut self, c: char) -> Outcome {
        let Some(chosen) = self.candidates.get(self.selected) else {
            return Outcome::eat();
        };
        if self.is_picking_source() {
            return Outcome::eat();
        }
        let text = format!("{}{}", chosen.text, self.literal(c));
        self.reset();
        self.commit(text)
    }

    /// 查無此字：當成正在打英文單字，數字與大寫字母直接接在後面。
    fn is_english(&self) -> bool {
        self.mode == Mode::Normal
            && self.candidates.is_empty()
            && !self.code.contains('*')
            && self.code.starts_with(|c: char| c.is_ascii_lowercase())
    }

    /// 還在選「拿來查同音的字」，這時的候選字不是要送出的字。
    fn is_picking_source(&self) -> bool {
        self.mode == Mode::Homophone && !self.listing
    }

    fn literal(&self, c: char) -> char {
        if self.full_width { to_full_width(c).unwrap_or(c) } else { c }
    }

    fn set_code(&mut self, table: &Table, code: String) {
        self.selected = 0;
        self.listing = false;
        self.candidates = if code.is_empty() || self.mode == Mode::Phonetic {
            vec![]
        } else if code.contains('*') {
            table
                .wildcard(&code, WILDCARD_LIMIT)
                .into_iter()
                .map(|(text, code)| Candidate { text, code: Some(code) })
                .collect()
        } else {
            lookup(table, &code)
                .into_iter()
                .map(|text| Candidate { text, code: None })
                .collect()
        };
        self.suggestion = (self.suggest && self.mode == Mode::Normal && !code.is_empty())
            .then(|| suggest::complete(table, &self.learned, &self.recent, &code))
            .flatten();
        self.code = code;
    }
}

/// 先查完整字碼；查無時才試「加Ｖ輔助選字」，所以既有拆碼一定優先。
fn lookup(table: &Table, code: &str) -> Vec<String> {
    let hits = table.exact(code);
    if !hits.is_empty() {
        return hits;
    }
    let Some((at, last)) = code.char_indices().last() else { return hits };
    let Some(n) = SUFFIX.find(last) else { return hits };
    table.exact(&code[..at]).into_iter().nth(n + 1).into_iter().collect()
}
