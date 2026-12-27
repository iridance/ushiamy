//! 自己繪製右鍵選單，跟隨工作列的深淺色。
//!
//! 選單開在宿主程式裡，交給系統畫時顏色會跟著宿主，有的黑有的白。

use crate::langbar::tray_is_light;
use crate::window::wide;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PWSTR, Result, w};

// Segoe MDL2 Assets 的圖形
const CHECK: &str = "\u{e73e}";
const RADIO: &str = "\u{e915}";
const ARROW: &str = "\u{e76c}";

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Mark {
    #[default]
    None,
    Check,
    Radio,
}

/// 一個選單項目的外觀。`label` 空白時為分隔線；`\t` 之後是靠右的快速鍵。
#[derive(Default)]
pub struct Look {
    pub label: &'static str,
    pub mark: Mark,
    pub enabled: bool,
    pub sub: Option<HMENU>,
}

struct Colors {
    back: COLORREF,
    hover: COLORREF,
    text: COLORREF,
    dim: COLORREF,
    line: COLORREF,
}

impl Colors {
    fn current() -> Colors {
        let gray = |v: u32| COLORREF(v << 16 | v << 8 | v);
        let [back, hover, text, dim, line] =
            if tray_is_light() { [0xf9, 0xe5, 0x1b, 0x9a, 0xd6] } else { [0x2c, 0x43, 0xff, 0x80, 0x4a] };
        Colors { back: gray(back), hover: gray(hover), text: gray(text), dim: gray(dim), line: gray(line) }
    }
}

/// 選單的擁有者視窗，負責繪製。要活得比選單久。
pub struct Painter {
    hwnd: HWND,
    colors: Colors,
    back: HBRUSH,
    text: HFONT,
    icon: HFONT,
    dpi: i32,
    /// 高對比模式有使用者自訂的配色，交給系統畫
    system: bool,
    looks: Vec<Look>,
}

impl Painter {
    pub fn new(at: &POINT) -> Result<Box<Painter>> {
        unsafe {
            // 開在選單的位置，DPI 才會是那個螢幕的
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, at.x, at.y, 0, 0, None, None,
                Some(crate::module().into()), None,
            )?;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
            let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, metrics.cbSize,
                Some((&raw mut metrics).cast()), 0, dpi);
            let font = metrics.lfMenuFont;
            let mut icon = LOGFONTW { lfHeight: font.lfHeight, lfCharSet: DEFAULT_CHARSET, ..Default::default() };
            for (to, from) in icon.lfFaceName.iter_mut().zip("Segoe MDL2 Assets".encode_utf16()) {
                *to = from;
            }
            let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
            let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize,
                Some((&raw mut contrast).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let colors = Colors::current();
            let painter = Box::new(Painter {
                hwnd,
                back: CreateSolidBrush(colors.back),
                colors,
                text: CreateFontIndirectW(&font),
                icon: CreateFontIndirectW(&icon),
                dpi: dpi as i32,
                system: contrast.dwFlags.contains(HCF_HIGHCONTRASTON),
                looks: vec![],
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&raw const *painter) as _);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, owner_proc as *const () as _);
            Ok(painter)
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// 把項目加到選單最後面。`id` 是選取後的回傳值。
    pub fn append(&mut self, menu: HMENU, id: usize, look: Look) -> Result<()> {
        let mut kind = MENU_ITEM_TYPE(0);
        if look.label.is_empty() {
            kind |= MFT_SEPARATOR;
        }
        if look.mark == Mark::Radio {
            kind |= MFT_RADIOCHECK;
        }
        if !self.system {
            kind |= MFT_OWNERDRAW;
        }
        let mut state = MENU_ITEM_STATE(0);
        if look.mark != Mark::None {
            state |= MFS_CHECKED;
        }
        if !look.enabled {
            state |= MFS_DISABLED;
        }
        // 自己畫也要留著文字，螢幕報讀程式才讀得到
        let text = HSTRING::from(look.label);
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_DATA | MIIM_STRING | MIIM_SUBMENU,
            fType: kind,
            fState: state,
            wID: id as u32,
            hSubMenu: look.sub.unwrap_or_default(),
            dwItemData: self.looks.len(),
            dwTypeData: PWSTR(text.as_ptr().cast_mut()),
            ..Default::default()
        };
        self.looks.push(look);
        unsafe { InsertMenuItemW(menu, u32::MAX, true, &info) }
    }

    /// 項目以外的邊緣
    pub fn paint_edges(&self, menu: HMENU) -> Result<()> {
        if self.system {
            return Ok(());
        }
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: self.back,
            ..Default::default()
        };
        unsafe { SetMenuInfo(menu, &info) }
    }

    fn px(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }

    fn measure(&self, item: &mut MEASUREITEMSTRUCT) {
        let Some(look) = self.looks.get(item.itemData) else { return };
        if look.label.is_empty() {
            item.itemHeight = self.px(7) as u32;
            return;
        }
        let mut size = SIZE::default();
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            let old = SelectObject(dc, self.text.into());
            let _ = GetTextExtentPoint32W(dc, &wide(&look.label.replace('\t', "    ")), &mut size);
            SelectObject(dc, old);
            ReleaseDC(Some(self.hwnd), dc);
        }
        item.itemWidth = (size.cx + self.px(48)) as u32;
        item.itemHeight = (size.cy + self.px(10)) as u32;
    }

    fn draw(&self, item: &DRAWITEMSTRUCT) {
        let Some(look) = self.looks.get(item.itemData) else { return };
        let (dc, area, c) = (item.hDC, item.rcItem, &self.colors);
        let fill = |area: &RECT, color| unsafe {
            SetDCBrushColor(dc, color);
            FillRect(dc, area, HBRUSH(GetStockObject(DC_BRUSH).0));
        };
        if look.label.is_empty() {
            fill(&area, c.back);
            let y = (area.top + area.bottom) / 2;
            fill(&RECT { left: area.left + self.px(8), top: y, right: area.right - self.px(8), bottom: y + 1 }, c.line);
            return;
        }
        let hover = look.enabled && item.itemState.0 & ODS_SELECTED.0 != 0;
        fill(&area, if hover { c.hover } else { c.back });
        let write = |text: &str, font: HFONT, left: i32, right: i32, align| unsafe {
            let old = SelectObject(dc, font.into());
            let mut place = RECT { left, right, ..area };
            DrawTextW(dc, &mut wide(text), &mut place, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
        };
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, if look.enabled { c.text } else { c.dim });
        }
        let (left, right) = (area.left + self.px(28), area.right - self.px(20));
        let (label, key) = look.label.split_once('\t').unwrap_or((look.label, ""));
        match look.mark {
            Mark::None => {}
            Mark::Check => write(CHECK, self.icon, area.left, left, DT_CENTER),
            Mark::Radio => write(RADIO, self.icon, area.left, left, DT_CENTER),
        }
        write(label, self.text, left, right, DT_LEFT);
        if !key.is_empty() {
            write(key, self.text, left, right, DT_RIGHT);
        }
        if look.sub.is_some() {
            write(ARROW, self.icon, right, area.right, DT_CENTER);
            // 系統接著會用自己的顏色再畫一次箭頭，擋掉它
            unsafe { ExcludeClipRect(dc, area.left, area.top, area.right, area.bottom) };
        }
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
            for object in [self.back.0, self.text.0, self.icon.0] {
                let _ = DeleteObject(HGDIOBJ(object));
            }
        }
    }
}

unsafe extern "system" fn owner_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let done = crate::guard(|| unsafe {
        let painter = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Painter).as_ref();
        match (msg, painter) {
            (WM_MEASUREITEM, Some(p)) => p.measure(&mut *(lp.0 as *mut MEASUREITEMSTRUCT)),
            (WM_DRAWITEM, Some(p)) => p.draw(&*(lp.0 as *const DRAWITEMSTRUCT)),
            _ => return Ok(false),
        }
        Ok(true)
    });
    match done {
        Ok(true) => LRESULT(1),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
