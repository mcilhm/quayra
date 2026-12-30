//! How loud each app is on the speakers in use.

use std::path::{Path, PathBuf};

use windows::core::{Interface, Result};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

use super::shortcuts::ComGuard;
use super::window_tasks::{executable_of, program_description};
use crate::os::traits::Volume;

#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    pub program: PathBuf,
    pub name: String,
    pub volume: Volume,
}

/// The apps that have opened a sound output, by name.
pub fn read() -> Result<Vec<AppVolume>> {
    let _com = ComGuard::init();
    let mut apps: Vec<AppVolume> = Vec::new();
    for (program, session) in sessions()? {
        // A browser has one for each page that plays something.
        if apps.iter().any(|app| app.program == program) {
            continue;
        }
        let volume = unsafe {
            Volume {
                level: session.GetMasterVolume()?,
                muted: session.GetMute()?.as_bool(),
            }
        };
        let file = || Some(program.file_stem()?.to_str()?.to_string());
        let Some(name) = program_description(&program).or_else(file) else {
            continue;
        };
        apps.push(AppVolume {
            program,
            name,
            volume,
        });
    }
    apps.sort_by_key(|app| app.name.to_lowercase());
    Ok(apps)
}

pub fn write(program: &Path, volume: Volume) -> Result<()> {
    let _com = ComGuard::init();
    for (_, session) in sessions()?.iter().filter(|(owner, _)| owner == program) {
        unsafe {
            session.SetMasterVolume(volume.level.clamp(0.0, 1.0), std::ptr::null())?;
            session.SetMute(volume.muted, std::ptr::null())?;
        }
    }
    Ok(())
}

/// ponytail: only the default speakers; go through all of them if apps on others matter.
fn sessions() -> Result<Vec<(PathBuf, ISimpleAudioVolume)>> {
    let mut found = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let speakers = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = speakers.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        for index in 0..list.GetCount()? {
            let session: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
            if session.GetState()? == AudioSessionStateExpired
                || session.IsSystemSoundsSession() == S_OK
            {
                continue;
            }
            // An app may close in the middle of this.
            if let Some(program) = session.GetProcessId().ok().and_then(executable_of) {
                found.push((program, session.cast()?));
            }
        }
    }
    Ok(found)
}
