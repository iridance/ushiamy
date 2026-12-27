// tip 與 setup 共用的 build script 片段：把圖示依序編進資源。
fn embed_icons(names: &[&str]) {
    use std::{env, path::PathBuf, process::Command};
    for name in names {
        println!("cargo:rerun-if-changed=../../assets/{name}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let assets = env::current_dir().unwrap().join("../../assets");
    let script: String = names
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{} ICON \"{}\"\n", i + 1, assets.join(name).display()))
        .collect();
    let (rc, object) = (out.join("icon.rc"), out.join("icon.o"));
    std::fs::write(&rc, script).unwrap();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "i686",
        _ => "x86_64",
    };
    let windres = format!("{arch}-w64-mingw32-windres");
    let status = Command::new(&windres).arg(&rc).arg(&object).status().expect(&windres);
    assert!(status.success(), "{windres} 失敗");
    println!("cargo:rustc-link-arg={}", object.display());
}
