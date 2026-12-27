//! 開發用：把官方 .tab 目錄編成 .ushiamy。用法：compile <來源目錄> <輸出目錄>
use std::path::Path;
use ushiamy_engine::source::compile_tab;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let main = Path::new(&args[1]).join("liu-uni.tab");
    let compiled = compile_tab(&main, "", std::slice::from_ref(&main)).unwrap();
    compiled.write(Path::new(&args[2])).unwrap();
}
