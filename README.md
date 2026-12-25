# Quayra

A Dock, a top bar, Start, and a launcher for Windows 10 and 11 in one app. Quayra replaces the Windows
taskbar. It is written in Rust with Slint and works offline, unless you turn on the weather or
the agenda.

## Install

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with the C++ workload.

```powershell
.\scripts\install.ps1
```

The script builds Quayra, installs it in `%LOCALAPPDATA%\Programs\Quayra`, and adds a Start menu
shortcut. Run it with `-Uninstall` to remove Quayra.

Close Muelle, Raycast, or PowerToys Run first. They use the same taskbar or the same `Alt+Space`
shortcut. To start Quayra with Windows, turn on **Start with Windows** on the first page of Quayra
settings. The switch also shows when Task Manager has turned the startup entry off.

If the build stops with `STATUS_STACK_BUFFER_OVERRUN`, the computer ran out of memory. Close a few
large apps and run the script again.

## Appearance

Quayra settings has pages for the look of everything:

| Page | Choices |
| --- | --- |
| Appearance | Light, dark, or like Windows; eight accent colors; animations on or off |
| Wallpaper | 16 photos, changed by hand or by Windows every 30 minutes, hour, or day |
| Dock | Floating, Glass, Solid, Capsule, Panel, or Icons only; five icon styles; three ways to mark running apps |
| Top bar | Full width, Glass, Solid, Floating, or Islands; five icon styles; its height; the clock |

The icon styles are Original, Rounded and Circle (on a plate), Monochrome, and Accent color. The Dock
and the top bar each have their own.

The photos are under CC0, so anyone may use and share them.
[assets/wallpapers/CREDITS.md](assets/wallpapers/CREDITS.md) names the photographers and sources. Put
your own pictures into the same folder with **Open folder** on the Wallpaper page.

Glass lets more of the background through. Its icons and main text stay readable over any window.

## Start

The Windows logo in the Dock opens Start: all apps on the whole screen, over a blurred copy of your
wallpaper. The Windows key and a hot corner can open it too.

| Action | Result |
| --- | --- |
| Type | Searches like the launcher |
| Arrow keys, then `Enter` | Chooses and opens an app |
| Mouse wheel, `Page Up`, `Page Down` | Turns the page |
| Right-click an app | Pins it to the Dock or removes it |
| `Esc`, or a click next to the apps | Closes Start |

To open the small search window instead, turn off **Open Start on the whole screen** on the Start and
search page.

## Top bar

| Item | What a click does |
| --- | --- |
| Icon of the active app | Settings, Task Manager, lock, sleep, restart, shut down |
| Center | Opens the controls of the song that is playing, or the calendar for a prayer or event in the next 20 minutes |
| Shelf | Shows the files you parked. Drag a file onto the bar to park it, and drag it out to use it |
| Search, Task View | Opens the launcher or all windows |
| Arrow | Tray icons of all apps, with click, double click, and right click |
| Network, volume, battery | Wi-Fi, Bluetooth, volume, brightness, media, dark mode, CPU and memory load, battery of Bluetooth devices |
| Weather or clock | Calendar, prayer times, and agenda |
| Bell | Notifications, grouped by app. Older ones are folded away under the newest |

A microphone or camera icon appears while an app uses one. The keyboard language appears if you
have more than one. Choose the place of each item in Quayra settings, on the Top bar page.

To give windows the whole height of the screen, turn on **Hide the top bar when a window covers
it** on the same page. The bar comes back when the pointer rests at the top edge.

The shelf remembers where files are. It does not copy or move them, and it is empty again after
you quit Quayra.

When Quayra starts, it asks running apps to send their tray icons again. Some apps ignore this.
Their icons appear after you restart those apps, or if Quayra starts before them.

## Windows Start

On the Start and search page of Quayra settings you choose which Start the Windows logo and the
Windows key open. The logo opens Quayra's unless you change it, the key the one of Windows. Shortcuts
such as Win+E still work. The Dock page can hide the logo.

## Dock

| Action | Result |
| --- | --- |
| Click an icon | Opens the app, shows its window, or minimizes the active window |
| Point at an icon | Previews of its windows. Click one to switch to it, or × to close it |
| Right-click | Choose a window, open a new one, pin or unpin, close |
| Drag a pin | Changes the order |
| Drag a pin onto another | Puts both in a folder. You can rename the folder in `config.toml` |

## Hot corners

Each corner of the screen can have an action, such as showing the desktop or locking the PC. Set
them on the General page. Hot corners pause while an app fills the screen.

## Launcher

To change the first two shortcuts, click them on the Start and search page and press the new keys.

| Key | Function |
| --- | --- |
| `Alt+Space` | Open or close the launcher |
| `Ctrl+Alt+V` | Clipboard history |
| `Enter` | Run, open, or paste |
| `Ctrl+Enter` | Copy without pasting, or show a file in its folder |
| `Ctrl+Delete` | Delete an entry from the clipboard history |
| `Esc` | Go back or close |

Everything in the panels and in Quayra settings also works with the keyboard: `Tab` moves, `Enter` or
`Space` presses, the arrow keys change sliders and choices, and `Esc` closes a panel. Open the panels
with the commands `quick controls`, `notifications`, `calendar`, `tray icons`, `shelf`, and
`system menu`.

Type the name of an app or file, a calculation such as `125 * 48`, or a command such as `lock`,
`left half`, or `clipboard history`. Apps you use often move up.

## Configuration

Most options are in Quayra settings. The rest are in `%APPDATA%\Quayra\config.toml`. Open the file
with the command **Open configuration file**, then run **Reload configuration**. If there is a
`config.toml` next to `quayra.exe`, Quayra uses that one.

```toml
[files]
folders = ['D:\Projects']           # searched besides Desktop, Documents, Downloads, and so on

[[quicklinks]]
name = "GitHub"
keyword = "gh"                      # type: gh slint
url = "https://github.com/search?q={query}"

[[snippets]]
name = "Office address"
keyword = "address"
text = """
1 Example Street
Jakarta"""
```

If your city is not in the list, write its coordinates for prayer times and weather:

```toml
[location]
city = "Lembang"
latitude = -6.81
longitude = 107.62
```

Saving from Quayra settings removes the comments in `config.toml`.

## Privacy

- Clipboard history holds text, images, and file paths. It stays on this PC, encrypted for your
  Windows account. Quayra skips what password managers mark as secret. Turn it off in Quayra
  settings, or run **Clear clipboard history**.
- Screen time records app names and durations for 30 days, never window titles. Turn it off or
  clear it on the Screen time page.
- Prayer times are calculated on this PC.
- Weather is off by default. It contacts `api.open-meteo.com` with coordinates rounded to about
  11 km.
- The agenda is off by default. It contacts only the iCal address you enter, which Quayra stores
  encrypted and outside `config.toml`.

## If the Windows taskbar does not come back

The taskbar comes back when you quit Quayra, and also after a crash. If it does not:

```powershell
& "$env:LOCALAPPDATA\Programs\Quayra\quayra.exe" --restore
```

## Development

```powershell
cargo test
cargo clippy --all-targets
```

The design and the reasons behind it are in
[docs/superpowers/specs](docs/superpowers/specs/2026-12-23-quayra-design.md).
