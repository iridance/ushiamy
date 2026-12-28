//! 把使用者提供的字根表檔案編譯成輸入法要用的檔案。各平台的安裝與匯入共用。

use crate::{Builder, Lang, PHONETICS_FILE, import};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Compiled {
    /// (檔名, 內容)
    pub files: Vec<(&'static str, Vec<u8>)>,
    /// 給使用者看的說明，一項一行
    pub report: Vec<String>,
}

impl Compiled {
    fn add(&mut self, lang: Lang, mut table: Builder, user: &str) {
        let (n, bad) = import::read_user(user, &mut table);
        let words = if user.is_empty() { String::new() } else { format!("（含自訂詞 {n} 筆）") };
        self.report.push(format!("{}：{} 筆{words}", lang.label(), table.len()));
        if !bad.is_empty() && lang == Lang::Traditional {
            self.report.push(format!("  user.txt 這些行無法使用，已略過：{bad:?}"));
        }
        self.files.push((lang.file_name(), table.build()));
    }

    /// 讀音來自 `liuphon.tab`。沒有也能打字，所以不算錯誤。
    fn add_phonetics(&mut self, beside: &[PathBuf]) {
        const OFF: &str = "同音字與注音功能不會啟用";
        let found = beside.iter().find_map(|p| fs::read(p.with_file_name("liuphon.tab")).ok());
        self.report.push(match found.map(|data| import::read_phonetics(&data)) {
            Some(Ok(text)) => {
                let line = format!("讀音：{} 組", text.lines().count());
                self.files.push((PHONETICS_FILE, text.into_bytes()));
                line
            }
            Some(Err(e)) => format!("讀音：liuphon.tab {e}，{OFF}"),
            None => format!("讀音：沒有 liuphon.tab，{OFF}"),
        });
    }

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        for (name, data) in &self.files {
            // 先寫暫存檔再改名，正在載入的程式不會讀到一半
            let tmp = dir.join(format!("{name}.tmp"));
            fs::write(&tmp, data)?;
            fs::rename(&tmp, dir.join(name))?;
        }
        Ok(())
    }
}

pub fn is_cin(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cin"))
}

/// 自訂詞檔不存在時視為空的。
pub fn read_user_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// 只有繁體模式。`user`：要編進字根表的自訂詞，載入時才用 `Table::add_user` 加入的平台給空字串。
/// `beside`：到這些檔案的旁邊找讀音資料。
pub fn compile_cin(path: &Path, user: &str, beside: &[PathBuf]) -> Result<Compiled, String> {
    let mut table = Builder::default();
    if import::read_cin(&read_text(path)?, &mut table) == 0 {
        return Err("這個 .cin 裡沒有可用的字碼".into());
    }
    let mut out = Compiled::default();
    out.add(Lang::Traditional, table, user);
    out.add_phonetics(beside);
    Ok(out)
}

/// 官方 `liu-uni.tab`；同目錄的簡體、打繁出簡、日文有就一併匯入。
pub fn compile_tab(main: &Path, user: &str, beside: &[PathBuf]) -> Result<Compiled, String> {
    let mut out = Compiled::default();
    for (lang, path) in [
        (Lang::Traditional, main.to_path_buf()),
        (Lang::Simplified, main.with_file_name("liu-uni2.tab")),
        (Lang::TradToSimp, main.with_file_name("liu-uni3.tab")),
        (Lang::Japanese, main.with_file_name("liu-uni4.tab")),
    ] {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let data = match fs::read(&path) {
            Ok(d) => d,
            Err(_) if lang != Lang::Traditional => {
                out.report.push(format!("{}：沒有 {name}，略過", lang.label()));
                continue;
            }
            Err(e) => return Err(format!("讀不到 {}：{e}", path.display())),
        };
        let mut table = Builder::default();
        import::read_tab(&data, &mut table).map_err(|e| format!("{name}：{e}"))?;
        out.add(lang, table, user);
    }
    out.add_phonetics(beside);
    Ok(out)
}

fn read_text(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("讀不到 {}：{e}", path.display()))?;
    let utf16 = |f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data[2..].as_chunks().0.iter().map(|&b| f(b)).collect();
        String::from_utf16(&units).ok()
    };
    match data.get(..2) {
        Some([0xff, 0xfe]) => utf16(u16::from_le_bytes),
        Some([0xfe, 0xff]) => utf16(u16::from_be_bytes),
        _ => String::from_utf8(data).ok(),
    }
    .ok_or_else(|| "文字編碼不是 UTF-8 或 UTF-16，請先轉存成 UTF-8".into())
}
