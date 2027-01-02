//! 錯字修正的氣泡：在錯詞上方，用小箭頭指著它；上方放不下時改放下方。

use crate::panel::{draw, floating, visible_area, width};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::RefCell;

/// 採用的按鍵
const KEY: &str = "空白鍵";
const INSET: f64 = 12.0;
const RADIUS: f64 = 8.0;
/// 箭頭的高度與半寬
const TAIL: f64 = 7.0;
const TAIL_HALF: f64 = 7.0;

#[derive(Default)]
struct Shape {
    text: String,
    font_size: f64,
    /// 箭頭尖端的水平位置
    tail: f64,
    /// 氣泡在錯詞上方，箭頭朝下
    above: bool,
}

pub struct BubbleState {
    shape: RefCell<Shape>,
    on_click: Box<dyn Fn()>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "UshiamyBubbleView"]
    #[ivars = BubbleState]
    pub struct BubbleView;

    impl BubbleView {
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
        fn mouse_down(&self, _event: &NSEvent) {
            (self.ivars().on_click)();
        }
    }
);

impl BubbleView {
    fn paint(&self) {
        let shape = self.ivars().shape.borrow();
        let size = self.bounds().size;
        let height = size.height - TAIL;
        let top = if shape.above { 0.0 } else { TAIL };
        let body = NSRect::new(NSPoint::new(1.0, top + 1.0), NSSize::new(size.width - 2.0, height - 2.0));
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(body, RADIUS, RADIUS);
        let (base, tip) = if shape.above { (height - 1.0, size.height - 1.0) } else { (TAIL + 1.0, 1.0) };
        let arrow = NSBezierPath::bezierPath();
        arrow.moveToPoint(NSPoint::new(shape.tail - TAIL_HALF, base));
        arrow.lineToPoint(NSPoint::new(shape.tail, tip));
        arrow.lineToPoint(NSPoint::new(shape.tail + TAIL_HALF, base));
        arrow.closePath();
        // 先描邊再填滿，箭頭和本體相接處才不會有線
        NSColor::separatorColor().setStroke();
        for p in [&path, &arrow] {
            p.setLineWidth(2.0);
            p.stroke();
        }
        NSColor::windowBackgroundColor().setFill();
        path.fill();
        arrow.fill();

        let font = shape.font_size;
        draw(&shape.text, font, INSET, top, height, &NSColor::labelColor());
        let x = INSET + width(&shape.text, font) + font * 0.7;
        draw(KEY, font * 0.7, x, top, height, &NSColor::secondaryLabelColor());
    }
}

pub struct Bubble {
    panel: Retained<NSPanel>,
    view: Retained<BubbleView>,
}

impl Bubble {
    pub fn new(mtm: MainThreadMarker, on_click: Box<dyn Fn()>) -> Bubble {
        let view = BubbleView::alloc(mtm).set_ivars(BubbleState { shape: RefCell::default(), on_click });
        let view: Retained<BubbleView> = unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO] };
        Bubble { panel: floating(mtm, &view), view }
    }

    /// `word` 是錯詞的螢幕座標（原點在左下）；`level` 是輸入欄位所在視窗的層級。
    pub fn show(&self, mtm: MainThreadMarker, text: String, font_size: f64, word: NSRect, level: NSInteger) {
        let wide = (INSET * 2.0 + width(&text, font_size) + font_size * 0.7 + width(KEY, font_size * 0.7)).ceil();
        let size = NSSize::new(wide, (font_size * 1.8).ceil() + TAIL);
        let work = visible_area(mtm, word);
        let middle = word.origin.x + word.size.width / 2.0;
        let x = (middle - size.width / 2.0).min(work.origin.x + work.size.width - size.width).max(work.origin.x);
        let over = word.origin.y + word.size.height + 1.0;
        let above = over + size.height <= work.origin.y + work.size.height;
        let y = if above { over } else { word.origin.y - 1.0 - size.height };
        let edge = RADIUS + TAIL_HALF;
        let tail = (middle - x).clamp(edge, size.width - edge);
        self.view.ivars().shape.replace(Shape { text, font_size, tail, above });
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

    pub fn text(&self) -> String {
        self.view.ivars().shape.borrow().text.clone()
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }
}
