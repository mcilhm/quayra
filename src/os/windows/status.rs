//! Network, volume, and battery state for the top bar.

use std::ffi::c_void;

use windows::core::Result;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA,
};
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, FreeMibTable, GetIfTable2, GetNetworkConnectivityHint,
    NotifyNetworkConnectivityHintChange, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    NetworkConnectivityLevelHintConstrainedInternetAccess,
    NetworkConnectivityLevelHintInternetAccess, NL_NETWORK_CONNECTIVITY_HINT,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::os::traits::{Battery, Network, SystemStatus, Volume};

const INTERFACE_TYPE_ETHERNET: u32 = 6;
const INTERFACE_TYPE_WIFI: u32 = 71;

#[windows_core::implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback(fn());

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        (self.0)();
        Ok(())
    }
}

struct VolumeWatch {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl VolumeWatch {
    fn start(notify: fn()) -> Result<Self> {
        let endpoint: IAudioEndpointVolume = unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)?
                .GetDefaultAudioEndpoint(eRender, eMultimedia)?
                .Activate(CLSCTX_ALL, None)?
        };
        let callback: IAudioEndpointVolumeCallback = VolumeCallback(notify).into();
        unsafe { endpoint.RegisterControlChangeNotify(&callback) }?;
        Ok(Self { endpoint, callback })
    }

    fn read(&self) -> Result<Volume> {
        Ok(Volume {
            level: unsafe { self.endpoint.GetMasterVolumeLevelScalar() }?,
            muted: unsafe { self.endpoint.GetMute() }?.as_bool(),
        })
    }
}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
        }
    }
}

/// Calls `notify` (from any thread) when the network or volume changes.
pub struct StatusMonitor {
    notify: fn(),
    volume: Option<VolumeWatch>,
    network: HANDLE,
}

impl StatusMonitor {
    pub fn start(notify: fn()) -> Self {
        let mut network = HANDLE::default();
        unsafe {
            let _ = NotifyNetworkConnectivityHintChange(
                Some(network_changed),
                Some(notify as *const c_void),
                false,
                &mut network,
            );
        }
        Self {
            notify,
            volume: None,
            network,
        }
    }

    pub fn read(&mut self) -> SystemStatus {
        SystemStatus {
            network: read_network(),
            volume: self.volume.as_ref().and_then(|watch| watch.read().ok()),
            battery: read_battery(),
        }
    }

    pub fn set_volume(&self, percent: u32) {
        if let Some(watch) = &self.volume {
            unsafe {
                let level = percent.min(100) as f32 / 100.0;
                let _ = watch
                    .endpoint
                    .SetMasterVolumeLevelScalar(level, std::ptr::null());
                let _ = watch.endpoint.SetMute(false, std::ptr::null());
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let Some(watch) = &self.volume {
            unsafe {
                if let Ok(muted) = watch.endpoint.GetMute() {
                    let _ = watch.endpoint.SetMute(!muted.as_bool(), std::ptr::null());
                }
            }
        }
    }

    /// ponytail: follows a changed default output device when this is called (once a minute),
    /// not at once; register an IMMNotificationClient if that delay ever matters.
    pub fn refresh_audio_device(&mut self) {
        self.volume = VolumeWatch::start(self.notify).ok();
    }
}

impl Drop for StatusMonitor {
    fn drop(&mut self) {
        if !self.network.is_invalid() {
            unsafe {
                let _ = CancelMibChangeNotify2(self.network);
            }
        }
    }
}

unsafe extern "system" fn network_changed(
    context: *const c_void,
    _hint: NL_NETWORK_CONNECTIVITY_HINT,
) {
    // SAFETY: `StatusMonitor::start` passes a `fn()` as the context.
    let notify: fn() = unsafe { std::mem::transmute(context) };
    notify();
}

fn read_network() -> Network {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    let known = unsafe { GetNetworkConnectivityHint(&mut hint) }.is_ok();
    let online = hint.ConnectivityLevel == NetworkConnectivityLevelHintInternetAccess
        || hint.ConnectivityLevel == NetworkConnectivityLevelHintConstrainedInternetAccess;
    if !known || !online {
        return Network::Offline;
    }
    connected_adapter()
}

/// The physical adapter in use. The route itself often leads to a VPN or virtual switch.
fn connected_adapter() -> Network {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return Network::Wired;
    }
    let is_up = |kind: u32| unsafe {
        let rows = std::slice::from_raw_parts(
            (*table).Table.as_ptr(),
            (*table).NumEntries as usize,
        );
        rows.iter().any(|row| {
            let is_hardware = row.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            row.Type == kind && is_hardware && row.OperStatus == IfOperStatusUp
        })
    };
    let network = if is_up(INTERFACE_TYPE_WIFI) && !is_up(INTERFACE_TYPE_ETHERNET) {
        Network::Wifi
    } else {
        Network::Wired
    };
    unsafe { FreeMibTable(table.cast()) };
    network
}

fn read_battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 255 means unknown; it is also what desktops without a battery report.
    (status.BatteryLifePercent <= 100).then_some(Battery {
        percent: status.BatteryLifePercent,
        charging: status.ACLineStatus == 1,
    })
}
