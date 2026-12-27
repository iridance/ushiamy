//! 讀取外部字根表：官方 `liu-uni*.tab`、`.cin`、自訂詞檔。

use crate::Builder;

/// 官方 .tab 的 32 個字根編號，0 為空白（無字根）。
const TAB_ROOTS: &[u8; 32] = b" abcdefghijklmnopqrstuvwxyz,.'[]";
const INDEX: usize = 1024;

/// 解析 `liu-uni*.tab`。回傳加入的筆數。
///
/// 開頭是 1024 個 u16 索引（前兩個字根 → 起始筆），接著是依序排列的：
/// 碼位高 2 bit、兩組 1-bit 旗標、每筆 3 byte（第 3、4 字根各 5 bit + 碼位低 14 bit）。
/// 第一字根不可能是空白，所以索引前幾格被借來存各區段大小。
pub fn read_tab(data: &[u8], out: &mut Builder) -> Result<usize, String> {
    let index = |i: usize| -> Result<usize, String> {
        data.get(i * 2..i * 2 + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
            .ok_or_else(|| "字根表檔案不完整".to_string())
    };
    let (high_at, high_len, count, flag_len) = (index(0)?, index(1)?, index(2)?, index(3)?);
    let low_at = high_at + high_len + flag_len * 2;
    if high_at != INDEX * 2 + 2
        || high_len != count.div_ceil(4)
        || flag_len != count.div_ceil(8)
        || data.len() < low_at + count * 3
    {
        return Err("不支援的 .tab 格式（或檔案損毀）".into());
    }
    let mut added = 0;
    for pair in 32..INDEX {
        let (from, to) = (index(pair)?, index(pair + 1)?);
        if from > to || to > count {
            return Err("字根表索引錯誤".into());
        }
        for i in from..to {
            let high = (data[high_at + i / 4] >> (6 - 2 * (i % 4))) & 3;
            let b = &data[low_at + i * 3..low_at + i * 3 + 3];
            let low = u32::from_be_bytes([0, b[0], b[1], b[2]]);
            let roots = [pair >> 5, pair & 31, (low >> 19) as usize, (low >> 14 & 31) as usize];
            let code: String = roots
                .iter()
                .map(|&r| TAB_ROOTS[r] as char)
                .take_while(|&c| c != ' ')
                .collect();
            if let Some(c) = char::from_u32(u32::from(high) << 14 | low & 0x3fff)
                && out.add(&code, c.encode_utf8(&mut [0; 4]))
            {
                added += 1;
            }
        }
    }
    Ok(added)
}

/// 解析官方 `liuphon.tab`，輸出 `Phonetics::from_text` 的格式。
///
/// 開頭 4 byte 之後是三種鍵盤各 n 筆讀音（每筆 4 個按鍵編號，只用第一種：標準鍵盤）、
/// n+1 個 u16 位移，最後是依讀音分組的字；組內 0xFFFF 之後是罕用字。
pub fn read_phonetics(data: &[u8]) -> Result<String, String> {
    const KEYS: &[u8; 45] = b" abcdefghijklmnopqrstuvwxyz,.'[];/-0123456789";
    let at = |o: usize| data.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    // 檔案沒有記錄 n，但只有正確的 n 會讓位移表的頭尾與檔案長度吻合
    let n = (1..data.len() / 14)
        .find(|n| {
            let offsets = 4 + 12 * n;
            let chars = offsets + 2 * (n + 1);
            at(offsets) == Some(0)
                && at(offsets + 2 * n).is_some_and(|last| last > 0 && chars + 2 * last == data.len())
        })
        .ok_or("不支援的讀音表格式")?;
    let (offsets, chars) = (4 + 12 * n, 4 + 12 * n + 2 * (n + 1));
    let mut out = String::new();
    for i in 0..n {
        let keys = &data[4 + 4 * i..8 + 4 * i];
        for &k in keys.iter().take_while(|&&k| k != 0) {
            out.push(*KEYS.get(k as usize).ok_or("讀音表內容錯誤")? as char);
        }
        out.push(' ');
        let (from, to) = (at(offsets + 2 * i).unwrap_or(0), at(offsets + 2 * i + 2).unwrap_or(0));
        for j in from..to {
            let c = at(chars + 2 * j).ok_or("讀音表內容錯誤")?;
            out.extend(char::from_u32(c as u32).filter(|&c| c != '\u{ffff}'));
        }
        out.push('\n');
    }
    Ok(out)
}

/// 解析 `.cin` 的 `%chardef` 區段。
pub fn read_cin(text: &str, out: &mut Builder) -> usize {
    let mut inside = false;
    let mut added = 0;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("%chardef"), Some(state)) => inside = state == "begin",
            (Some(code), Some(text)) if inside && out.add(code, text) => added += 1,
            _ => {}
        }
    }
    added
}

/// 自訂詞：每行「字碼 空白 字詞」，`#` 開頭為註解。回傳 (加入筆數, 有問題的行號)。
pub fn read_user(text: &str, out: &mut Builder) -> (usize, Vec<usize>) {
    let mut added = 0;
    let mut bad = vec![];
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.split_once(char::is_whitespace) {
            Some((code, text)) if out.add(code, text.trim()) => added += 1,
            _ => bad.push(n + 1),
        }
    }
    (added, bad)
}
