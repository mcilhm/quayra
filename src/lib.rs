#[cfg(windows)]
pub mod app_controller;
pub mod brand_icon;
pub mod features;
pub mod icon_look;
pub mod icon_scaling;
pub mod os;
pub mod ui_bridge;

slint::include_modules!();
