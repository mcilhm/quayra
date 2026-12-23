#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedApp {
    pub name: String,
    pub subtitle: String,
    pub launch_path: String,
    pub args: String,
    pub working_dir: String,
    pub icon_source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Offline,
    Wired,
    Wifi,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// 0.0 to 1.0
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemStatus {
    pub network: Network,
    pub volume: Option<Volume>,
    pub battery: Option<Battery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
}

pub trait PlatformServices {
    fn expand_env(&self, input: &str) -> String;
    fn executable_exists(&self, target: &str) -> bool;
    fn launch_target(&self, target: &str, args: &str, working_dir: &str) -> Result<(), String>;
    fn execute_power(&self, action: PowerAction) -> Result<(), String>;
    fn copy_clipboard_text(&self, text: &str) -> Result<(), String>;
    fn load_icon(&mut self, source_path: &str, size_px: u32) -> Option<RgbaIcon>;
}
