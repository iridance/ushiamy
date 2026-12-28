use ushiamy_engine::{import, *};

/// 自編的小字表，不含官方資料。
fn table() -> Table {
    let mut b = Builder::default();
    for (code, text) in [
        ("a", "對"), ("feba", "對"), ("mhu", "精"), ("mhu", "睛"), ("ewd", "甲"), ("ewd", "乙"),
        ("ewdv", "雞"), (",", "，"), (",,", "「"), (".", "。"), ("a,", "あ"), ("cox", "自訂詞組"),
    ] {
        assert!(b.add(code, text));
    }
    for i in 0..23 {
        b.add("z", &char::from_u32(0x4e00 + i).unwrap().to_string());
    }
    for (code, text) in [("mnfo", "瞎"), ("cofu", "蝦"), ("dad", "大"), ("'", "、"), ("''", "“")] {
        b.add(code, text);
    }
    let mut t = Table::from_bytes(&b.build()).unwrap();
    t.phonetics = Phonetics::from_text("vu8 鰕蝦瞎\n284 大\n294 大代\n1 ㄅ\n");
    t
}

fn type_keys(s: &mut Session, t: &Table, keys: &str) -> String {
    let mut out = String::new();
    for c in keys.chars() {
        let key = match c {
            ' ' => Key::Space,
            '\n' => Key::Enter,
            '\x08' => Key::Backspace,
            '\x1b' => Key::Escape,
            c => Key::Char(c),
        };
        out += &s.press(t, key).commit.unwrap_or_default();
    }
    out
}

fn typed(keys: &str) -> String {
    type_keys(&mut Session::default(), &table(), keys)
}

#[test]
fn space_commits_first_and_digits_pick() {
    assert_eq!(typed("mhu "), "精");
    assert_eq!(typed("mhu0"), "精");
    assert_eq!(typed("mhu1"), "睛");
    assert_eq!(typed("mhu5"), "", "不存在的選字不送出");
}

#[test]
fn suffix_v_selects_but_real_code_wins() {
    assert_eq!(typed("mhuv "), "睛");
    assert_eq!(typed("mhur "), "", "沒有第 2 選字");
    assert_eq!(typed("ewdv "), "雞");
}

#[test]
fn editing_keys() {
    assert_eq!(typed("mhx\x08u "), "精");
    assert_eq!(typed("mhu\x1ba "), "對");
    assert_eq!(typed("hello\n"), "hello");
    assert_eq!(typed("qqq a "), "對", "無此字時空白鍵清除");
    assert_eq!(typed("cox "), "自訂詞組");
}

#[test]
fn long_english_words() {
    assert_eq!(typed("internationalization\n"), "internationalization");
    assert_eq!(typed("covid19\n"), "covid19");
    assert_eq!(typed("qon't\n"), "qon't");
    assert_eq!(typed("qe-mail\n"), "qe-mail");
    assert_eq!(typed("keyboard\x08\x08\x08\x08\x08\n"), "key");
    assert_eq!(typed("abcdefgh a "), "對", "查無此字時空白鍵清除");
    let (t, mut s) = (table(), Session::default());
    type_keys(&mut s, &t, "github");
    s.press(&t, Key::Letter { c: 'H', native: true });
    assert_eq!(type_keys(&mut s, &t, "ub\n"), "githubHub");
}

#[test]
fn punctuation_flows() {
    assert_eq!(typed("mhu, "), "精，");
    assert_eq!(typed("a, "), "あ", "表內有此碼時不可提前送出");
    assert_eq!(typed("mhu!"), "精!");
}

#[test]
fn paging() {
    let (t, mut s) = (table(), Session::default());
    type_keys(&mut s, &t, "z>>");
    assert_eq!((s.page(), s.page_count(), s.page_items().len()), (2, 3, 3));
    type_keys(&mut s, &t, ">");
    assert_eq!(s.page(), 2);
    type_keys(&mut s, &t, "<");
    assert_eq!(type_keys(&mut s, &t, "3"), char::from_u32(0x4e00 + 13).unwrap().to_string());
}

#[test]
fn commands() {
    let t = table();
    let last = |keys: &str| {
        let mut s = Session::default();
        let mut got = None;
        for c in keys.chars() {
            let key = if c == ' ' { Key::Space } else { Key::Char(c) };
            got = s.press(&t, key).command;
        }
        (got, s.is_composing())
    };
    assert_eq!(last(",,t"), (Some(Command::Lang(Lang::Traditional)), false));
    assert_eq!(last(",,c"), (None, true));
    assert_eq!(last(",,c "), (Some(Command::Lang(Lang::Simplified)), false));
    assert_eq!(last(",,ct"), (Some(Command::Lang(Lang::TradToSimp)), false));
    assert_eq!(last(",,j"), (Some(Command::Lang(Lang::Japanese)), false));
    assert_eq!(last(",,sp"), (Some(Command::ToggleHints), false));
}

#[test]
fn wildcard_and_shortest() {
    let (t, mut s) = (table(), Session::default());
    type_keys(&mut s, &t, "f*a");
    assert_eq!(s.candidates(), [Candidate { text: "對".into(), code: Some("feba".into()) }]);
    assert_eq!(t.shortest_code("對").as_deref(), Some("a"));
    assert_eq!(t.shortest_code("無"), None);
}

#[test]
fn idle_keys_pass_through() {
    let (t, mut s) = (table(), Session::default());
    for key in [Key::Space, Key::Enter, Key::Backspace, Key::Char('1'), Key::Char('A'), Key::Inert] {
        assert!(!s.would_handle(&t, key) && !s.press(&t, key).handled, "{key:?}");
    }
    assert!(!s.would_handle(&Table::default(), Key::Char('a')), "沒有字根表時不可吃字");
    s.full_width = true;
    assert_eq!(s.press(&t, Key::Char('A')).commit.as_deref(), Some("Ａ"));
}

#[test]
fn letters_are_never_roots() {
    let (t, mut s) = (table(), Session::default());
    let letter = |c, native| Key::Letter { c, native };
    assert!(!s.press(&t, letter('A', true)).handled, "應用程式自己會打出來");
    assert_eq!(s.press(&t, letter('a', false)).commit.as_deref(), Some("a"));
    assert!(!s.is_composing());
    type_keys(&mut s, &t, "mhu");
    assert_eq!(s.press(&t, letter('a', false)).commit.as_deref(), Some("精a"));
    assert!(!s.is_composing());
    s.full_width = true;
    assert_eq!(s.press(&t, letter('A', true)).commit.as_deref(), Some("Ａ"));
}

#[test]
fn homophones() {
    assert_eq!(typed("'mnfo 1"), "瞎", "打得出來的字排前面");
    assert_eq!(typed("'mnfo 0"), "蝦");
    assert_eq!(typed("'mnfo  "), "蝦");
    assert_eq!(typed("'mnfo \n"), "蝦");
    assert_eq!(typed("'dad 1"), "代", "破音字列出所有讀音");
    assert_eq!(typed("'mhu "), "", "沒有讀音資料的字");
    assert_eq!(typed("'mnfo,"), "", "還沒列出同音字時不可送出");
    assert_eq!(typed("'mnfo , "), "蝦，");
    assert_eq!(typed("' "), "、");
    assert_eq!(typed("'' "), "“");
    assert_eq!(typed("'m\x08 "), "、");
    assert_eq!(typed("'mnfo\n"), "'mnfo");
    let (t, mut s) = (table(), Session::default());
    type_keys(&mut s, &t, "'mnfo ");
    let hint = |s: &Session| s.hint(&t, &s.candidates()[0], false, false);
    assert_eq!(hint(&s), "COFU", "列出同音字時顯示字碼");
    assert_eq!(s.display(), "'mnfo");
    type_keys(&mut s, &t, "\x08");
    assert_eq!(hint(&s), "");
    assert_eq!(s.candidates()[0].text, "瞎");
}

#[test]
fn phonetic_lookup() {
    assert_eq!(typed("';vu8 0"), "蝦");
    assert_eq!(typed("';8uv 0"), "蝦", "順序打錯也能辨識");
    assert_eq!(typed("';1vu8 0"), "蝦", "同類符號以新的取代");
    assert_eq!(typed("';2841"), "", "只有一個字");
    assert_eq!(typed("';2940"), "大");
    assert_eq!(typed("';1  "), "ㄅ");
    assert_eq!(typed("';vu8\n"), "ㄒㄧㄚ");
    assert_eq!(typed("';\x08 "), "、");
    let (t, mut s) = (table(), Session::default());
    type_keys(&mut s, &t, "';");
    assert_eq!((s.is_composing(), s.display()), (true, "';".into()));
    type_keys(&mut s, &t, "vu84");
    assert_eq!((s.candidates().len(), s.display()), (0, "ㄒㄧㄚˋ".into()), "查無讀音時可以修改");
    assert_eq!(t.phonetics.readings('大'), ["ㄉㄚˋ", "ㄉㄞˋ"]);
}

#[test]
fn no_phonetics_keeps_old_behaviour() {
    let mut t = table();
    t.phonetics = Phonetics::default();
    assert_eq!(type_keys(&mut Session::default(), &t, "';"), "、;");
}

/// 隨機按鍵：不可 panic，且 would_handle 必須與 press 一致。
#[test]
fn random_keys_are_consistent() {
    let (t, mut s) = (table(), Session::default());
    let chars: Vec<char> = "amnfohuvewd284zcox,.'[]*<>0159;/-!A".chars().collect();
    let other = [Key::Space, Key::Enter, Key::Backspace, Key::Escape, Key::Prev, Key::Next,
        Key::PageUp, Key::PageDown, Key::Inert,
        Key::Letter { c: 'a', native: false }, Key::Letter { c: 'A', native: true }];
    let mut x = 0x2545_f491_u32;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let n = x as usize % (chars.len() * 2 + other.len());
        let key = other.get(n).copied().unwrap_or_else(|| Key::Char(chars[(n - other.len()) / 2]));
        let expect = s.would_handle(&t, key);
        assert_eq!(s.press(&t, key).handled, expect);
        assert_eq!(s.is_composing(), !s.display().is_empty());
        let _ = s.page_items();
    }
}

#[test]
fn import_text_formats() {
    let mut b = Builder::default();
    assert_eq!(import::read_cin("%ename x\n%chardef begin\nab 鎮\nAB 鎭\n%chardef end\nzz 錯\n", &mut b), 2);
    let (n, bad) = import::read_user("# 註解\naa 我的 公司\n\n1a 不可\nabcdef 太長\n", &mut b);
    assert_eq!((n, bad), (1, vec![4, 5]));
    let t = Table::from_bytes(&b.build()).unwrap();
    assert_eq!(t.exact("ab"), ["鎮", "鎭"]);
    assert_eq!(t.exact("aa"), ["我的 公司"]);
}

/// 載入時才加入自訂詞，結果要和一起編譯的相同
fn assert_same_as_compiled(base: &[(&str, &str)], user: &str) {
    let build = |user: &str| {
        let mut b = Builder::default();
        for (code, text) in base {
            b.add(code, text);
        }
        import::read_user(user, &mut b);
        Table::from_bytes(&b.build()).unwrap()
    };
    let (compiled, mut merged) = (build(user), build(""));
    merged.add_user(user);
    assert_eq!(merged.len(), compiled.len());
    assert_eq!(merged.wildcard("*", usize::MAX), compiled.wildcard("*", usize::MAX));
    for (code, _) in compiled.wildcard("*", usize::MAX).into_iter().map(|(t, c)| (c, t)) {
        assert_eq!(merged.exact(&code), compiled.exact(&code), "{code}");
    }
}

#[test]
fn user_words_are_added_on_load() {
    let base = [("ab", "鎮"), ("ab", "舊詞組"), ("cd", "乙"), ("cd", "甲")];
    let user = "\u{feff}# 註解\r\nab 新詞組\r\nab 舊詞組\r\nAB 鎮\r\ncd 丙\r\naa 我的 公司\r\naa 我的 公司\r\n1a 不可\r\nzz 尾\r\n";
    assert_same_as_compiled(&base, user);
    let mut t = Table::default();
    t.add_user(user);
    assert!(t.is_empty(), "沒有字根表時不可只剩自訂詞");
}

#[test]
fn corrupt_files_are_rejected() {
    assert!(Table::from_bytes(b"").is_err());
    assert!(Table::from_bytes(b"USHIAMY1\xff\xff\xff\xff\0\0\0\0").is_err());
    assert!(import::read_phonetics(&[0; 3000]).is_err());
    assert!(import::read_tab(&[0; 3000], &mut Builder::default()).is_err());
}

/// 需要本機已安裝官方嘸蝦米：`USHIAMY_TAB_DIR=... cargo test -- --ignored`
#[test]
#[ignore]
fn official_tables() {
    let dir = std::env::var("USHIAMY_TAB_DIR").expect("USHIAMY_TAB_DIR");
    let phonetics = import::read_phonetics(&std::fs::read(format!("{dir}/liuphon.tab")).unwrap()).unwrap();
    let load = |name: &str| {
        let mut b = Builder::default();
        let n = import::read_tab(&std::fs::read(format!("{dir}/{name}")).unwrap(), &mut b).unwrap();
        println!("{name}: {n}");
        let mut t = Table::from_bytes(&b.build()).unwrap();
        t.phonetics = Phonetics::from_text(&phonetics);
        t
    };
    let trad = load("liu-uni.tab");
    // 官方手冊中的例子
    let go = |t: &Table, keys: &str| type_keys(&mut Session::default(), t, keys);
    assert_eq!(go(&trad, "oek cofu mhu1mhuv ewdv feba , "), "嘸蝦睛睛雞對，");
    assert_eq!(trad.shortest_code("對").as_deref(), Some("a"));
    assert_eq!(go(&load("liu-uni3.tab"), "cofu "), "虾");
    for (c, reading) in [('蝦', "ㄒㄧㄚ"), ('中', "ㄓㄨㄥ"), ('有', "ㄧㄡˇ"), ('二', "ㄦˋ"), ('女', "ㄋㄩˇ")] {
        assert!(trad.phonetics.readings(c).contains(&reading.to_string()), "{c}");
    }
    let first = |t: &Table, keys: &str| {
        let mut s = Session::default();
        type_keys(&mut s, t, keys);
        s.candidates().iter().map(|c| c.text.clone()).collect::<Vec<_>>()
    };
    assert!(first(&trad, "'mnfo ").contains(&"蝦".to_string()));
    assert_eq!(first(&trad, "'mnfo "), first(&trad, "';vu8 "));
    println!("{:?}\n{:?}", first(&trad, "';vu8 "), first(&load("liu-uni3.tab"), "';vu8 "));
    let (mut merged, before) = (load("liu-uni.tab"), trad.exact("ab"));
    merged.add_user("ab 自訂詞組\nab 對\n");
    assert_eq!(merged.len(), trad.len() + 2);
    assert_eq!(merged.exact("ab"), [before, vec!["自訂詞組".into(), "對".into()]].concat());
    let simp = load("liu-uni2.tab");
    assert_eq!(go(&simp, "cfa "), "虾");
    assert!(simp.exact("ogl").contains(&"呒".to_string()));
    assert_eq!(go(&load("liu-uni4.tab"), "fqo a, "), "畑あ");
    for cmd in [",,t", ",,c", ",,ct", ",,j", ",,s", ",,sp"] {
        assert!(!trad.has_prefix(cmd), "指令 {cmd} 與字碼衝突");
    }
}

/// 自動完成用的小字表：字碼為虛構
fn suggest_table() -> Table {
    let mut b = Builder::default();
    for (code, text) in [
        ("qa", "有"), ("wabc", "限"), ("wab", "玩"), ("ea", "公"), ("rabc", "司"), ("ta", "高"),
        ("ya", "麗"), ("wzzz", "菜"), (",", "，"),
    ] {
        assert!(b.add(code, text));
    }
    Table::from_bytes(&b.build()).unwrap()
}

#[test]
fn 自動完成() {
    let t = suggest_table();
    let mut s = Session::default();
    s.suggest = true;
    type_keys(&mut s, &t, "ta yaw");
    assert_eq!(s.suggestion(), None, "還沒送出「麗」");
    s.press(&t, Key::Escape);

    type_keys(&mut s, &t, "ta ya w");
    assert_eq!(s.suggestion(), Some("菜"));
    assert_eq!(s.candidates().len(), 0, "不影響原本的候選字");
    assert_eq!(s.press(&t, Key::Tab).commit.as_deref(), Some("菜"));
    assert!(!s.is_composing());

    // 沒有建議時 Tab 照舊：組字中吞掉，閒置時放行
    type_keys(&mut s, &t, "\x1bta");
    let out = s.press(&t, Key::Tab);
    assert!(out.handled && out.commit.is_none() && s.is_composing());
    s.press(&t, Key::Escape);
    assert!(!s.press(&t, Key::Tab).handled);
}

#[test]
fn 自動完成的前文會中斷() {
    let t = suggest_table();
    let after = |f: fn(&mut Session, &Table)| {
        let mut s = Session::default();
        s.suggest = true;
        type_keys(&mut s, &t, "ta ya ");
        f(&mut s, &t);
        type_keys(&mut s, &t, "w");
        s.suggestion().map(String::from)
    };
    assert_eq!(after(|_, _| {}).as_deref(), Some("菜"));
    assert_eq!(after(|s, _| s.forget()), None);
    assert_eq!(after(|s, t| drop(s.press(t, Key::Backspace))), None, "退格刪掉「麗」");
    assert_eq!(after(|s, t| drop(type_keys(s, t, "ta \x08"))).as_deref(), Some("菜"), "刪掉多打的字");
    assert_eq!(after(|s, t| drop(type_keys(s, t, ", "))), None, "標點隔開");
    assert_eq!(after(|s, t| drop(type_keys(s, t, "ok\n"))), None, "英文隔開");
}

#[test]
fn 自動完成預設關閉() {
    let mut s = Session::default();
    type_keys(&mut s, &suggest_table(), "ta ya w");
    assert_eq!(s.suggestion(), None);
}
