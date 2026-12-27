// tip 與 setup 共用的 build script 片段：把圖示與版本資訊編進資源。
/// `icons` 依序編號；`manifest` 是應用程式資訊清單，空字串代表沒有；
/// `file` 與 `description` 是版本資訊裡的檔名與說明，版本取自 Cargo.toml。
fn embed_resources(icons: &[&str], manifest: &str, file: &str, description: &str) {
    use std::{env, path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=../build_resource.rs");
    for name in icons {
        println!("cargo:rerun-if-changed=../../assets/{name}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let assets = env::current_dir().unwrap().join("../../assets");
    let mut script: String = icons
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{} ICON \"{}\"\n", i + 1, assets.join(name).display()))
        .collect();
    if !manifest.is_empty() {
        println!("cargo:rerun-if-changed={manifest}");
        script += &format!("1 24 \"{}\"\n", env::current_dir().unwrap().join(manifest).display()); // RT_MANIFEST
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let part = |name: &str| env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let number = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let file_type = if file.ends_with(".dll") { 2 } else { 1 }; // VFT_DLL、VFT_APP
    // 040404B0：繁體中文、Unicode
    script += &format!(
        r#"1 VERSIONINFO
FILEVERSION {number}
PRODUCTVERSION {number}
FILEOS 0x40004
FILETYPE {file_type}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040404B0"
    BEGIN
      VALUE "CompanyName", "iridance"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{file}"
      VALUE "LegalCopyright", "Copyright (c) 2026 iridance. MIT License."
      VALUE "OriginalFilename", "{file}"
      VALUE "ProductName", "Ushiamy"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0404, 0x04B0
  END
END
"#
    );
    let (rc, object) = (out.join("resource.rc"), out.join("resource.o"));
    std::fs::write(&rc, script).unwrap();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "i686",
        _ => "x86_64",
    };
    let windres = format!("{arch}-w64-mingw32-windres");
    // 說明文字是 UTF-8
    let status = Command::new(&windres).args(["-c", "65001"]).arg(&rc).arg(&object).status().expect(&windres);
    assert!(status.success(), "{windres} 失敗");
    println!("cargo:rustc-link-arg={}", object.display());
}
