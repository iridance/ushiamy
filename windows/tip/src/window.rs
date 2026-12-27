//! 候選窗：Direct2D 繪製，跟隨系統深淺色、強調色與每螢幕 DPI。

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Once;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, PCWSTR, Result, w};
use windows_numerics::Vector2;

const CLASS: PCWSTR = w!("UshiamyCandidates");
const PAD: f32 = 4.0;
const INSET: f32 = 10.0;
/// 建議旁標示的按鍵
const TAB: &str = "Tab";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub text: String,
    pub hint: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub rows: Vec<Row>,
    pub selected: usize,
    pub page: usize,
    pub pages: usize,
    /// 自動完成的建議，按 Tab 採用
    pub suggestion: Option<String>,
    pub font_size: f32,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None,
            Some((&raw mut value).cast()), Some(&mut size))
    };
    (status == ERROR_SUCCESS).then_some(value)
}

struct Colors {
    back: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    dim: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    on_accent: D2D1_COLOR_F,
    dark: bool,
}

fn rgb(v: u32) -> D2D1_COLOR_F {
    let part = |shift: u32| (v >> shift & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

impl Colors {
    fn current() -> Colors {
        let dark = dword(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
        ) == Some(0);
        // AccentColor 是 0xAABBGGRR
        let accent = dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"))
            .map_or(0x0067c0, |v| (v & 0xff) << 16 | v & 0xff00 | v >> 16 & 0xff);
        let accent = rgb(accent);
        let luminance = 0.299 * accent.r + 0.587 * accent.g + 0.114 * accent.b;
        Colors {
            back: rgb(if dark { 0x2c2c2c } else { 0xf9f9f9 }),
            text: rgb(if dark { 0xffffff } else { 0x1b1b1b }),
            dim: rgb(if dark { 0xa8a8a8 } else { 0x666666 }),
            on_accent: rgb(if luminance > 0.6 { 0x000000 } else { 0xffffff }),
            accent,
            dark,
        }
    }
}

struct Inner {
    hwnd: Cell<HWND>,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: RefCell<Option<ID2D1HwndRenderTarget>>,
    model: RefCell<Model>,
    on_click: Box<dyn Fn(usize)>,
}

pub struct CandidateWindow {
    inner: Rc<Inner>,
    owner: HWND,
}

struct Metrics {
    row: f32,
    label: f32,
    text: f32,
    /// 建議那一行的高度，沒有時為 0
    suggestion: f32,
    width: f32,
    height: f32,
}

impl CandidateWindow {
    pub fn new(owner: HWND, on_click: Box<dyn Fn(usize)>) -> Result<Self> {
        static REGISTER: Once = Once::new();
        let module: HINSTANCE = crate::module().into();
        unsafe {
            REGISTER.call_once(|| {
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DROPSHADOW,
                    lpfnWndProc: Some(window_proc),
                    hInstance: module,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
            });
            let inner = Rc::new(Inner {
                hwnd: Cell::default(),
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                target: RefCell::default(),
                model: RefCell::default(),
                on_click,
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS, None, WS_POPUP, 0, 0, 1, 1,
                (!owner.is_invalid()).then_some(owner), None, Some(module), None,
            )?;
            inner.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::as_ptr(&inner) as _);
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(), size_of_val(&corner) as u32);
            Ok(CandidateWindow { inner, owner })
        }
    }

    /// 擁有者視窗消失時，候選窗也會跟著被系統銷毀，需要重建。
    pub fn usable_for(&self, owner: HWND) -> bool {
        self.owner == owner && unsafe { IsWindow(Some(self.inner.hwnd.get())).as_bool() }
    }

    pub fn hwnd(&self) -> HWND {
        self.inner.hwnd.get()
    }

    /// `caret` 是組字文字的螢幕座標。
    pub fn show(&self, model: Model, caret: RECT) -> Result<()> {
        let hwnd = self.hwnd();
        unsafe {
            let dark = BOOL::from(Colors::current().dark);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);

            let monitor = MonitorFromRect(&caret, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let work = info.rcWork;
            // 先移到目標螢幕，DPI 才會是那個螢幕的。已顯示在該螢幕時不可多移這一次，否則畫面會閃動
            if !IsWindowVisible(hwnd).as_bool() || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != monitor {
                SetWindowPos(hwnd, None, caret.left.clamp(work.left, work.right - 1),
                    caret.bottom.clamp(work.top, work.bottom - 1), 0, 0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
            }
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let m = self.inner.measure(&model)?;
            let (w, h) = ((m.width * scale).ceil() as i32, (m.height * scale).ceil() as i32);
            let gap = (4.0 * scale) as i32;
            let x = caret.left.min(work.right - w).max(work.left);
            let y = if caret.bottom + gap + h <= work.bottom {
                caret.bottom + gap
            } else {
                (caret.top - gap - h).max(work.top)
            };
            self.inner.model.replace(model);
            SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        Ok(())
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
    }
}

impl Drop for CandidateWindow {
    fn drop(&mut self) {
        let hwnd = self.hwnd();
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Inner {
    fn format(&self, size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                w!("Microsoft JhengHei UI"), None, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("zh-TW"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(format)
        }
    }

    fn layout(&self, text: &str, size: f32, height: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&wide(text), &self.format(size)?, 4096.0, height)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok((layout, m.width))
        }
    }

    fn measure(&self, model: &Model) -> Result<Metrics> {
        let size = model.font_size;
        let row = (size * 1.8).ceil();
        let label = size * 1.3;
        let (mut text, mut hint) = (size * 2.0, 0.0f32);
        for r in &model.rows {
            text = text.max(self.layout(&r.text, size, row)?.1);
            if !r.hint.is_empty() {
                hint = hint.max(self.layout(&r.hint, size * 0.7, row)?.1 + size);
            }
        }
        let suggestion = match &model.suggestion {
            Some(s) => {
                text = text.max(self.layout(s, size, row)?.1);
                hint = hint.max(self.layout(TAB, size * 0.7, row)?.1 + size);
                row
            }
            None => 0.0,
        };
        let footer = if model.pages > 1 { size * 1.4 } else { 0.0 };
        Ok(Metrics {
            row,
            label,
            text,
            suggestion,
            width: PAD * 2.0 + INSET * 2.0 + label + text + hint,
            height: PAD * 2.0 + row * model.rows.len() as f32 + suggestion + footer,
        })
    }

    fn target(&self) -> Result<ID2D1HwndRenderTarget> {
        let hwnd = self.hwnd.get();
        let mut area = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut area)?;
            let pixels = D2D_SIZE_U { width: area.right as u32, height: area.bottom as u32 };
            let mut slot = self.target.borrow_mut();
            let target = match slot.take() {
                Some(t) => {
                    if t.GetPixelSize() != pixels {
                        t.Resize(&pixels)?;
                    }
                    t
                }
                None => self.d2d.CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES::default(),
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd,
                        pixelSize: pixels,
                        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                    },
                )?,
            };
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            target.SetDpi(dpi, dpi);
            *slot = Some(target.clone());
            Ok(target)
        }
    }

    fn paint(&self) -> Result<()> {
        let model = self.model.borrow();
        let m = self.measure(&model)?;
        let colors = Colors::current();
        let target = self.target()?;
        let size = model.font_size;
        unsafe {
            let brush = |c: &D2D1_COLOR_F| target.CreateSolidColorBrush(c, None);
            let (text, dim) = (brush(&colors.text)?, brush(&colors.dim)?);
            let (accent, on_accent) = (brush(&colors.accent)?, brush(&colors.on_accent)?);
            let draw = |s: &str, size: f32, x: f32, y: f32, h: f32, brush: &ID2D1SolidColorBrush| -> Result<f32> {
                let (layout, width) = self.layout(s, size, h)?;
                target.DrawTextLayout(Vector2 { X: x, Y: y }, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                Ok(width)
            };
            target.BeginDraw();
            target.Clear(Some(&colors.back));
            // 即使中途出錯也必須 EndDraw
            let drawn = (|| {
                for (i, r) in model.rows.iter().enumerate() {
                    let y = PAD + m.row * i as f32;
                    let active = i == model.selected;
                    if active {
                        let rect = D2D_RECT_F { left: PAD, top: y, right: m.width - PAD, bottom: y + m.row };
                        target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 4.0, radiusY: 4.0 }, &accent);
                    }
                    let (main, side) = if active { (&on_accent, &on_accent) } else { (&text, &dim) };
                    let x = PAD + INSET;
                    draw(&i.to_string(), size * 0.75, x, y, m.row, side)?;
                    draw(&r.text, size, x + m.label, y, m.row, main)?;
                    if !r.hint.is_empty() {
                        draw(&r.hint, size * 0.7, x + m.label + m.text + size, y, m.row, side)?;
                    }
                }
                let below = PAD + m.row * model.rows.len() as f32;
                if let Some(s) = &model.suggestion {
                    let x = PAD + INSET + m.label;
                    draw(s, size, x, below, m.row, &dim)?;
                    draw(TAB, size * 0.7, x + m.text + size, below, m.row, &dim)?;
                }
                if model.pages > 1 {
                    let y = below + m.suggestion;
                    let label = format!("‹  {} / {}  ›", model.page + 1, model.pages);
                    draw(&label, size * 0.65, PAD + INSET, y, size * 1.4, &dim)?;
                }
                Ok(())
            })();
            let ended = target.EndDraw(None, None);
            if ended.is_err() {
                self.target.replace(None); // 顯示卡重設等情況，下次重建
            }
            drawn.and(ended)
        }
    }

    fn click(&self, y: i32) {
        let hit = {
            let model = self.model.borrow();
            let scale = unsafe { GetDpiForWindow(self.hwnd.get()) }.max(96) as f32 / 96.0;
            let row = (y as f32 / scale - PAD) / (model.font_size * 1.8).ceil();
            (row >= 0.0 && (row as usize) < model.rows.len()).then_some(row as usize)
        };
        if let Some(n) = hit {
            (self.on_click)(n);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = crate::guard(|| unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner;
        if ptr.is_null() {
            return Ok(None);
        }
        // 點選可能導致視窗被重建，先多持有一份參考
        Rc::increment_strong_count(ptr);
        let inner = Rc::from_raw(ptr);
        Ok(match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                let _ = inner.paint();
                let _ = EndPaint(hwnd, &ps);
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_LBUTTONUP => {
                inner.click((lp.0 >> 16) as i16 as i32);
                Some(LRESULT(0))
            }
            _ => None,
        })
    });
    match handled {
        Ok(Some(r)) => r,
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

