//! 工作列的中／英指示圖示與右鍵選單。

use crate::{guard, menu};
use crate::service::Service;
use crate::window::{dword, wide};
use ushiamy_shared::{CLSID_SERVICE, NAME};
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Ole::{CONNECT_E_ADVISELIMIT, CONNECT_E_CANNOTCONNECT, CONNECT_E_NOCONNECTION};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, BSTR, ComObject, GUID, IUnknown, Interface, Ref, Result, implement, w};

const COOKIE: u32 = 1;

#[implement(ITfLangBarItemButton, ITfSource)]
pub struct Button {
    service: ComObject<Service>,
    sink: RefCell<Option<ITfLangBarItemSink>>,
}

impl Button {
    pub fn new(service: ComObject<Service>) -> Self {
        Button { service, sink: RefCell::new(None) }
    }

    pub fn refresh(&self) {
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            let _ = unsafe { sink.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP) };
        }
    }

    fn text(&self) -> String {
        match self.service.is_open() {
            true => format!("{NAME}：{}", self.service.lang().label()),
            false => format!("{NAME}：英文"),
        }
    }
}

impl ITfLangBarItem_Impl for Button_Impl {
    fn GetInfo(&self, out: *mut TF_LANGBARITEMINFO) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        let mut info = TF_LANGBARITEMINFO {
            clsidService: CLSID_SERVICE,
            guidItem: GUID_LBI_INPUTMODE,
            dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
            ..Default::default()
        };
        for (to, from) in info.szDescription.iter_mut().take(31).zip(NAME.encode_utf16()) {
            *to = from;
        }
        unsafe { out.write(info) };
        Ok(())
    }
    fn GetStatus(&self) -> Result<u32> {
        Ok(0)
    }
    fn Show(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetTooltipString(&self) -> Result<BSTR> {
        Ok(self.text().as_str().into())
    }
}

impl ITfLangBarItemButton_Impl for Button_Impl {
    fn OnClick(&self, click: TfLBIClick, at: &POINT, _: *const RECT) -> Result<()> {
        guard(|| {
            if click == TF_LBI_CLK_RIGHT {
                menu::show(&self.service, at)
            } else {
                self.service.toggle_open();
                Ok(())
            }
        })
    }
    fn InitMenu(&self, _: Ref<ITfMenu>) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn OnMenuSelect(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetIcon(&self) -> Result<HICON> {
        guard(|| {
            let glyph = if self.service.is_open() { self.service.lang().glyph() } else { "英" };
            glyph_icon(glyph, tray_icon_size(), tray_is_light())
        })
    }
    fn GetText(&self) -> Result<BSTR> {
        Ok(self.text().as_str().into())
    }
}

impl ITfSource_Impl for Button_Impl {
    fn AdviseSink(&self, iid: *const GUID, sink: Ref<IUnknown>) -> Result<u32> {
        guard(|| {
            if iid.is_null() || unsafe { *iid } != ITfLangBarItemSink::IID {
                return Err(CONNECT_E_CANNOTCONNECT.into());
            }
            if self.sink.borrow().is_some() {
                return Err(CONNECT_E_ADVISELIMIT.into());
            }
            let sink = sink.ok()?.cast()?;
            self.sink.replace(Some(sink));
            Ok(COOKIE)
        })
    }
    fn UnadviseSink(&self, cookie: u32) -> Result<()> {
        if cookie != COOKIE || self.sink.take().is_none() {
            return Err(CONNECT_E_NOCONNECTION.into());
        }
        Ok(())
    }
}

/// 以工作列所在螢幕的 DPI 為準，而不是宿主程式的（宿主可能不支援高 DPI）。
fn tray_icon_size() -> i32 {
    let dpi = unsafe {
        FindWindowW(w!("Shell_TrayWnd"), None).map_or(0, |tray| GetDpiForWindow(tray))
    };
    (16 * dpi.max(96) as i32 + 48) / 96
}

pub fn tray_is_light() -> bool {
    dword(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("SystemUsesLightTheme"))
        .is_some_and(|v| v != 0)
}

/// 反白圖示：實心圓角方塊，字的部分鏤空。每次都從字型輪廓重新算圖，
/// 先畫成 4 倍大再縮成帶 alpha 的圖示，任何縮放比例都清晰。
pub fn glyph_icon(glyph: &str, size: i32, light: bool) -> Result<HICON> {
    const SCALE: i32 = 4;
    let big = size * SCALE;
    unsafe {
        let dc = CreateCompatibleDC(None);
        let (bitmap, bits) = dib(dc, big)?;
        let font = CreateFontW(
            -(big * 82 / 100), 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Microsoft JhengHei UI"),
        );
        let old_bitmap = SelectObject(dc, bitmap.into());
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xffffff));
        let mut area = RECT { left: 0, top: 0, right: big, bottom: big };
        DrawTextW(dc, &mut wide(glyph), &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP);
        let _ = GdiFlush();

        let src = std::slice::from_raw_parts(bits, (big * big) as usize);
        let coverage: Vec<u8> = src
            .iter()
            .enumerate()
            .map(|(i, p)| if in_block(i as i32 % big, i as i32 / big, big) { 255 - *p as u8 } else { 0 })
            .collect();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bitmap.into());

        let result = dib(dc, size).and_then(|(color, out)| {
            let out = std::slice::from_raw_parts_mut(out, (size * size) as usize);
            shrink(&coverage, out, size as usize, SCALE as usize, if light { 0x1a } else { 0xff });
            let mask = CreateBitmap(size, size, 1, 1, None);
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: TRUE,
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(mask.into());
            let _ = DeleteObject(color.into());
            icon
        });
        let _ = DeleteDC(dc);
        result
    }
}

/// 圓角方塊內？圓角半徑為邊長的 1/5。
fn in_block(x: i32, y: i32, size: i32) -> bool {
    let r = size / 5;
    let edge = |v: i32| (r - v).max(v - (size - 1 - r)).max(0);
    let (dx, dy) = (edge(x), edge(y));
    dx * dx + dy * dy <= r * r
}

fn shrink(coverage: &[u8], out: &mut [u32], size: usize, scale: usize, ink: u32) {
    for (i, pixel) in out.iter_mut().enumerate() {
        let (x, y) = (i % size * scale, i / size * scale);
        let sum: u32 = (y..y + scale)
            .flat_map(|row| &coverage[row * size * scale + x..][..scale])
            .map(|&v| v as u32)
            .sum();
        let alpha = sum / (scale * scale) as u32;
        *pixel = alpha << 24 | ink << 16 | ink << 8 | ink;
    }
}

unsafe fn dib(dc: HDC, size: i32) -> Result<(HBITMAP, *mut u32)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = unsafe { CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
    Ok((bitmap, bits.cast()))
}
