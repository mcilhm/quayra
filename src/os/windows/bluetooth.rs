//! Battery levels that connected Bluetooth devices report.

use windows::core::{Interface, Result, HSTRING};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::Collections::IIterable;
use windows::Foundation::IPropertyValue;

/// `DEVPKEY_Bluetooth_Battery`, which the Windows settings show as well.
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const CONNECTED: &str = "System.Devices.Connected";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceBattery {
    pub name: String,
    pub percent: u8,
}

/// Blocks; call from a worker thread.
pub fn batteries() -> Vec<DeviceBattery> {
    read().unwrap_or_default()
}

fn read() -> Result<Vec<DeviceBattery>> {
    let properties: IIterable<HSTRING> =
        vec![HSTRING::from(BATTERY), HSTRING::from(CONNECTED)].try_into()?;
    let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from(format!(
            "{CONNECTED}:=System.StructuredQueryType.Boolean#True"
        )),
        &properties,
        DeviceInformationKind::Device,
    )?
    .get()?;
    let mut list: Vec<DeviceBattery> = devices
        .into_iter()
        .filter_map(|device| {
            let percent = device
                .Properties()
                .ok()?
                .Lookup(&HSTRING::from(BATTERY))
                .ok()?
                .cast::<IPropertyValue>()
                .ok()?
                .GetUInt8()
                .ok()?;
            Some(DeviceBattery {
                name: device.Name().ok()?.to_string(),
                percent: percent.min(100),
            })
        })
        .collect();
    // A headset appears once for calls and once for music.
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list.dedup_by(|a, b| a.name == b.name);
    Ok(list)
}
