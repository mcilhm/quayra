//! What the quick controls connect to: Wi-Fi networks, Bluetooth devices, and speakers.
//! Everything here blocks; call it from a worker thread.

use std::collections::HashSet;

use windows::core::{
    Array, IUnknown, IUnknown_Vtbl, Interface, Result, GUID, HRESULT, HSTRING, PCWSTR,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::Collections::IIterable;
use windows::Foundation::IPropertyValue;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, HANDLE, WIN32_ERROR};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDeviceEnumerator,
    MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_connection_mode_profile, WlanCloseHandle, WlanConnect, WlanDisconnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

use super::bluetooth;
use super::shortcuts::ComGuard;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Wifi,
    Bluetooth,
    Sound,
}

/// What a click on an entry can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Name of the profile in which Windows keeps the password.
    SavedNetwork(String),
    /// Windows has to ask for the password first.
    NewNetwork,
    /// Identifier of the audio device.
    Speakers(String),
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedDevice {
    pub name: String,
    pub detail: String,
    pub glyph: char,
    /// Connected, or where the sound goes.
    pub active: bool,
    pub target: Target,
}

/// `search` looks for new networks too. They arrive some seconds later, in the next lists.
pub fn read(kind: ListKind, search: bool) -> Result<Vec<ListedDevice>> {
    let _com = ComGuard::init();
    match kind {
        ListKind::Wifi => networks(search),
        ListKind::Bluetooth => bluetooth_devices(),
        ListKind::Sound => speakers(),
    }
}

pub fn choose(target: &Target) -> Result<()> {
    let _com = ComGuard::init();
    match target {
        Target::SavedNetwork(profile) => WifiAdapter::open()?.connect(profile),
        Target::Speakers(id) => use_speakers(id),
        Target::NewNetwork | Target::Nothing => Ok(()),
    }
}

pub fn disconnect_wifi() -> Result<()> {
    let adapter = WifiAdapter::open()?;
    let result = unsafe { WlanDisconnect(adapter.client, &adapter.id, None) };
    WIN32_ERROR(result).ok()
}

/// Name of the Wi-Fi network in use.
pub fn connected_network() -> Option<String> {
    let networks = networks(false).ok()?;
    let connected = networks.into_iter().find(|network| network.active)?;
    Some(connected.name)
}

// --- Wi-Fi

/// ponytail: only the first adapter; list all of them if someone has two.
struct WifiAdapter {
    client: HANDLE,
    id: GUID,
}

impl WifiAdapter {
    fn open() -> Result<Self> {
        const VERSION: u32 = 2;
        let (mut version, mut client) = (0, HANDLE::default());
        WIN32_ERROR(unsafe { WlanOpenHandle(VERSION, None, &mut version, &mut client) }).ok()?;
        let mut adapter = Self {
            client,
            id: GUID::zeroed(),
        };
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        WIN32_ERROR(unsafe { WlanEnumInterfaces(client, None, &mut list) }).ok()?;
        // SAFETY: Windows filled the list, and it has room for at least one entry.
        let first = unsafe {
            let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0]);
            WlanFreeMemory(list.cast());
            first
        };
        adapter.id = first.ok_or(ERROR_NOT_FOUND.to_hresult())?.InterfaceGuid;
        Ok(adapter)
    }

    fn networks(&self) -> Result<Vec<Network>> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let result =
            unsafe { WlanGetAvailableNetworkList(self.client, &self.id, 0, None, &mut list) };
        WIN32_ERROR(result).ok()?;
        // SAFETY: Windows filled the list, which has as many entries as it says.
        unsafe {
            let count = (*list).dwNumberOfItems as usize;
            let entries = std::slice::from_raw_parts((*list).Network.as_ptr(), count);
            let networks = entries.iter().map(Network::from).collect();
            WlanFreeMemory(list.cast());
            Ok(networks)
        }
    }

    fn connect(&self, profile: &str) -> Result<()> {
        let profile = HSTRING::from(profile);
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile.as_ptr()),
            dot11BssType: dot11_BSS_type_any,
            ..Default::default()
        };
        WIN32_ERROR(unsafe { WlanConnect(self.client, &self.id, &parameters, None) }).ok()
    }
}

impl Drop for WifiAdapter {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.client, None) };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Network {
    name: String,
    profile: Option<String>,
    /// 1 to 4.
    bars: u32,
    secured: bool,
    connected: bool,
}

impl From<&WLAN_AVAILABLE_NETWORK> for Network {
    fn from(entry: &WLAN_AVAILABLE_NETWORK) -> Self {
        let ssid = &entry.dot11Ssid;
        let length = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
        let saved = entry.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
        Self {
            name: String::from_utf8_lossy(&ssid.ucSSID[..length]).into_owned(),
            profile: saved.then(|| {
                let name = entry.strProfileName.split(|unit| *unit == 0).next();
                String::from_utf16_lossy(name.unwrap_or_default())
            }),
            bars: (entry.wlanSignalQuality / 25 + 1).min(4),
            secured: entry.bSecurityEnabled.as_bool(),
            connected: entry.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
        }
    }
}

/// The best entry of every network, first the one in use, then the saved ones, then the strong
/// ones. Windows lists a saved network twice, and hidden ones without a name.
fn sorted(mut networks: Vec<Network>) -> Vec<Network> {
    networks.retain(|network| !network.name.is_empty());
    networks.sort_by_key(|network| {
        (
            !network.connected,
            network.profile.is_none(),
            4 - network.bars,
            network.name.to_lowercase(),
        )
    });
    let mut kept: Vec<Network> = Vec::new();
    for network in networks {
        let is_known =
            |other: &Network| (&other.name, other.secured) == (&network.name, network.secured);
        if !kept.iter().any(is_known) {
            kept.push(network);
        }
    }
    kept
}

fn networks(search: bool) -> Result<Vec<ListedDevice>> {
    let adapter = WifiAdapter::open()?;
    if search {
        unsafe { WlanScan(adapter.client, &adapter.id, None, None, None) };
    }
    let networks = sorted(adapter.networks()?).into_iter().map(|network| {
        let detail = match &network {
            Network {
                connected: true,
                secured: true,
                ..
            } => "Connected",
            Network {
                connected: true, ..
            } => "Connected, no password",
            Network {
                profile: Some(_), ..
            } => "Saved",
            Network { secured: true, .. } => "Needs a password",
            _ => "No password",
        };
        ListedDevice {
            detail: detail.to_string(),
            glyph: ['\u{e872}', '\u{e873}', '\u{e874}', '\u{e701}'][network.bars as usize - 1],
            active: network.connected,
            target: network
                .profile
                .map_or(Target::NewNetwork, Target::SavedNetwork),
            name: network.name,
        }
    });
    Ok(networks.collect())
}

// --- Bluetooth

fn bluetooth_devices() -> Result<Vec<ListedDevice>> {
    const CONNECTED: &str = "System.Devices.Aep.IsConnected";
    const CATEGORY: &str = "System.Devices.Aep.Category";
    // Classic Bluetooth and Bluetooth LE.
    const PAIRED: &str =
        "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" \
        OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\") \
        AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
    let properties: IIterable<HSTRING> =
        vec![HSTRING::from(CONNECTED), HSTRING::from(CATEGORY)].try_into()?;
    let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from(PAIRED),
        &properties,
        DeviceInformationKind::AssociationEndpoint,
    )?
    .get()?;
    let batteries = bluetooth::batteries();
    let mut list: Vec<(String, ListedDevice)> = devices
        .into_iter()
        .filter_map(|device| {
            let id = device.Id().ok()?.to_string();
            let name = device.Name().ok()?.to_string();
            let property = |key: &str| -> Result<IPropertyValue> {
                device.Properties()?.Lookup(&HSTRING::from(key))?.cast()
            };
            let active = property(CONNECTED).and_then(|value| value.GetBoolean()) == Ok(true);
            let category = property(CATEGORY).and_then(|value| {
                let mut names = Array::new();
                value.GetStringArray(&mut names)?;
                Ok(names.iter().map(HSTRING::to_string).collect::<String>())
            });
            let battery = batteries.iter().find(|battery| battery.name == name);
            let listed = ListedDevice {
                detail: match battery {
                    Some(battery) if active => format!("Connected, {}%", battery.percent),
                    _ if active => "Connected".to_string(),
                    _ => "Not connected".to_string(),
                },
                glyph: device_glyph(&category.unwrap_or_default()),
                active,
                target: Target::Nothing,
                name,
            };
            // The identifier ends with the address of the device.
            Some((id.rsplit('-').next()?.to_string(), listed))
        })
        .filter(|(_, device)| !device.name.is_empty())
        .collect();
    list.sort_by_key(|(_, device)| (!device.active, device.name.to_lowercase()));
    // Some devices speak both kinds of Bluetooth and appear twice.
    let mut seen = HashSet::new();
    list.retain(|(address, _)| seen.insert(address.clone()));
    Ok(list.into_iter().map(|(_, device)| device).collect())
}

/// Categories are names such as `Communication.Headset.Bluetooth`.
fn device_glyph(category: &str) -> char {
    const GLYPHS: [(&str, char); 8] = [
        ("Headset", '\u{e7f6}'),
        ("Headphone", '\u{e7f6}'),
        ("Speaker", '\u{e7f5}'),
        ("Audio", '\u{e7f5}'),
        ("Phone", '\u{e8ea}'),
        ("Mouse", '\u{e962}'),
        ("Keyboard", '\u{e765}'),
        ("Gam", '\u{e7fc}'),
    ];
    GLYPHS
        .iter()
        .find(|(part, _)| category.contains(part))
        .map_or('\u{e702}', |(_, glyph)| *glyph)
}

// --- Sound

fn speakers() -> Result<Vec<ListedDevice>> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let id_of = |device: &windows::Win32::Media::Audio::IMMDevice| -> Result<String> {
            let id = device.GetId()?;
            let text = id.to_string();
            CoTaskMemFree(Some(id.as_ptr().cast()));
            Ok(text?)
        };
        let current = devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .and_then(|device| id_of(&device))
            .unwrap_or_default();
        let active = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..active.GetCount()?)
            .map(|index| {
                let device = active.Item(index)?;
                let id = id_of(&device)?;
                let name = device
                    .OpenPropertyStore(STGM_READ)?
                    .GetValue(&PKEY_Device_FriendlyName)?;
                Ok(ListedDevice {
                    name: name.to_string(),
                    detail: String::new(),
                    glyph: '\u{e7f5}',
                    active: id == current,
                    target: Target::Speakers(id),
                })
            })
            .collect()
    }
}

/// Undocumented, but the same since Windows 7. There is no public way to change the device.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    // Keep the place of the methods before the one that is used.
    fn unused_0(&self) -> HRESULT;
    fn unused_1(&self) -> HRESULT;
    fn unused_2(&self) -> HRESULT;
    fn unused_3(&self) -> HRESULT;
    fn unused_4(&self) -> HRESULT;
    fn unused_5(&self) -> HRESULT;
    fn unused_6(&self) -> HRESULT;
    fn unused_7(&self) -> HRESULT;
    fn unused_8(&self) -> HRESULT;
    fn unused_9(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

fn use_speakers(id: &str) -> Result<()> {
    const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let id = HSTRING::from(id);
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .set_default_endpoint(PCWSTR(id.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_network_appears_once_and_the_useful_ones_first() {
        let network = |name: &str, saved: bool, bars, connected| Network {
            name: name.to_string(),
            profile: saved.then(|| name.to_string()),
            bars,
            secured: true,
            connected,
        };
        let open = Network {
            secured: false,
            ..network("Cafe", false, 1, false)
        };
        let list = sorted(vec![
            network("", false, 4, false),
            network("Weak", false, 1, false),
            network("Home", false, 4, false),
            network("Strong", false, 4, false),
            network("Cafe", false, 2, false),
            open.clone(),
            network("Office", true, 1, false),
            network("Home", true, 3, true),
        ]);
        let names: Vec<&str> = list.iter().map(|network| network.name.as_str()).collect();
        assert_eq!(names, ["Home", "Office", "Strong", "Cafe", "Cafe", "Weak"]);
        assert!(list[0].connected && list[0].profile.is_some());
        // The same name without a password is another network.
        assert_eq!(list[4], open);
    }

    #[test]
    fn headphones_are_not_taken_for_a_phone() {
        assert_eq!(device_glyph("Communication.Headset.Bluetooth"), '\u{e7f6}');
        assert_eq!(device_glyph("Multimedia.Headphone"), '\u{e7f6}');
        assert_eq!(device_glyph("Communication.Phone"), '\u{e8ea}');
        assert_eq!(device_glyph(""), '\u{e702}');
    }

    /// Reads the real devices, and chooses the speakers that are in use already.
    #[test]
    fn speakers_can_be_listed_and_chosen() {
        let list = read(ListKind::Sound, false).unwrap_or_default();
        if let Some(current) = list.iter().find(|device| device.active) {
            choose(&current.target).unwrap();
            assert_eq!(read(ListKind::Sound, false).unwrap(), list);
        }
    }
}
