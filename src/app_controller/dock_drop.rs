//! Files dropped onto an app in the Dock open in that app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::platform::WindowEvent;
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, LogicalPosition, Timer, TimerMode};

use crate::os::traits::PlatformServices;
use crate::os::windows::monitor::pointer_position;
use crate::os::windows::process::{open_in_packaged_app, packaged_app_id, with_files};

use super::{on_ui_thread, AppController};

const FOLLOW_INTERVAL: Duration = Duration::from_millis(30);
/// Every file arrives on its own. The last one is there after this long.
const SETTLE_TIME: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct DropState {
    /// Runs while files are held over the Dock.
    timer: Timer,
    /// The icon under the pointer.
    icon: Cell<Option<usize>>,
    files: RefCell<Vec<String>>,
}

impl DropState {
    pub(super) fn is_active(&self) -> bool {
        self.timer.running()
    }

    pub(super) fn pointer_moved(&self, icon: usize, inside: bool) {
        if inside {
            self.icon.set(Some(icon));
        } else if self.icon.get() == Some(icon) {
            self.icon.set(None);
        }
    }
}

impl AppController {
    pub(super) fn accept_files_on_dock(&self) {
        self.dock_window.window().on_winit_window_event(|_, event| {
            use winit::event::WindowEvent::{DroppedFile, HoveredFile, HoveredFileCancelled};
            match event {
                HoveredFile(_) => on_ui_thread(|ctrl| ctrl.follow_files()),
                HoveredFileCancelled => on_ui_thread(|ctrl| {
                    ctrl.dock_drop.timer.stop();
                    ctrl.release_dock_pointer();
                }),
                DroppedFile(path) => {
                    let path = path.to_string_lossy().into_owned();
                    on_ui_thread(move |ctrl| ctrl.file_dropped(path));
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    /// The Dock does not hear of the pointer during a drag, so tell it: then it comes out, and
    /// the icon under the files grows as usual.
    fn follow_files(&self) {
        if self.dock_drop.is_active() {
            return;
        }
        self.close_previews();
        self.dock_drop
            .timer
            .start(TimerMode::Repeated, FOLLOW_INTERVAL, || {
                on_ui_thread(|ctrl| {
                    if !ctrl.dock_drop.is_active() {
                        return;
                    }
                    let (x, y) = pointer_position();
                    let dock = ctrl.dock_bounds.get();
                    let logical = |pixels: i32| (f64::from(pixels) / ctrl.scale.get()) as f32;
                    let position = LogicalPosition::new(logical(x - dock.x), logical(y - dock.y));
                    let window = ctrl.dock_window.window();
                    window.dispatch_event(WindowEvent::PointerMoved { position });
                });
            });
    }

    fn release_dock_pointer(&self) {
        let window = self.dock_window.window();
        window.dispatch_event(WindowEvent::PointerExited);
    }

    fn file_dropped(&self, path: String) {
        self.dock_drop.files.borrow_mut().push(path);
        self.dock_drop
            .timer
            .start(TimerMode::SingleShot, SETTLE_TIME, || {
                on_ui_thread(|ctrl| {
                    let files = ctrl.dock_drop.files.take();
                    let icon = ctrl.dock_drop.icon.take();
                    ctrl.release_dock_pointer();
                    if let Some(icon) = icon {
                        ctrl.open_in_app(icon, files);
                    }
                });
            });
    }

    /// Folders of the Dock do not say which of their apps is meant, so they take no files.
    fn open_in_app(self: &Rc<Self>, icon: usize, files: Vec<String>) {
        let pin = self.domain.borrow().dock_model.pins().get(icon).cloned();
        let (target, args, working_dir) = match pin {
            Some(pin) if pin.items.is_empty() => (pin.target, pin.args, pin.working_dir),
            Some(_) => return,
            None => match self.running_app(icon) {
                Some((_, target)) => (target, String::new(), String::new()),
                None => return,
            },
        };
        if let Some(app_id) = packaged_app_id(&target).map(str::to_string) {
            // Windows answers only once the app has started.
            std::thread::spawn(move || {
                let result = open_in_packaged_app(&app_id, &files);
                on_ui_thread(move |ctrl| ctrl.report_launch(result));
            });
            return;
        }
        let args = with_files(&args, &files);
        let result = self
            .domain
            .borrow()
            .platform
            .launch_target(&target, &args, &working_dir);
        self.report_launch(result);
    }
}
