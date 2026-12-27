#[cfg(target_os = "macos")]
fn main() {
    ushiamy_mac::controller::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("只能在 macOS 上執行");
}
