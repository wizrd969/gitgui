#[cfg(target_os = "macos")]
#[path = "../src/window/tab_strip.rs"]
mod tab_strip;

#[cfg(target_os = "macos")]
fn main() {
    use eframe::egui::{pos2, vec2, Rect};
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use raw_window_handle::{AppKitWindowHandle, WindowHandle};
    use std::ptr::NonNull;

    let mtm = MainThreadMarker::new().unwrap();
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(900., 600.)),
    );
    let raw = AppKitWindowHandle::new(NonNull::from(&*view).cast());
    // The test owns the rendering view for the lifetime of the handle.
    let window = unsafe { WindowHandle::borrow_raw(raw.into()) };
    let strip = tab_strip::TabStrip::attach(&window).unwrap();
    assert!(
        strip.acceptsFirstResponder(),
        "AppKit requires an interactive control to exclude its title-bar region"
    );
    assert!(!strip.canBecomeKeyView());
    assert!(!strip.mouseDownCanMoveWindow());
    for zoom in [0.8, 1., 1.5] {
        let rect = Rect::from_min_size(pos2(74. / zoom, 0.), vec2(300., 34.));
        strip.cover(rect, zoom);
        assert_eq!(
            strip.frame(),
            NSRect::new(
                NSPoint::new(74., 0.),
                NSSize::new((300. * zoom).into(), (34. * zoom).into())
            )
        );
        let tab = NSPoint::new(120., 12.);
        assert!(strip.hitTest(tab).is_none());
        assert_eq!(view.hitTest(tab).as_deref(), Some(&*view));
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
