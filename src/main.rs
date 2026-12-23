#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use quayra::app_controller::AppController;
use quayra::os::windows::single_instance::{
    acquire_single_instance_or_notify, InstanceCheckResult,
};
use quayra::os::windows::taskbar_host;
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--restore") => {
            taskbar_host::force_restore();
            return Ok(());
        }
        Some("--watch") => {
            if let Some(process_id) = args.next().and_then(|id| id.parse().ok()) {
                taskbar_host::restore_after_exit(process_id);
            }
            return Ok(());
        }
        _ => {}
    }

    let _instance_guard = match acquire_single_instance_or_notify() {
        InstanceCheckResult::Primary(guard) => guard,
        InstanceCheckResult::SecondaryNotified => return Ok(()),
    };

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            attributes.with_active(false).with_skip_taskbar(true)
        })
        .select()?;

    AppController::initialize_and_run()
}
