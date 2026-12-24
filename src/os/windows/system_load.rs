//! Processor, memory, and network use. Only read while the control panel is open.

use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SystemLoad {
    /// Percent since the previous reading.
    pub cpu: u32,
    /// Percent.
    pub memory: u32,
    /// Bytes per second since the previous reading.
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Copy)]
struct Counters {
    at: Instant,
    idle: u64,
    busy_and_idle: u64,
    received: u64,
    sent: u64,
}

/// The first reading has nothing to compare with and shows zero.
#[derive(Default)]
pub struct LoadMeter(Option<Counters>);

impl LoadMeter {
    pub fn read(&mut self) -> SystemLoad {
        let now = counters();
        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut memory);
        }
        let mut load = SystemLoad {
            memory: memory.dwMemoryLoad,
            ..Default::default()
        };
        if let Some(before) = self.0.replace(now) {
            let total = now
                .busy_and_idle
                .saturating_sub(before.busy_and_idle)
                .max(1);
            let idle = now.idle.saturating_sub(before.idle).min(total);
            load.cpu = ((total - idle) * 100 / total) as u32;
            let seconds = now.at.duration_since(before.at).as_secs_f64().max(0.1);
            let rate = |now: u64, before: u64| (now.saturating_sub(before) as f64 / seconds) as u64;
            load.received = rate(now.received, before.received);
            load.sent = rate(now.sent, before.sent);
        }
        load
    }
}

fn counters() -> Counters {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    let ticks =
        |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    let (received, sent) = network_totals();
    Counters {
        at: Instant::now(),
        idle: ticks(idle),
        // Kernel time already contains the idle time.
        busy_and_idle: ticks(kernel) + ticks(user),
        received,
        sent,
    }
}

/// Bytes through all physical adapters. Virtual ones would count the same data again.
fn network_totals() -> (u64, u64) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return (0, 0);
    }
    unsafe {
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let totals = rows
            .iter()
            .filter(|row| row.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
            .fold((0, 0), |(received, sent), row| {
                (received + row.InOctets, sent + row.OutOctets)
            });
        FreeMibTable(table.cast());
        totals
    }
}
