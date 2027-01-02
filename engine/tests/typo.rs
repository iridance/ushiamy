use ushiamy_engine::typo::{CUT, Memory, TIMES, Typo, find, up_to};

fn typo(text: &str, fresh: usize) -> Option<(usize, String)> {
    find(text, fresh, |_| false).map(|Typo { back, right, .. }| (back, right))
}

#[test]
fn finds_typo_in_last_segment() {
    assert_eq!(typo("我以經到家了", 0), Some((5, "已經".into())));
    assert_eq!(typo("我以經到家了，", 0), Some((6, "已經".into())));
    assert_eq!(typo("我己經", 0), Some((2, "已經".into())));
    assert_eq!(typo("我已經到家了。", 0), None);
    assert_eq!(typo("", 0), None);
    assert_eq!(typo("，。 ", 99), None);
}

#[test]
fn earlier_segments_only_when_fresh() {
    let text = "他己經走了，所以我回家。";
    assert_eq!(typo(text, 0), None);
    assert_eq!(typo(text, 7), None);
    assert_eq!(typo(text, 8), Some((11, "已經".into())));
    // 有好幾個時先提示最前面的
    assert_eq!(typo("我己經說過，自已來", 9), Some((8, "已經".into())));
}

#[test]
fn counts_utf16_units() {
    assert_eq!(typo("己經😀了", 0), Some((5, "已經".into())));
}

#[test]
fn keeps_words_that_only_look_wrong() {
    assert_eq!(typo("從這裡可以經過公園", 0), None);
    assert_eq!(typo("但我們卻不懂的珍惜，", 0), None);
    assert_eq!(typo("連想都沒想", 0), None);
}

#[test]
fn skips_dismissed() {
    assert_eq!(find("自已己經", 0, |t| t.wrong == "自已").map(|t| t.wrong), Some("己經".into()));
}

#[test]
fn remembers_ignored_and_dismissed() {
    let text = "我己經到了";
    let found = find(text, 0, |_| false).unwrap();
    let place = up_to(text, &found, &found.wrong).unwrap();
    assert_eq!(place, "我己經");
    let mut memory = Memory::default();
    for times in 0..TIMES {
        assert!(!memory.skips(text, &found, times));
        memory.count(place.clone(), text);
        assert!(memory.skips(text, &found, times));
    }
    // 刪到那個詞再重打，就從頭提示
    memory.prune(&place, true);
    assert!(!memory.skips(text, &found, 0));
    // 換了位置仍記得關掉的詞
    memory.dismiss(found.wrong.clone());
    memory.forget_places();
    assert!(memory.skips(text, &found, TIMES));
}

#[test]
fn remembers_places_in_cut_text() {
    // 只讀得到一部分時，繼續打字會讓開頭往後移，仍要認得是同一處
    let (old, new) = (format!("{CUT}前面的字己經"), format!("{CUT}面的字己經了"));
    let find = |t: &str| find(t, 0, |_| false).unwrap();
    let mut memory = Memory::default();
    memory.count(up_to(&old, &find(&old), "己經").unwrap(), &old);
    memory.prune(&new, false);
    assert!(memory.skips(&new, &find(&new), 0));
}
