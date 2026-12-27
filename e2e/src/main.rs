//! 端對端測試：不登錄、不需管理員，直接載入 DLL 並透過真正的 TSF 打字。
//! 用法：ushiamy-e2e <DLL 路徑> <截圖輸出目錄>
#[cfg(windows)]
mod test;

fn main() {
    #[cfg(windows)]
    test::main()
}
