//! The bar has to notice the pointer also above its items, or it would slide away under it.

use std::cell::RefCell;
use std::rc::Rc;

use quayra::{BarItemKind, TopBarWindow};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, PhysicalSize};

struct Offscreen;

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(760, 32));
        Ok(window)
    }
}

#[test]
fn the_pointer_is_noticed_above_items_and_at_the_edge_of_a_hidden_bar() {
    slint::platform::set_platform(Box::new(Offscreen)).unwrap();
    let bar = TopBarWindow::new().unwrap();
    let window = bar.window();
    bar.set_left_items(ModelRc::from([BarItemKind::Launcher].as_slice()));
    bar.show().unwrap();

    let log = Rc::new(RefCell::new(Vec::new()));
    let hovers = log.clone();
    bar.on_hover_changed(move |hovered| hovers.borrow_mut().push(format!("hover {hovered}")));
    let clicks = log.clone();
    bar.on_action(move |item, _| clicks.borrow_mut().push(format!("{item:?}")));
    let take = || {
        slint::platform::update_timers_and_animations();
        std::mem::take(&mut *log.borrow_mut())
    };
    let button = PointerEventButton::Left;

    let item = LogicalPosition::new(20.0, 16.0);
    window.dispatch_event(WindowEvent::PointerMoved { position: item });
    assert_eq!(take(), ["hover true"]);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: item,
        button,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: item,
        button,
    });
    assert_eq!(take(), ["Launcher"]);
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(take(), ["hover false"]);

    bar.set_tucked(true);
    take();
    std::thread::sleep(std::time::Duration::from_millis(250));
    take();
    let edge = LogicalPosition::new(20.0, 1.0);
    window.dispatch_event(WindowEvent::PointerMoved { position: edge });
    assert_eq!(take(), ["hover true"]);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: edge,
        button,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: edge,
        button,
    });
    assert!(take().is_empty(), "a hidden item must not be clicked");
}
