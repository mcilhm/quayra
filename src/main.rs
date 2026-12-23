#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use quayra::app_controller::AppController;
use quayra::os::windows::single_instance::{acquire_single_instance_or_notify, InstanceCheckResult};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _instance_guard = match acquire_single_instance_or_notify() {
        InstanceCheckResult::Primary(guard) => guard,
        InstanceCheckResult::SecondaryNotified => return Ok(()),
    };

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .require_d3d()
        .select()?;

    AppController::initialize_and_run()
}
