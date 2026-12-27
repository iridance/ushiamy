//! 向系統登錄並啟用輸入法（Text Input Sources，屬於 Carbon）。

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSString, NSURL};
use std::ffi::c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyBundleID: &'static NSString;
    static kTISPropertyInputSourceID: &'static NSString;
    static kTISPropertyInputSourceIsEnabled: &'static NSString;
    static kTISPropertyInputSourceIsSelectCapable: &'static NSString;
    static kTISPropertyInputSourceLanguages: &'static NSString;
    static kTISPropertyInputSourceType: &'static NSString;
    static kTISPropertyLocalizedName: &'static NSString;
    fn TISRegisterInputSource(url: *const NSURL) -> i32;
    fn TISCreateInputSourceList(filter: *const NSDictionary<NSString, AnyObject>, all: u8) -> *mut NSArray;
    fn TISGetInputSourceProperty(source: *const AnyObject, key: *const NSString) -> *const c_void;
    fn TISEnableInputSource(source: *const AnyObject) -> i32;
    fn TISSelectInputSource(source: *const AnyObject) -> i32;
}

pub fn bundle_id() -> Option<Retained<NSString>> {
    NSBundle::mainBundle().bundleIdentifier()
}

fn sources() -> Vec<Retained<AnyObject>> {
    let Some(id) = bundle_id() else { return vec![] };
    unsafe {
        let value: &AnyObject = &id;
        let filter = NSDictionary::from_slices(&[kTISPropertyBundleID], &[value]);
        // Create 規則：回傳值由我們釋放
        Retained::from_raw(TISCreateInputSourceList(&*filter, 1)).map_or(vec![], |list| list.to_vec())
    }
}

fn text(source: &AnyObject, key: &NSString) -> String {
    let value = unsafe { TISGetInputSourceProperty(source, key).cast::<NSString>().as_ref() };
    value.map(ToString::to_string).unwrap_or_default()
}

fn flag(source: &AnyObject, key: &NSString) -> bool {
    let value = unsafe { TISGetInputSourceProperty(source, key).cast::<objc2_foundation::NSNumber>().as_ref() };
    value.is_some_and(|v| v.as_bool())
}

fn languages(source: &AnyObject) -> String {
    let list = unsafe {
        TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages).cast::<NSArray<NSString>>().as_ref()
    };
    list.map(|l| l.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",")).unwrap_or_default()
}

pub fn describe() -> Vec<String> {
    let one = |s: &Retained<AnyObject>| unsafe {
        format!(
            "{}「{}」{} languages={} enabled={} selectable={}",
            text(s, kTISPropertyInputSourceID),
            text(s, kTISPropertyLocalizedName),
            text(s, kTISPropertyInputSourceType),
            languages(s),
            flag(s, kTISPropertyInputSourceIsEnabled),
            flag(s, kTISPropertyInputSourceIsSelectCapable),
        )
    };
    sources().iter().map(one).collect()
}

/// 登錄目前這個 .app 並加入使用者的輸入法清單；`select` 時順便切換過去。
pub fn install(select: bool) -> Result<(), String> {
    let check = |what: &str, status: i32| match status {
        0 => Ok(()),
        n => Err(format!("{what}失敗（{n}）")),
    };
    check("登錄", unsafe { TISRegisterInputSource(&*NSBundle::mainBundle().bundleURL()) })?;
    let found = sources();
    if found.is_empty() {
        return Err("系統還沒有列出這個輸入法，請登出再登入".into());
    }
    for source in &found {
        check("啟用", unsafe { TISEnableInputSource(&**source) })?;
    }
    // 回報成功不代表真的啟用，由系統的清單確認。輸入模式預設就顯示已啟用，要連本體都啟用才算
    let enabled = || sources().iter().all(|s| flag(s, unsafe { kTISPropertyInputSourceIsEnabled }));
    if !(0..10).any(|_| enabled() || { std::thread::sleep(std::time::Duration::from_millis(300)); false }) {
        return Err("系統沒有啟用，請到「系統設定 → 鍵盤 → 輸入方式」加入「有蝦米」".into());
    }
    if select {
        let usable = found.iter().find(|s| flag(s, unsafe { kTISPropertyInputSourceIsSelectCapable }));
        check("切換", usable.map_or(-1, |s| unsafe { TISSelectInputSource(&**s) }))?;
    }
    Ok(())
}
