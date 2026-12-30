use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, Timer, TimerMode};

use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::monitor::{primary_monitor_metrics, PhysicalRect};
use crate::os::windows::thumbnail::Thumbnail;
use crate::PreviewItemData;

use super::{position_passive_window, AppController, WindowTaskId};

const MAX_PREVIEWS: usize = 6;
const OPEN_DELAY: Duration = Duration::from_millis(350);
const SWITCH_DELAY: Duration = Duration::from_millis(80);
const CLOSE_DELAY: Duration = Duration::from_millis(250);

// Logical geometry of `preview_window.slint`.
const CARD_PITCH: f64 = 216.0;
const CARD_WIDTH: f64 = 212.0;
const WINDOW_PADDING: f64 = 8.0;
const WINDOW_HEIGHT: f64 = 168.0;
const THUMB_TOP: f64 = 36.0;
const THUMB_HEIGHT: f64 = 118.0;

#[derive(Default)]
pub(super) struct PreviewState {
    tasks: RefCell<Vec<WindowTaskId>>,
    thumbnails: RefCell<Vec<Thumbnail>>,
    timer: Timer,
    pointer_inside: Cell<bool>,
}

impl PreviewState {
    pub(super) fn is_open(&self) -> bool {
        !self.tasks.borrow().is_empty()
    }
}

impl AppController {
    pub(super) fn wire_preview_callbacks(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.dock_window
            .on_item_hovered(move |index, hovered, center| {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.dock_item_hovered(index as usize, hovered, center);
                }
            });

        let weak = Rc::downgrade(self);
        self.preview_window.on_hover_changed(move |inside| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.previews.pointer_inside.set(inside);
                if inside {
                    ctrl.previews.timer.stop();
                } else {
                    ctrl.close_previews_later();
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.preview_window.on_activated(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                let task = ctrl.previews.tasks.borrow().get(index as usize).copied();
                ctrl.close_previews();
                if let Some(task) = task {
                    task.activate();
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.preview_window.on_closed(move |index| {
            if let Some(ctrl) = weak.upgrade() {
                let task = ctrl.previews.tasks.borrow().get(index as usize).copied();
                ctrl.close_previews();
                if let Some(task) = task {
                    task.close();
                }
            }
        });
    }

    fn dock_item_hovered(self: &Rc<Self>, index: usize, hovered: bool, center: f32) {
        self.dock_drop.pointer_moved(index, hovered);
        if self.dock_drop.is_active() || !self.domain.borrow().config.dock.window_previews {
            return;
        }
        let has_windows = self
            .dock_task_groups
            .borrow()
            .get(index)
            .is_some_and(|group| !group.is_empty());
        if !hovered || !has_windows {
            self.close_previews_later();
            return;
        }
        let delay = if self.previews.is_open() {
            SWITCH_DELAY
        } else {
            OPEN_DELAY
        };
        let weak = Rc::downgrade(self);
        self.previews
            .timer
            .start(TimerMode::SingleShot, delay, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.open_previews(index, center);
                }
            });
    }

    fn close_previews_later(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.previews
            .timer
            .start(TimerMode::SingleShot, CLOSE_DELAY, move || {
                if let Some(ctrl) = weak.upgrade() {
                    if !ctrl.previews.pointer_inside.get() {
                        ctrl.close_previews();
                        ctrl.update_dock_tuck();
                    }
                }
            });
    }

    pub(super) fn close_previews(&self) {
        self.previews.timer.stop();
        self.previews.pointer_inside.set(false);
        self.previews.thumbnails.borrow_mut().clear();
        if !self.previews.tasks.take().is_empty() {
            let _ = self.preview_window.hide();
        }
    }

    fn open_previews(self: &Rc<Self>, index: usize, center: f32) {
        let tasks: Vec<WindowTaskId> = self
            .dock_task_groups
            .borrow()
            .get(index)
            .map(|group| group.iter().take(MAX_PREVIEWS).copied().collect())
            .unwrap_or_default();
        if tasks.is_empty() {
            self.close_previews();
            return;
        }
        let items: Vec<PreviewItemData> = {
            let open = self.window_tasks.borrow();
            tasks
                .iter()
                .map(|id| {
                    let task = open.iter().find(|task| task.id == *id);
                    PreviewItemData {
                        title: task
                            .map(|task| task.title.as_str())
                            .unwrap_or_default()
                            .into(),
                        active: task.is_some_and(|task| task.active),
                    }
                })
                .collect()
        };

        self.previews.thumbnails.borrow_mut().clear();
        self.preview_window
            .set_items(ModelRc::from(items.as_slice()));
        if self.preview_window.show().is_err() {
            return;
        }
        let Some(host) = extract_hwnd(self.preview_window.window()) else {
            let _ = self.preview_window.hide();
            return;
        };
        self.style_preview_window();

        let metrics = primary_monitor_metrics();
        let px = |logical: f64| (logical * metrics.scale_factor).round() as i32;
        let dock = self.dock_bounds.get();
        let width = px(tasks.len() as f64 * CARD_PITCH + WINDOW_PADDING);
        let height = px(WINDOW_HEIGHT);
        let screen = metrics.monitor_rect;
        let x = dock.x + px(f64::from(center)) - width / 2;
        position_passive_window(
            self.preview_window.window(),
            PhysicalRect {
                x: x.clamp(screen.x, (screen.x + screen.width - width).max(screen.x)),
                // The Dock window has 32 px of headroom above a fully magnified icon.
                y: dock.y + px(30.0) - height,
                width,
                height,
            },
        );
        *self.previews.thumbnails.borrow_mut() = tasks
            .iter()
            .enumerate()
            .filter_map(|(slot, task)| {
                let area = PhysicalRect {
                    x: px(6.0 + slot as f64 * CARD_PITCH + 8.0),
                    y: px(THUMB_TOP),
                    width: px(CARD_WIDTH - 16.0),
                    height: px(THUMB_HEIGHT),
                };
                Thumbnail::show(host, task.hwnd(), area)
            })
            .collect();
        *self.previews.tasks.borrow_mut() = tasks;
    }
}
