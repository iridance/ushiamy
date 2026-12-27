//! 給不顯示系統候選窗的程式（全螢幕遊戲等）讀取候選字的介面。

use crate::guard;
use ushiamy_engine::PAGE;
use ushiamy_shared::GUID_CANDIDATE_UI;
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER};
use windows::Win32::UI::TextServices::*;
use windows_core::{BOOL, BSTR, GUID, Result, implement};

#[derive(Default)]
pub struct Snapshot {
    pub items: Vec<String>,
    pub selected: usize,
    pub document: Option<ITfDocumentMgr>,
}

#[implement(ITfCandidateListUIElement)]
pub struct CandidateUi(pub Rc<RefCell<Snapshot>>);

impl ITfUIElement_Impl for CandidateUi_Impl {
    fn GetDescription(&self) -> Result<BSTR> {
        Ok("Ushiamy candidates".into())
    }
    fn GetGUID(&self) -> Result<GUID> {
        Ok(GUID_CANDIDATE_UI)
    }
    fn Show(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn IsShown(&self) -> Result<BOOL> {
        Ok((!self.0.borrow().items.is_empty()).into())
    }
}

impl ITfCandidateListUIElement_Impl for CandidateUi_Impl {
    fn GetUpdatedFlags(&self) -> Result<u32> {
        Ok(TF_CLUIE_DOCUMENTMGR
            | TF_CLUIE_COUNT
            | TF_CLUIE_SELECTION
            | TF_CLUIE_STRING
            | TF_CLUIE_PAGEINDEX
            | TF_CLUIE_CURRENTPAGE)
    }
    fn GetDocumentMgr(&self) -> Result<ITfDocumentMgr> {
        self.0.borrow().document.clone().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetCount(&self) -> Result<u32> {
        Ok(self.0.borrow().items.len() as u32)
    }
    fn GetSelection(&self) -> Result<u32> {
        Ok(self.0.borrow().selected as u32)
    }
    fn GetString(&self, index: u32) -> Result<BSTR> {
        let data = self.0.borrow();
        data.items.get(index as usize).map(|s| s.as_str().into()).ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetPageIndex(&self, out: *mut u32, size: u32, count: *mut u32) -> Result<()> {
        guard(|| {
            if count.is_null() {
                return Err(E_POINTER.into());
            }
            let pages = self.0.borrow().items.len().div_ceil(PAGE);
            unsafe {
                *count = pages as u32;
                if !out.is_null() {
                    for i in 0..pages.min(size as usize) {
                        *out.add(i) = (i * PAGE) as u32;
                    }
                }
            }
            Ok(())
        })
    }
    fn SetPageIndex(&self, _: *const u32, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCurrentPage(&self) -> Result<u32> {
        Ok((self.0.borrow().selected / PAGE) as u32)
    }
}
