# Quayra

A Dock, a top bar, Start, and a launcher for Windows 10 and 11 in one app. Quayra replaces the Windows
taskbar. It is written in Rust with Slint and works offline, unless you turn on the weather, updates, or
the agenda.

[Website](https://quayra.github.io) · [Documentation](https://quayra.github.io/docs.html) ·
[Download](https://github.com/mcilhm/quayra/releases/latest)

![A desktop with the top bar, the quick controls, and the Dock of Quayra](website/img/desktop-dark.webp)

## Install

Download `Quayra-Setup-<version>.exe` from the releases on GitHub and run it. It needs no administrator
rights and installs over an older version. Windows may warn about an unknown publisher, because the
file is not signed: choose **More info**, then **Run anyway**. Remove Quayra in Windows settings under
Apps. Your settings in `%APPDATA%\Quayra` are kept.

### From source

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with the C++ workload.

```powershell
.\scripts\install.ps1
```

The script builds Quayra, installs it in `%LOCALAPPDATA%\Programs\Quayra`, and adds a Start menu
shortcut. Run it with `-Uninstall` to remove Quayra. [installer.iss](scripts/installer.iss) makes the setup
file with [Inno Setup](https://jrsoftware.org/isinfo.php).

If the build stops with `STATUS_STACK_BUFFER_OVERRUN`, the computer ran out of memory. Close a few
large apps and run the script again.

### Before the first start

Close Muelle, Raycast, or PowerToys Run first. They use the same taskbar or the same `Alt+Space`
shortcut. To start Quayra with Windows, turn on **Start with Windows** on the first page of Quayra
settings. The switch also shows when Task Manager has turned the startup entry off.

## Appearance

Quayra settings has pages for the look of everything. The search in its sidebar finds a setting by its name
or by a word for it, such as `dark` or `hotkey`:

| Page | Choices |
| --- | --- |
| Appearance | Light, dark, or like Windows; eight accent colors; animations on or off |
| Wallpaper | 16 photos in 4K, changed by hand or by Windows every 30 minutes, hour, or day |
| Dock | Floating, Glass, Solid, Capsule, Panel, or Icons only; six icon styles; three ways to mark running apps |
| Top bar | Full width, Glass, Solid, Floating, or Islands; six icon styles; its height; the clock |

The icon styles are Original, Color tiles, Color circles, Glass, Monochrome, and Accent color. A color
tile takes a color that suits its icon. The Dock and the top bar each have their own style, and Start
follows the Dock.

Windows 11 keeps a wallpaper for each virtual desktop. A photo you choose in Quayra appears on the
others as soon as you go there. If you then choose another one for a desktop in Windows settings, it stays.

The photos are under CC0 or in the public domain, so anyone may use and share them.
[assets/wallpapers/CREDITS.md](assets/wallpapers/CREDITS.md) names the photographers and sources. Put
your own pictures into the same folder with **Open folder** on the Wallpaper page.

Glass lets more of the background through. Its icons and main text stay readable over any window.

## Start

The Windows logo in the Dock opens Start on the whole screen, over a blurred copy of your wallpaper.
The Windows key and a hot corner can open it too. The left panel has the time, the weather, the next
prayer or event, your folders, and the power options. The right one has the search, your favorites,
and all apps. Favorites are the apps you open most, followed by the ones in the Dock.

| Action | Result |
| --- | --- |
| Type | Searches like the launcher |
| Arrow keys, then `Enter` | Chooses and opens an app |
| `Tab` | Goes to the folders and buttons on the left |
| Mouse wheel, `Page Up`, `Page Down` | Turns the page |
| Right-click an app | Pins it to the Dock or removes it |
| `Esc`, or a click next to the panels | Closes Start |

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
| Weather or clock | Calendar with public holidays in Indonesia, the Islamic date, prayer times, and agenda |
| Bell | Notifications, grouped by app. Older ones are folded away under the newest |

In the controls, click **Wi-Fi**, **Bluetooth**, or the arrow next to the volume for a list:

| List | What it shows and does |
| --- | --- |
| Wi-Fi | Networks nearby. Click a saved one to connect. For a new one, the list of Windows opens and asks for the password |
| Bluetooth | Paired devices, whether they are connected, and their battery. Connect and pair them in Bluetooth settings |
| Sound | Speakers and headphones. Click one to use it. Below them, the volume of each app that plays sound |

The round symbol of Wi-Fi and Bluetooth turns them on and off. Windows 11 only shows networks to apps
while location access is on.

A microphone or camera icon appears while an app uses one. The keyboard language appears if you
have more than one. Choose the place of each item in Quayra settings, on the Top bar page.

To give windows the whole height of the screen, turn on **Hide the top bar when a window covers
it** on the same page. The bar comes back when the pointer rests at the top edge.

The shelf remembers where files are. It does not copy or move them, and it is empty again after
you quit Quayra.

When Quayra starts, it asks running apps to send their tray icons again. Some apps ignore this.
Their icons appear after you restart those apps, or if Quayra starts before them.

## Calendar and prayer times

Turn these on in Quayra settings, on the Calendar page. All of them work without the internet.

| Option | What it does |
| --- | --- |
| Prayer times | Shows the times for your city and the Islamic date. In Ramadan, imsak comes first |
| Remind me of each prayer | Sends a notification when a prayer begins, and at imsak in Ramadan. "Do not disturb" in Windows silences it |
| Public holidays in Indonesia | Marks holidays, joint leave days, and Sundays in red, and names them below the month |

The holidays and the Islamic calendar are those of the Indonesian government for 2027. Later years come
with an update of Quayra. The government confirms Ramadan, Eid al-Fitr, and Eid al-Adha only shortly
before. If it chooses another day, move the Islamic date in the `[calendar]` part of `config.toml`:

```toml
hijri_shift = -1                    # the month starts a day later than planned; 1 for a day earlier
```

## Windows Start

On the Start and search page of Quayra settings you choose which Start the Windows logo and the
Windows key open. The logo opens Quayra's unless you change it, the key the one of Windows. Shortcuts
such as Win+E still work. The Dock page can hide the logo.

While a program that runs as administrator is active, Windows does not tell Quayra about the Windows
key. Its own Start then shows for a moment before Quayra's takes its place. This needs the setting that
hides the Windows taskbar.

## Dock

| Action | Result |
| --- | --- |
| Click an icon | Opens the app, shows its window, or minimizes the active window |
| Point at an icon | Previews of its windows. Click one to switch to it, or × to close it |
| Right-click | Choose a window, open a new one, pin or unpin, close |
| Drag a pin | Changes the order |
| Drag a pin onto another | Puts both in a folder. You can rename the folder in `config.toml` |
| Drop files on an app | Opens them in that app |

On the first start, the Dock takes over the apps that are pinned to the Windows taskbar.

A red number on an icon counts the notifications since you last used the app. A red dot means that one of
its windows asks for attention.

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

Type the name of an app, an open window, or a file, a calculation such as `125 * 48`, or a command such as `lock`,
`left half`, or `clipboard history`. Apps you use often move up.

## Configuration

Most options are in Quayra settings. The rest are in `%APPDATA%\Quayra\config.toml`. Open the file
with the command **Open configuration file**, then run **Reload configuration**. If there is a
`config.toml` next to `quayra.exe`, Quayra uses that one. The
[documentation](https://quayra.github.io/docs.html#configuration) writes the lines for you.

`[files]` and `[location]` are in the file already, so change their lines there. Quicklinks and snippets go
to the end. Delete the line `snippets = []` before you add the first snippet: both together are an error.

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

## Updates

The About page of Quayra settings shows your version and looks for a newer one with **Check for updates**.
**Update now** downloads the setup from GitHub, compares it with the SHA-256 that GitHub publishes, and
installs it. Quayra closes for a moment and opens again by itself. Your settings stay.

Turn on **Look for a new version once a day** to get a notification when there is one. Quayra never installs
anything without your click. Version 0.3.0 and older cannot update themselves: download the new version
once by hand.

## Privacy

- Clipboard history holds text, images, and file paths. It stays on this PC, encrypted for your
  Windows account. Quayra skips what password managers mark as secret. Turn it off in Quayra
  settings, or run **Clear clipboard history**.
- Screen time records app names and durations for 30 days, never window titles. Turn it off or
  clear it on the Screen time page.
- The launcher finds open windows by their titles, which it never saves.
- Prayer times, the Islamic date, and holidays come from this PC.
- Weather is off by default. It contacts `api.open-meteo.com` with coordinates rounded to about
  11 km.
- Quayra does not look for updates by itself unless you turn that on. The daily look and the button on the
  About page contact `api.github.com`, and **Update now** downloads the setup from GitHub.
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

The website is in [website](website) and needs no build step. `bun tests/website.mjs` checks the demos in
its documentation. After a change to `Cargo.lock`, run `.\scripts\licenses.ps1`.

## Support

Quayra is free and has no paid features. If you like using it, you can give something toward its
development. Saweria takes payments in rupiah, with QRIS or an Indonesian e-wallet.

[Donate on Saweria](https://saweria.co/mcilhm)

## Changes

[CHANGELOG.md](CHANGELOG.md) lists what is new in each version.

## License and credits

Quayra is under the [MIT license](LICENSE). It contains the work of others:

- [Slint](https://slint.dev) draws the interface. Quayra uses it under the Slint Royalty-free Desktop,
  Mobile, and Web Applications License 2.0.
- All Rust libraries in `quayra.exe` are listed with their licenses in
  [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
- The wallpapers are under CC0 or in the public domain. [CREDITS.md](assets/wallpapers/CREDITS.md) names
  the photographers.
- Weather data comes from [Open-Meteo.com](https://open-meteo.com) under
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Windows and the app icons in the pictures belong to Microsoft. Quayra is not connected with Microsoft.

[<img src="website/img/MadeWithSlint-logo-light.svg" width="160" alt="Made with Slint">](https://slint.dev)
