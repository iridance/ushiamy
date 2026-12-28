//! 安裝／移除／匯入字根表／改設定。
#[cfg(windows)]
mod app;
#[cfg(any(windows, test))]
mod args;
#[cfg(windows)]
mod pick;
#[cfg(windows)]
mod register;
#[cfg(windows)]
mod running;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    app::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("這個工具只能在 Windows 上執行");
}
