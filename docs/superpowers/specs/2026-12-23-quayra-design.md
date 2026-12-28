# Quayra design

Quayra replaces two apps, a dock with a top bar (Muelle) and a launcher (Raycast), with one
program for Windows 10 and 11. This document describes how it works now and why. The first
design, from 2026-12-23, is in the git history of this file.

## 1. Goals

- One program, `quayra.exe`, without a console window or a service.
- Muelle and Raycast can be uninstalled without losing the features their user relied on.
- No work while nothing happens. Quayra reacts to Windows events and to timers that fire once. It
  does not poll.
- All data stays on the PC. Weather and the agenda use the internet, and both are off until the
  user turns them on.

Out of scope: plugins, scripting, AI chat, web search, an index of the whole disk, and docks on
several monitors.

## 2. Names

Each thing has one name in the interface, the configuration, and the code.

| Name | Meaning | In code |
| --- | --- | --- |
| Dock | The strip of icons at the bottom | `DockWindow`, `[dock]` |
| Top bar | Quayra's bar at the top | `TopBarWindow`, `BarItem`, `[top_bar]` |
| Taskbar | Only the one that belongs to Windows | `taskbar_host` |
| Launcher | The search window | `LauncherWindow`, `[launcher]` |
| Start | All apps on the whole screen. The same window in another shape | `start.rs`, `app_grid.slint` |
| Windows Start | The menu that belongs to Windows | `open_start_menu` |
| Start button | The Windows logo in the Dock. It opens Start, or Windows Start if the user prefers | `DockItemKind.start` |
| Flyout | A panel that opens from the top bar or the Dock | `FlyoutWindow` |
| Shelf | Files parked on the top bar | `BarItem::Shelf` |
| Folder | Several pins behind one Dock icon | `PinConfig.items`, `DockItemKind.folder` |
| Quick controls | Wi-Fi, volume, brightness, and system load | `quick_controls` |
| Hot corners | Actions for the corners of the screen | `[hot_corners]` |
| Screen time | How long each app was in front | `screen_time` |
| Usage | How often something was opened from the launcher | `usage` |

The section `[top_bar]` was called `[taskbar]` during development. Quayra still reads the old name.

## 3. Structure

| Part | Contents | Rule |
| --- | --- | --- |
| `ui/` | Slint windows, components, and theme tokens | No logic beyond layout and interaction |
| `src/ui_bridge/` | Turns state into Slint models | |
| `src/features/` | Search, calculator, clipboard history, calendar, prayer times, and so on | Imports neither `windows` nor `slint`, no `unsafe`, covered by unit tests |
| `src/os/` | Everything that calls Windows | The only place for `unsafe` |
| `src/app_controller/` | Connects the parts | |

Dependencies: `slint`, `windows`, `global-hotkey`, `nucleo-matcher`, `serde`, and `toml`.
`windows-core` is listed because the `implement` macro has to name it. `image`, `slint-build`, and
`winresource` are used only while building.

## 4. Rendering

Slint draws with the CPU. Measured on a Ryzen 5 PRO 4650U with four Slint windows:

| Renderer | Private memory | Dock visible after |
| --- | --- | --- |
| `femtovg-wgpu` (Direct3D 12) | 527 MB | 13.9 s |
| `femtovg` (OpenGL) | 279 MB | 7.0 s |
| `software` | 11 MB | 1.9 s |

The Direct3D backend creates a device and compiles shaders for every window. The `software`
renderer supports transparency and shadows on Windows and looks the same.

The drawing loops are generic and become machine code in `i-slint-backend-winit`, so that crate is
optimized for speed like the renderer itself. Everything else is optimized for size.

It scales images roughly, so Quayra takes the 256 px icon from Windows and reduces it once, with a
Lanczos filter, to the pixel sizes it needs. The Dock keeps five sizes per icon, from rest to full
magnification.

## 5. Look

- One neutral base and one accent. The accent marks what is active or selected and nothing else. The
  user picks it from eight, each at least 4.5:1 against the text on it and the surface behind it.
- Panels use the acrylic blur of Windows through `SetWindowCompositionAttribute`, which is not
  documented. If it is missing, panels are opaque. The official backdrop
  (`DWMWA_SYSTEMBACKDROP_TYPE`) turns flat when a window is inactive, and these panels often are.
- Corners are 8 px, as Windows rounds them, so Windows also draws the shadow. The Dock window is
  larger than its strip to leave room for magnified icons, so the blur sits in a window behind it.
- Text is Segoe UI Variable and symbols are Segoe Fluent Icons, with Segoe UI and Segoe MDL2 Assets
  on Windows 10. These are the fonts of the system that Quayra is part of.
- Text keeps a contrast of 4.5:1 on every panel, also over a white or a black window. The tint of the
  acrylic and the color of secondary text are chosen for that. The accent is never a text color on a
  panel. The Glass styles have a lighter tint that keeps 4.5:1 for primary text only. The Dock and the
  top bar have no other text, and no panel uses Glass.
- The Dock has six styles and the top bar five. Windows rounds blurred windows by 8 px or not at all,
  so styles with other shapes (Capsule, Islands, Solid) are drawn by Slint without blur.
- Icons have six styles. `icon_look.rs` redraws the pictures once when they are loaded, so a style
  costs nothing while the Dock moves. A tile takes the most common strong color of its picture: light
  under most pictures, dark under a white one. A picture that is a tile already only gets the new
  outline. The top bar draws its plates in Slint (`bar_look.slint`), because its symbols are text.
  Symbols in the accent color need the darker tint, so the Glass bar uses it with that style.
- Pages of the settings, folders in Start, and items of the bar have a symbol on a colored tile. The
  colors are `tiles` in `tokens.slint`. The weather, the calendar, and other items have the same
  color in the bar, in Start, and in the settings. The accent still marks only what is active or chosen.
- Every control in the flyouts and in Quayra settings works with Tab, Enter, Space, and the arrow
  keys. `PressArea` in `controls.slint` provides this, and `tests/keyboard.rs` drives the real windows
  to check it. The Dock and the top bar never take the focus from an app, so the launcher has commands
  that open their panels. Lists change in place (`update_rows`), because a new model would drop the
  focus.
- Quayra settings starts its pages with a miniature of what they change: the screen in both themes,
  the Dock with its real icons and sizes, and the top bar with its items, all over the wallpaper in
  use. The parts are in `miniatures.slint`. The wallpaper is read in two sizes when the window opens
  and freed when it closes.
- Motion answers the user and never loops. Its lengths are in `tokens.slint`: 140 ms under the
  pointer, 220 ms for a panel that arrives, 120 ms for one that leaves, 260 ms for the Dock and the bar,
  340 ms for a page. What arrives starts fast and settles slowly. All are zero if the user or Windows
  turned animations off.
- Panels fade as whole windows (`appearance::set_opacity`). The compositor does that without drawing
  the panel again, which would cost much more on the CPU.
- The interface is in English, in sentence case, and uses the Windows name where one exists, such
  as Task View or Recycle Bin.

## 6. Replacing the taskbar

- `top_bar.hide_windows_taskbar` is on by default. Before Quayra touches the taskbar, it writes the
  original auto-hide setting to `%LOCALAPPDATA%\Quayra\taskbar-state`. If the user or another program changes that setting later,
  Quayra records the new value and turns auto-hide on again. Otherwise the hidden taskbar would take
  its space back.
- Release builds use `panic = "abort"`, and a process can be ended at any time. A second process,
  `quayra --watch <pid>`, waits for the first one to end and brings the taskbar back.
  `quayra --restore` does the same by hand.
- The top bar and the Dock reserve screen space with `ABM_SETPOS`. If the Windows taskbar stays
  visible, the Dock reserves nothing and keeps clear of it.
- Panels step aside while an app fills the screen.
- With `top_bar.auto_hide`, the bar reserves no space and slides out while the active window covers
  it. Its window stays in place and takes the pointer only on the first two pixels. The pointer has to
  rest there for 150 ms, because browser tabs and window buttons are at the same edge.

### Tray

`Shell_NotifyIcon` sends icons to the front-most window of the class `Shell_TrayWnd`. Quayra puts a
hidden window of that class in front of Explorer's, records the icons, and forwards every message.
Explorer stays up to date and takes over when Quayra ends. Requests for screen space
(`ABM_QUERYPOS`, `ABM_SETPOS`, `ABM_GETTASKBARPOS`) share memory with the owner of the taskbar, so
for these three the real taskbar moves to the front for a moment.

### Windows key

If the user turns this on, a keyboard hook on its own thread recognizes a tap on the Windows key.
It compares keys and records none. It is off by default.

- Windows opens its Start when the key is released and no other key came in between. So the hook sends
  an unassigned key just before the release. Sent with the press, it would arrive first and do nothing.
- `winit` registers raw input, and Windows does not call the keyboard hook of a program with raw input
  while that program is active. Quayra removes it, or the second tap would open the Windows Start.
- Windows calls no hook while a program with more rights is active, and goes on without a hook that
  answers late. So the thread of the hook has the highest priority, and `IAppVisibility` reports when the
  Windows Start opened anyway. Quayra then sends the key once more, which closes it, installs the hook
  again, and opens its own Start 70 ms later. As long as the Windows Start is open, it keeps the focus.
- Quayra leaves the Windows Start alone if the Dock opened it or if the Windows taskbar is visible.

## 7. Dock

- Auto-hide listens to the thread of the active window with `SetWinEventHook`.
- Windows draws the previews (`DwmRegisterThumbnail`). Quayra keeps no images of windows.
- Store apps come from `shell:AppsFolder` and are matched to their windows by AppUserModelID.
- An app without a pin has the name it gives itself in its version information, as in Task Manager.
- While the pointer moves over the Dock, the blurred plate behind it must not move. Placing it takes
  about 2 ms, three times as long as drawing the Dock. So the width of the strip depends only on
  whether the Dock is hovered, not on the icons. For the same reason, opening a window applies the
  blur to that window only.
- `winit` writes its own window styles again whenever a window is hidden or shown. `keep_frameless`
  corrects them on the way in, for the Dock, the bar, and all panels. Otherwise the Dock would take the
  focus after a full screen app.
- `winit` hides the title bar by answering `WM_NCCALCSIZE` itself. Windows then still believes that the
  window has one, even without `WS_CAPTION`, and at times paints its old light blue title bar with a
  close button over the content. So `keep_frameless` hands this message to Windows.
- A folder is a pin with `items`. A folder with one app left becomes a normal pin again.
- The Dock has one Start button and no icon of Quayra. Quayra settings and Quit are in its menu, in the
  menu of the top bar, and in the launcher.

## 8. Launcher

- Clipboard history keeps text, images, and file paths: up to 200 entries, 2 MB of text, and 30
  images. `clipboard.bin` and the images in `clips/` are encrypted with DPAPI. A worker thread turns
  images into PNG files. Quayra respects the formats that mark secrets:
  `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`, and
  `Clipboard Viewer Ignore`.
- File search covers names in the personal folders and in `files.folders`, up to 100,000 entries in
  memory.
- Quicklinks open an address in the browser.
- `usage.toml` counts what was opened, and frequent entries rank higher. It never holds typed or
  copied text.
- Sleep, restart, quit, and clearing the clipboard history need a second Enter.

### Start

- Start is the launcher window with the size of the screen, so search, keys, and results are the same.
  It has its own list of apps, and shows it while nothing is typed.
- The background is the wallpaper, reduced to 96 by 54 pixels and blurred when the wallpaper changes.
  Opening Start only enlarges that. The two panels of glass are drawn into the same picture, with less
  of the wallpaper, so nothing has to be blended while Start moves. Secondary text keeps 4.5:1 on them
  over any wallpaper. The large picture is freed when Start closes.
- Favorites are the apps with the highest bonus in the search, then those pinned to the Dock.
- Icons are read ahead in a thread with the lowest priority and kept in the size of the grid and the
  icon style of the Dock, about 20 KB each. Turning Start off frees them.
- Explorer reports a full screen app when Start opens. Quayra ignores that, or its own Dock would step
  aside.
- Pinning an app resolves its shortcut, because the Dock recognizes windows by their program.

## 9. Calendar and center of the bar

- Prayer times come from the position of the sun, with the angles and rounding of Kemenag, the
  Indonesian Ministry of Religious Affairs. A test compares them with the official times of six
  cities on three dates. They differ by one minute at most.
- The center of the bar shows one thing: the song that is playing, or a prayer or event in the next
  20 minutes. Otherwise it is empty.
- The calendar and the notifications are separate panels. Together they left room for two or three
  notifications on a small screen.
- Notifications are grouped by app, the app with the newest one first, and each group shows only its
  newest until the user opens it.
- Notifications come from `UserNotificationListener` and are not stored. Windows lets only the app
  itself act on its notification, so a click opens the app.

## 10. Startup and wallpaper

- The startup entry is in the `Run` key. Task Manager switches entries off in another key,
  `StartupApproved`, so the setting reads both, and turning it on clears the note there.
- Wallpapers are files in the folder `wallpapers` next to `quayra.exe`, not part of the program. They
  take no memory, and the user can add more. Windows itself changes them on a schedule
  (`IDesktopWallpaper::SetSlideshow`), so Quayra needs no timer.
- `SetWallpaper` only changes the virtual desktop in front. Writing the registry entries of the others
  has no effect until Explorer restarts, and the interface that could change them is undocumented and
  differs between builds. So `wallpaper.toml` holds the picture and the desktops that have it, and a
  desktop gets it once, on the first visit. The slideshow covers all desktops by itself.
- Only photos under CC0 or in the public domain are included. `CREDITS.md` has the source of each, and
  a test fails if one is missing there.

## 11. Internet

- Only the weather and the agenda connect, and only `os/windows/online.rs` opens connections.
- Connections use WinHTTP and `https`. `Windows.Web.Http` rejected the Open-Meteo server, which
  WinHTTP and curl accept.
- Weather requests round the coordinates to 0.1 degrees.
- If a request fails, the calendar panel says why and keeps showing the last answer with its time.
  Quayra tries again after five minutes.
- An iCal address works like a password. It is encrypted with DPAPI in `calendar.bin`, and error
  messages never repeat it.

## 12. System load, screen time, and hot corners

- CPU, memory, and network load are read every 1.5 seconds while the quick controls are open.
- Screen time is counted when the active window changes and once a minute. It pauses while the PC is
  locked and after five minutes without input. Quayra stores names and durations for 30 days and no
  window titles.
- The shelf holds file paths in memory. Dragging a file out uses the drag and drop of Windows, so
  the receiving app decides whether to copy or move it.
- Each corner with an action has a small invisible window that waits for the pointer.

### Lists in the quick controls

- `device_lists.rs` reads networks (`wlanapi`), paired Bluetooth devices, and speakers. An open list is
  read every two seconds. Quayra looks for new networks once, when the list opens.
- Quayra never handles a Wi-Fi password. It connects with saved profiles only, and for a new network it
  opens the list of Windows (`ms-availablenetworks:`).
- Windows has no public way to choose the speakers, so this uses `IPolicyConfig`, unchanged since
  Windows 7. It has none to connect a Bluetooth device either, so the list only shows them.
- Sleep, restart, shut down, and sign out in the system menu need a confirmation.
