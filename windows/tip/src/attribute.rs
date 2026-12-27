//! 組字中文字的顯示屬性：點狀底線。

use crate::guard;
use ushiamy_shared::GUID_DISPLAY_ATTRIBUTE;
use std::cell::Cell;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER, S_FALSE};
use windows::Win32::UI::TextServices::*;
use windows_core::{BSTR, GUID, Result, implement};

#[implement(ITfDisplayAttributeInfo)]
pub struct Info;

impl ITfDisplayAttributeInfo_Impl for Info_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(GUID_DISPLAY_ATTRIBUTE)
    }
    fn GetDescription(&self) -> Result<BSTR> {
        Ok("Ushiamy composition".into())
    }
    fn GetAttributeInfo(&self, out: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        let info =
            TF_DISPLAYATTRIBUTE { lsStyle: TF_LS_DOT, bAttr: TF_ATTR_INPUT, ..Default::default() };
        unsafe { out.write(info) };
        Ok(())
    }
    fn SetAttributeInfo(&self, _: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Reset(&self) -> Result<()> {
        Ok(())
    }
}

/// 只有一個元素的列舉器
#[implement(IEnumTfDisplayAttributeInfo)]
#[derive(Default)]
pub struct Infos {
    done: Cell<bool>,
}

impl IEnumTfDisplayAttributeInfo_Impl for Infos_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(Infos { done: self.done.clone() }.into())
    }
    fn Next(
        &self,
        count: u32,
        out: *mut Option<ITfDisplayAttributeInfo>,
        fetched: *mut u32,
    ) -> Result<()> {
        guard(|| unsafe {
            if out.is_null() {
                return Err(E_POINTER.into());
            }
            let n = u32::from(count > 0 && !self.done.replace(true));
            if n == 1 {
                out.write(Some(Info.into()));
            }
            if !fetched.is_null() {
                *fetched = n;
            }
            if n == count { Ok(()) } else { Err(S_FALSE.into()) }
        })
    }
    fn Reset(&self) -> Result<()> {
        self.done.set(false);
        Ok(())
    }
    fn Skip(&self, count: u32) -> Result<()> {
        if count > 0 {
            self.done.set(true);
        }
        Ok(())
    }
}

pub fn by_guid(guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
    if !guid.is_null() && unsafe { *guid } == GUID_DISPLAY_ATTRIBUTE {
        Ok(Info.into())
    } else {
        Err(E_INVALIDARG.into())
    }
}
