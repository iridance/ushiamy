//! 錯字修正的氣泡：在錯詞上方，用小箭頭指著它；上方放不下時改放下方。

use crate::window::{Colors, text_layout};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Once;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{PCWSTR, Result, w};
use windows_numerics::Vector2;

const CLASS: PCWSTR = w!("UshiamyBubble");
/// 採用的按鍵
const KEY: &str = "空白鍵";
const INSET: f32 = 12.0;
const RADIUS: f32 = 8.0;
/// 箭頭的高度與半寬
const TAIL: f32 = 8.0;
const TAIL_HALF: f32 = 8.0;

/// 位置與大小，以 DIP 計
#[derive(Clone, Copy, Default)]
struct Shape {
    width: f32,
    /// 不含箭頭
    height: f32,
    text: f32,
    /// 箭頭尖端的水平位置
    tail: f32,
    /// 氣泡在錯詞上方，箭頭朝下
    above: bool,
}

struct Inner {
    hwnd: Cell<HWND>,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: RefCell<Option<ID2D1HwndRenderTarget>>,
    text: RefCell<String>,
    font_size: Cell<f32>,
    shape: Cell<Shape>,
    on_click: Box<dyn Fn()>,
}

pub struct Bubble {
    inner: Rc<Inner>,
    owner: HWND,
}

impl Bubble {
    pub fn new(owner: HWND, on_click: Box<dyn Fn()>) -> Result<Self> {
        static REGISTER: Once = Once::new();
        let module: HINSTANCE = crate::module().into();
        unsafe {
            REGISTER.call_once(|| {
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(window_proc),
                    hInstance: module,
                    hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
            });
            let inner = Rc::new(Inner {
                hwnd: Cell::default(),
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                target: RefCell::default(),
                text: RefCell::default(),
                font_size: Cell::default(),
                shape: Cell::default(),
                on_click,
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS, None, WS_POPUP, 0, 0, 1, 1,
                (!owner.is_invalid()).then_some(owner), None, Some(module), None,
            )?;
            inner.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::as_ptr(&inner) as _);
            let bubble = Bubble { inner, owner };
            // 模糊範圍設為空的，視窗才會照每個像素的透明度合成
            let region = CreateRectRgn(0, 0, -1, -1);
            let blur = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: TRUE,
                hRgnBlur: region,
                ..Default::default()
            };
            let result = DwmEnableBlurBehindWindow(hwnd, &blur);
            let _ = DeleteObject(region.into());
            result?;
            Ok(bubble)
        }
    }

    /// 擁有者視窗消失時會一併被系統銷毀，需要重建。
    pub fn usable_for(&self, owner: HWND) -> bool {
        self.owner == owner && unsafe { IsWindow(Some(self.inner.hwnd.get())).as_bool() }
    }

    /// `word` 是錯詞的螢幕座標。
    pub fn show(&self, text: String, font_size: f32, word: RECT) -> Result<()> {
        let inner = &self.inner;
        let hwnd = inner.hwnd.get();
        unsafe {
            let monitor = MonitorFromRect(&word, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let work = info.rcWork;
            // 先移到目標螢幕，DPI 才會是那個螢幕的
            SetWindowPos(hwnd, None, word.left.clamp(work.left, work.right - 1),
                word.top.clamp(work.top, work.bottom - 1), 0, 0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)?;
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let height = (font_size * 1.9).ceil();
            let main = text_layout(&inner.dwrite, &text, font_size, height)?.1;
            let key = text_layout(&inner.dwrite, KEY, font_size * 0.7, height)?.1;
            let width = INSET * 2.0 + main + font_size * 0.8 + key;
            let (w, h) = ((width * scale).ceil() as i32, ((height + TAIL) * scale).ceil() as i32);
            let center = (word.left + word.right) / 2;
            let x = (center - w / 2).min(work.right - w).max(work.left);
            let above = word.top - h >= work.top;
            let y = if above { word.top - h } else { word.bottom };
            let edge = RADIUS + TAIL_HALF;
            let tail = ((center - x) as f32 / scale).min(width - edge).max(edge);
            inner.text.replace(text);
            inner.font_size.set(font_size);
            inner.shape.set(Shape { width, height, text: main, tail, above });
            SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        Ok(())
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.inner.hwnd.get(), SW_HIDE) };
    }
}

impl Drop for Bubble {
    fn drop(&mut self) {
        let hwnd = self.inner.hwnd.get();
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Inner {
    fn target(&self) -> Result<ID2D1HwndRenderTarget> {
        let hwnd = self.hwnd.get();
        let mut area = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut area)?;
            let pixels = D2D_SIZE_U { width: area.right as u32, height: area.bottom as u32 };
            let current = self.target.borrow().clone();
            let target = match current {
                Some(t) => {
                    if t.GetPixelSize() != pixels {
                        t.Resize(&pixels)?;
                    }
                    t
                }
                None => {
                    let t = self.d2d.CreateHwndRenderTarget(
                        &D2D1_RENDER_TARGET_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            ..Default::default()
                        },
                        &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                            hwnd,
                            pixelSize: pixels,
                            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                        },
                    )?;
                    // 透明背景不能用 ClearType
                    t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    self.target.replace(Some(t.clone()));
                    t
                }
            };
            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            target.SetDpi(dpi, dpi);
            Ok(target)
        }
    }

    fn paint(&self) -> Result<()> {
        let (shape, size) = (self.shape.get(), self.font_size.get());
        let colors = Colors::current();
        let target = self.target()?;
        let top = if shape.above { 0.0 } else { TAIL };
        // 箭頭的底邊與尖端；底邊稍微蓋進氣泡，接縫才不會露出來
        let (base, tip) = if shape.above {
            (shape.height - 1.0, shape.height + TAIL)
        } else {
            (TAIL + 1.0, 0.0)
        };
        let point = |x, y| Vector2 { X: x, Y: y };
        unsafe {
            let fill = target.CreateSolidColorBrush(&colors.accent, None)?;
            let ink = target.CreateSolidColorBrush(&colors.on_accent, None)?;
            let tail = self.d2d.CreatePathGeometry()?;
            let sink = tail.Open()?;
            sink.BeginFigure(point(shape.tail - TAIL_HALF, base), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(point(shape.tail, tip));
            sink.AddLine(point(shape.tail + TAIL_HALF, base));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            let main = text_layout(&self.dwrite, &self.text.borrow(), size, shape.height)?.0;
            let key = text_layout(&self.dwrite, KEY, size * 0.7, shape.height)?.0;
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F::default()));
            let rect = D2D_RECT_F { left: 0.0, top, right: shape.width, bottom: top + shape.height };
            target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: RADIUS, radiusY: RADIUS }, &fill);
            target.FillGeometry(&tail, &fill, None);
            target.DrawTextLayout(point(INSET, top), &main, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            ink.SetOpacity(0.8);
            let x = INSET + shape.text + size * 0.8;
            target.DrawTextLayout(point(x, top), &key, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            let ended = target.EndDraw(None, None);
            if ended.is_err() {
                self.target.replace(None); // 顯示卡重設等情況，下次重建
            }
            ended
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
                (inner.on_click)();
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
