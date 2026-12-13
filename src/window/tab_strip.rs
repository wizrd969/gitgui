use eframe::egui::Rect;
use objc2::{define_class, msg_send, rc::Retained, MainThreadOnly};
use objc2_app_kit::{NSControl, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

define_class!(
    // AppKit excludes native controls from title-bar dragging before egui sees a press.
    #[unsafe(super = NSControl)]
    #[name = "GitGuiTabStrip"]
    pub struct TabStrip;

    impl TabStrip {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            // The rendering view underneath handles clicks, scrolling and tab drags.
            std::ptr::null_mut()
        }

        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            // Skip keyboard traversal while retaining NSControl's native drag exclusion.
            false
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            false
        }
    }
);

impl TabStrip {
    pub fn attach(window: &impl HasWindowHandle) -> Option<Retained<Self>> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // eframe owns this view and calls the app creator on the main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let strip: Retained<Self> =
            unsafe { msg_send![Self::alloc(view.mtm()), initWithFrame: NSRect::ZERO] };
        view.addSubview(&strip);
        Some(strip)
    }

    pub fn cover(&self, rect: Rect, zoom: f32) {
        // Winit's view has its origin at the top left and uses native points.
        let rect = rect * zoom;
        let frame = NSRect::new(
            NSPoint::new(rect.left().into(), rect.top().into()),
            NSSize::new(rect.width().into(), rect.height().into()),
        );
        if self.frame() != frame {
            self.setFrame(frame);
        }
    }
}
