include!("../build_resource.rs");

/// 安裝程式是單一 exe，兩種架構的 DLL 都內嵌在裡面（由 build.sh 先編好）。
fn main() {
    embed_resources(&["setup.ico"], "setup.manifest", "UshiamySetup.exe", "有蝦米輸入法安裝程式");
    for (var, target) in [
        ("USHIAMY_DLL_X64", "x86_64-pc-windows-gnullvm"),
        ("USHIAMY_DLL_X86", "i686-pc-windows-gnullvm"),
    ] {
        let dll = std::env::current_dir()
            .unwrap()
            .join(format!("../../target/{target}/release/ushiamy.dll"));
        println!("cargo:rerun-if-changed={}", dll.display());
        println!("cargo:rustc-env={var}={}", dll.display());
    }
}
