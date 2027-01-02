//! 無蝦米 TSF 文字服務（COM in-process server）。
#![cfg(windows)]

mod ai;
mod attribute;
mod bubble;
mod candidate_ui;
mod keys;
mod langbar;
mod menu;
mod menu_style;
mod proofread;
mod service;
mod tables;
mod window;

use ushiamy_shared::CLSID_SERVICE;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::TextServices::ITfTextInputProcessorEx;
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

static MODULE: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn module() -> HMODULE {
    HMODULE(MODULE.load(Ordering::Relaxed) as *mut c_void)
}

/// COM 回呼的邊界：把 panic 變成 E_FAIL，不讓宿主程式跟著當掉。
pub(crate) fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(Err(E_FAIL.into()))
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HMODULE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as isize, Ordering::Relaxed);
    }
    TRUE
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        if out.is_null() || clsid.is_null() || iid.is_null() {
            return E_POINTER;
        }
        *out = std::ptr::null_mut();
        if *clsid != CLSID_SERVICE {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(iid, out)
    }
}

/// 永不卸載：DLL 內有視窗類別與 Direct2D 資源，隨程式結束回收最安全。
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        guard(|| unsafe {
            if out.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            *out = std::ptr::null_mut();
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let service: ITfTextInputProcessorEx = service::Service::new().into();
            service.query(iid, out).ok()
        })
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}
