//! 開發用：把官方 .tab 目錄編成 .ushiamy。用法：compile <來源目錄> <輸出目錄>
use ushiamy_engine::{Builder, Lang, PHONETICS_FILE, import};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let names = ["liu-uni.tab", "liu-uni2.tab", "liu-uni3.tab", "liu-uni4.tab"];
    for (lang, name) in Lang::ALL.into_iter().zip(names) {
        let mut b = Builder::default();
        import::read_tab(&std::fs::read(format!("{}/{name}", args[1])).unwrap(), &mut b).unwrap();
        std::fs::write(format!("{}/{}", args[2], lang.file_name()), b.build()).unwrap();
    }
    let phonetics = import::read_phonetics(&std::fs::read(format!("{}/liuphon.tab", args[1])).unwrap()).unwrap();
    std::fs::write(format!("{}/{PHONETICS_FILE}", args[2]), phonetics).unwrap();
}
