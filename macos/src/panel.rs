//! 候選窗：不搶焦點的浮動面板，跟隨系統深淺色與強調色。

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::RefCell;

const PAD: f64 = 4.0;
const INSET: f64 = 10.0;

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
    pub font_size: f64,
    /// 只顯示一個短訊息（切換中英時的「中」「英」），不顯示候選字
    pub notice: Option<&'static str>,
}

struct Metrics {
    row: f64,
    label: f64,
    text: f64,
    size: NSSize,
}

fn styled(text: &str, size: f64, color: &NSColor) -> Retained<NSAttributedString> {
    unsafe {
        let font = NSFont::systemFontOfSize(size);
        let keys = [NSFontAttributeName, NSForegroundColorAttributeName];
        let values: [&AnyObject; 2] = [&font, color];
        let attributes = NSDictionary::from_slices(&keys, &values);
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(), &NSString::from_str(text), Some(&attributes),
        )
    }
}

pub(crate) fn width(text: &str, size: f64) -> f64 {
    styled(text, size, &NSColor::labelColor()).size().width.ceil()
}

/// 垂直置中畫在 y..y+height 之間
pub(crate) fn draw(text: &str, size: f64, x: f64, y: f64, height: f64, color: &NSColor) {
    let text = styled(text, size, color);
    text.drawAtPoint(NSPoint::new(x, y + (height - text.size().height) / 2.0));
}

impl Model {
    fn measure(&self) -> Metrics {
        let size = self.font_size;
        let row = (size * 1.8).ceil();
        if let Some(notice) = self.notice {
            let side = (width(notice, size) + INSET * 2.0).max(row);
            return Metrics { row, label: 0.0, text: 0.0, size: NSSize::new(side, row) };
        }
        let label = size * 1.3;
        let text = self.rows.iter().map(|r| width(&r.text, size)).fold(size * 2.0, f64::max);
        let hint = self
            .rows
            .iter()
            .filter(|r| !r.hint.is_empty())
            .map(|r| width(&r.hint, size * 0.7) + size)
            .fold(0.0, f64::max);
        let footer = if self.pages > 1 { size * 1.4 } else { 0.0 };
        Metrics {
            row,
            label,
            text,
            size: NSSize::new(
                PAD * 2.0 + INSET * 2.0 + label + text + hint,
                PAD * 2.0 + row * self.rows.len() as f64 + footer,
            ),
        }
    }
}

pub struct ViewState {
    model: RefCell<Model>,
    on_click: Box<dyn Fn(usize)>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "UshiamyCandidateView"]
    #[ivars = ViewState]
    pub struct CandidateView;

    impl CandidateView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.paint();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = {
                let model = self.ivars().model.borrow();
                let row = (point.y - PAD) / model.measure().row;
                (row >= 0.0 && (row as usize) < model.rows.len()).then_some(row as usize)
            };
            if let Some(n) = hit {
                (self.ivars().on_click)(n);
            }
        }
    }
);

impl CandidateView {
    fn paint(&self) {
        let model = self.ivars().model.borrow();
        let m = model.measure();
        let bounds = self.bounds();
        let rounded = |rect: NSRect, r: f64| NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, r, r);
        NSColor::windowBackgroundColor().setFill();
        rounded(bounds, 8.0).fill();
        NSColor::separatorColor().setStroke();
        rounded(bounds.inset_by(0.5), 7.5).stroke();

        let (text, dim) = (NSColor::labelColor(), NSColor::secondaryLabelColor());
        let size = model.font_size;
        if let Some(notice) = model.notice {
            draw(notice, size, (bounds.size.width - width(notice, size)) / 2.0, 0.0, m.row, &text);
            return;
        }
        for (i, r) in model.rows.iter().enumerate() {
            let y = PAD + m.row * i as f64;
            let active = i == model.selected;
            if active {
                NSColor::selectedContentBackgroundColor().setFill();
                let rect = NSRect::new(NSPoint::new(PAD, y), NSSize::new(bounds.size.width - PAD * 2.0, m.row));
                rounded(rect, 5.0).fill();
            }
            let on_accent = NSColor::alternateSelectedControlTextColor();
            let (main, side) = if active { (&on_accent, &on_accent) } else { (&text, &dim) };
            let x = PAD + INSET;
            draw(&i.to_string(), size * 0.75, x, y, m.row, side);
            draw(&r.text, size, x + m.label, y, m.row, main);
            if !r.hint.is_empty() {
                draw(&r.hint, size * 0.7, x + m.label + m.text + size, y, m.row, side);
            }
        }
        if model.pages > 1 {
            let y = PAD + m.row * model.rows.len() as f64;
            let label = format!("‹  {} / {}  ›", model.page + 1, model.pages);
            draw(&label, size * 0.65, PAD + INSET, y, size * 1.4, &dim);
        }
    }
}

trait Inset {
    fn inset_by(self, d: f64) -> NSRect;
}

impl Inset for NSRect {
    fn inset_by(self, d: f64) -> NSRect {
        NSRect::new(
            NSPoint::new(self.origin.x + d, self.origin.y + d),
            NSSize::new(self.size.width - d * 2.0, self.size.height - d * 2.0),
        )
    }
}

pub struct Panel {
    panel: Retained<NSPanel>,
    view: Retained<CandidateView>,
}

impl Panel {
    pub fn new(mtm: MainThreadMarker, on_click: Box<dyn Fn(usize)>) -> Panel {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        let view = CandidateView::alloc(mtm).set_ivars(ViewState { model: RefCell::default(), on_click });
        let view: Retained<CandidateView> = unsafe { msg_send![super(view), initWithFrame: frame] };
        Panel { panel: floating(mtm, &view), view }
    }

    /// `caret` 是組字文字的螢幕座標（原點在左下）；`level` 是輸入欄位所在視窗的層級。
    pub fn show(&self, mtm: MainThreadMarker, model: Model, caret: NSRect, level: NSInteger) {
        let size = model.measure().size;
        let size = NSSize::new(size.width.ceil(), size.height.ceil());
        let work = visible_area(mtm, caret);
        let gap = 4.0;
        let x = caret.origin.x.min(work.origin.x + work.size.width - size.width).max(work.origin.x);
        let below = caret.origin.y - gap - size.height;
        let y = if below >= work.origin.y {
            below
        } else {
            let top = work.origin.y + work.size.height - size.height;
            (caret.origin.y + caret.size.height + gap).min(top)
        };
        self.view.ivars().model.replace(model);
        self.panel.setLevel(level.max(NSPopUpMenuWindowLevel) + 1);
        self.panel.setFrame_display(NSRect::new(NSPoint::new(x, y), size), false);
        self.view.setNeedsDisplay(true);
        self.panel.orderFrontRegardless();
        self.panel.invalidateShadow();
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn frame(&self) -> NSRect {
        self.panel.frame()
    }

    pub fn view(&self) -> &CandidateView {
        &self.view
    }
}

/// 不搶焦點、沒有邊框的浮動面板
pub(crate) fn floating(mtm: MainThreadMarker, view: &NSView) -> Retained<NSPanel> {
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        true,
    );
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setContentView(Some(view));
    panel
}

/// 游標的螢幕座標；應用程式沒有提供時原點是 (0, 0)
pub(crate) fn caret_rect(client: &AnyObject) -> NSRect {
    let mut caret = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
    let _: Option<Retained<AnyObject>> =
        unsafe { msg_send![client, attributesForCharacterIndex: 0usize, lineHeightRectangle: &mut caret] };
    caret
}

/// 是不是某個螢幕裡的位置；(0, 0) 代表應用程式沒有提供
pub(crate) fn on_screen(mtm: MainThreadMarker, p: NSPoint) -> bool {
    let inside = |r: NSRect| {
        p.x >= r.origin.x && p.x < r.origin.x + r.size.width && p.y >= r.origin.y && p.y < r.origin.y + r.size.height
    };
    // 沒有意義的數值常常非常接近 0
    (p.x.abs() >= 0.01 || p.y.abs() >= 0.01) && NSScreen::screens(mtm).iter().any(|s| inside(s.frame()))
}

/// 游標所在螢幕的可用範圍
pub(crate) fn visible_area(mtm: MainThreadMarker, caret: NSRect) -> NSRect {
    let inside = |r: NSRect| {
        let p = caret.origin;
        p.x >= r.origin.x && p.x < r.origin.x + r.size.width && p.y >= r.origin.y && p.y < r.origin.y + r.size.height
    };
    let screens = NSScreen::screens(mtm);
    screens
        .iter()
        .find(|s| inside(s.frame()))
        .or_else(|| NSScreen::mainScreen(mtm))
        .map_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1280.0, 800.0)), |s| s.visibleFrame())
}
