//! Wi-Fi, Bluetooth, screen brightness, and media playback for the control panel.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

use windows::core::{w, Result};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::Devices::Display::{
    DISPLAY_BRIGHTNESS, IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
    IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::IO::DeviceIoControl;

/// `DISPLAYPOLICY_BOTH` in ntddvdeo.h
const APPLY_ON_BATTERY_AND_MAINS: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// `None` where the computer has no such device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickState {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Percent.
    pub brightness: Option<u8>,
    pub media: Option<NowPlaying>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickRequest {
    Refresh,
    Wifi(bool),
    Bluetooth(bool),
    Brightness(u8),
    PlayPause,
    Next,
    Previous,
}

pub struct QuickControls(Sender<QuickRequest>);

impl QuickControls {
    /// Calls `changed` from a worker thread after every request and when the media changes.
    pub fn start(changed: fn(QuickState)) -> Self {
        let (sender, requests) = channel();
        let events = sender.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut media = MediaWatch::new(events);
            while let Ok(request) = requests.recv() {
                let _ = match request {
                    QuickRequest::Refresh => Ok(()),
                    QuickRequest::Wifi(on) => set_radio(RadioKind::WiFi, on),
                    QuickRequest::Bluetooth(on) => set_radio(RadioKind::Bluetooth, on),
                    QuickRequest::Brightness(percent) => set_brightness(percent),
                    action => media.control(action),
                };
                // Dragging a slider sends many values; only the last one needs an answer.
                if matches!(request, QuickRequest::Brightness(_)) {
                    continue;
                }
                changed(QuickState {
                    wifi: radio_state(RadioKind::WiFi),
                    bluetooth: radio_state(RadioKind::Bluetooth),
                    brightness: brightness(),
                    media: media.read(),
                });
            }
        });
        Self(sender)
    }

    pub fn send(&self, request: QuickRequest) {
        let _ = self.0.send(request);
    }
}

fn radios(kind: RadioKind) -> Result<Vec<Radio>> {
    let all = Radio::GetRadiosAsync()?.get()?;
    Ok(all
        .into_iter()
        .filter(|radio| radio.Kind() == Ok(kind))
        .collect())
}

fn radio_state(kind: RadioKind) -> Option<bool> {
    let radios = radios(kind).ok().filter(|radios| !radios.is_empty())?;
    Some(
        radios
            .iter()
            .any(|radio| radio.State() == Ok(RadioState::On)),
    )
}

fn set_radio(kind: RadioKind, on: bool) -> Result<()> {
    let state = if on { RadioState::On } else { RadioState::Off };
    for radio in radios(kind)? {
        radio.SetStateAsync(state)?.get()?;
    }
    Ok(())
}

/// The built-in screen. External monitors have none.
fn with_screen<T>(action: impl FnOnce(HANDLE) -> Result<T>) -> Result<T> {
    unsafe {
        let screen = CreateFileW(
            w!("\\\\.\\LCD"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )?;
        let result = action(screen);
        let _ = CloseHandle(screen);
        result
    }
}

fn brightness() -> Option<u8> {
    let mut value = DISPLAY_BRIGHTNESS::default();
    let mut read = 0;
    with_screen(|screen| unsafe {
        DeviceIoControl(
            screen,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some((&mut value as *mut DISPLAY_BRIGHTNESS).cast::<c_void>()),
            size_of::<DISPLAY_BRIGHTNESS>() as u32,
            Some(&mut read),
            None,
        )
    })
    .ok()?;
    (read > 0).then_some(value.ucACBrightness.min(100))
}

fn set_brightness(percent: u8) -> Result<()> {
    let value = DISPLAY_BRIGHTNESS {
        ucDisplayPolicy: APPLY_ON_BATTERY_AND_MAINS,
        // Zero turns some panels off completely.
        ucACBrightness: percent.clamp(1, 100),
        ucDCBrightness: percent.clamp(1, 100),
    };
    with_screen(|screen| unsafe {
        DeviceIoControl(
            screen,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some((&value as *const DISPLAY_BRIGHTNESS).cast::<c_void>()),
            size_of::<DISPLAY_BRIGHTNESS>() as u32,
            None,
            0,
            None,
            None,
        )
    })
}

struct MediaWatch {
    manager: Option<SessionManager>,
    watched: Option<(Session, EventRegistrationToken, EventRegistrationToken)>,
    events: Sender<QuickRequest>,
}

impl MediaWatch {
    fn new(events: Sender<QuickRequest>) -> Self {
        let manager = SessionManager::RequestAsync()
            .and_then(|request| request.get())
            .ok();
        if let Some(manager) = &manager {
            let events = events.clone();
            let _ = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(QuickRequest::Refresh);
                Ok(())
            }));
        }
        Self {
            manager,
            watched: None,
            events,
        }
    }

    fn session(&self) -> Option<Session> {
        self.manager.as_ref()?.GetCurrentSession().ok()
    }

    fn control(&self, request: QuickRequest) -> Result<()> {
        let Some(session) = self.session() else {
            return Ok(());
        };
        match request {
            QuickRequest::PlayPause => session.TryTogglePlayPauseAsync()?.get()?,
            QuickRequest::Next => session.TrySkipNextAsync()?.get()?,
            QuickRequest::Previous => session.TrySkipPreviousAsync()?.get()?,
            _ => return Ok(()),
        };
        // Players report the new state a moment later.
        std::thread::sleep(Duration::from_millis(150));
        Ok(())
    }

    fn read(&mut self) -> Option<NowPlaying> {
        let session = self.session();
        self.follow(session.as_ref());
        let session = session?;
        let properties = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let title = properties.Title().ok()?.to_string();
        let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
        (!title.is_empty()).then(|| NowPlaying {
            title,
            artist: properties
                .Artist()
                .map(|artist| artist.to_string())
                .unwrap_or_default(),
            playing: status == PlaybackStatus::Playing,
        })
    }

    fn follow(&mut self, session: Option<&Session>) {
        if self.watched.as_ref().map(|(watched, ..)| watched) == session {
            return;
        }
        if let Some((old, properties, playback)) = self.watched.take() {
            let _ = old.RemoveMediaPropertiesChanged(properties);
            let _ = old.RemovePlaybackInfoChanged(playback);
        }
        let Some(session) = session else { return };
        let (first, second) = (self.events.clone(), self.events.clone());
        let properties =
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = first.send(QuickRequest::Refresh);
                Ok(())
            }));
        let playback = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = second.send(QuickRequest::Refresh);
            Ok(())
        }));
        if let (Ok(properties), Ok(playback)) = (properties, playback) {
            self.watched = Some((session.clone(), properties, playback));
        }
    }
}
